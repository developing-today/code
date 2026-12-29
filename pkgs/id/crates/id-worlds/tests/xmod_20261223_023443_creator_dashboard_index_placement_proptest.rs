//! Cross-module property-based integration tests coupling `creator_dashboard`,
//! `creator_index`, and `creator_placement` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T02:34:43-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T08:34:43Z`
//! - Seed: `Gemini|2026-12-23T02:34:43-06:00|2026-12-23T08:34:43Z`

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, PlacementSignals,
    RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals,
    transparency_completeness, update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn valid_author_hex(byte_val: u8) -> String {
    format!("{byte_val:02x}").repeat(32)
}

fn minimal_journal_bytes(world_id: &str, version: u32, torn_tail: bool) -> Option<Vec<u8>> {
    let header = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    };
    let mut line = serde_json::to_string(&header).ok()?;
    line.push('\n');
    if torn_tail {
        line.push_str("{\"partial\":");
    }
    Some(line.into_bytes())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Feeding identical world journal streams into `DashboardBuilder` and
    /// `AuthorIndexBuilder` produces matching `world_id`, `journal_bytes`,
    /// `journal_entries`, `journal_version`, `torn_tail`, and lossless JSON round-trips.
    #[test]
    fn dashboard_and_index_agree_on_shared_world_journals(
        author_byte in any::<u8>(),
        built_at_ms in 1_000u64..=2_000_000_000_000,
        world_names in prop::collection::btree_set("[a-z][a-z0-9-]{1,10}", 1..6),
        version in 1u32..=MAX_JOURNAL_VERSION,
        torn_tail in any::<bool>(),
    ) {
        let author = valid_author_hex(author_byte);
        let Ok(mut dash_builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid 64-hex author must succeed"));
        };
        let Ok(mut idx_builder) = AuthorIndexBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid 64-hex author must succeed"));
        };

        let empty_records = Records::new();
        let mut current_lengths = BTreeMap::new();

        for world_id in &world_names {
            let Some(bytes) = minimal_journal_bytes(world_id, version, torn_tail) else {
                return Err(TestCaseError::fail("journal header serialization must succeed"));
            };
            prop_assert!(dash_builder
                .add_world(world_id, Cursor::new(bytes.as_slice()), &empty_records)
                .is_ok());
            prop_assert!(idx_builder
                .add_world(world_id, Cursor::new(bytes.as_slice()), &empty_records)
                .is_ok());

            // Duplicate world insertion fails on both builders without mutating state
            prop_assert!(matches!(
                dash_builder.add_world(world_id, Cursor::new(bytes.as_slice()), &empty_records),
                Err(DashboardError::DuplicateWorld(ref w)) if w == world_id
            ));
            prop_assert!(matches!(
                idx_builder.add_world(world_id, Cursor::new(bytes.as_slice()), &empty_records),
                Err(IndexError::DuplicateWorld(ref w)) if w == world_id
            ));
        }

        let dashboard = dash_builder.finish(None);
        let index = idx_builder.finish();

        prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
        prop_assert_eq!(dashboard.author.as_str(), author.as_str());
        prop_assert_eq!(index.author.as_str(), author.as_str());
        prop_assert_eq!(dashboard.worlds.len(), world_names.len());
        prop_assert_eq!(index.worlds.len(), world_names.len());
        prop_assert_eq!(dashboard.totals.worlds, world_names.len() as u64);

        for world_id in &world_names {
            let dw = dashboard.world(world_id);
            let iw = index.world(world_id);
            prop_assert!(dw.is_some() && iw.is_some());
            if let (Some(d), Some(i)) = (dw, iw) {
                prop_assert_eq!(d.journal_bytes, i.journal_bytes);
                prop_assert_eq!(d.journal_entries, i.journal_entries);
                prop_assert_eq!(d.journal_version, i.journal_version);
                prop_assert_eq!(d.torn_tail, i.torn_tail);
                prop_assert_eq!(d.torn_tail, torn_tail);
                current_lengths.insert(world_id.clone(), i.journal_bytes);
            }
        }

        // JSON round-trips for both AuthorDashboard and AuthorIndex
        let dash_json = dashboard.to_json();
        prop_assert!(dash_json.is_ok());
        if let Ok(s) = dash_json {
            prop_assert_eq!(AuthorDashboard::from_json(&s), Some(dashboard.clone()));
        }

        let idx_json = index.to_json();
        prop_assert!(idx_json.is_ok());
        if let Ok(s) = idx_json {
            prop_assert_eq!(AuthorIndex::from_json(&s), Some(index.clone()));

            // fresh_or_rebuild returns Fresh when current journal lengths match
            let fresh_res: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&s), &author, &current_lengths, || {
                    Err("rebuild must not run when fresh")
                });
            prop_assert_eq!(fresh_res, Ok((index.clone(), IndexStatus::Fresh)));

            // Changing one world's length triggers Stale rebuild
            let mut mutated = current_lengths.clone();
            if let Some((_, len)) = mutated.iter_mut().next() {
                *len = len.saturating_add(17);
            }
            let stale_res: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&s), &author, &mutated, || Ok(index.clone()));
            prop_assert!(matches!(
                stale_res,
                Ok((_, IndexStatus::Rebuilt(RebuildReason::Stale(ref st)))) if !st.is_fresh()
            ));
        }

        // Search and by_world on empty programs are consistent across all orders
        for order in [IndexOrder::Name, IndexOrder::World, IndexOrder::RecentActivity] {
            let q = IndexQuery {
                order,
                ..IndexQuery::default()
            };
            prop_assert!(index.search(&q).is_empty());
        }
        // by_world seeds one (empty) group per world (creator_index.rs
        // `by_world`): keys are exactly the index's worlds, all empty here.
        prop_assert_eq!(index.by_world().len(), world_names.len());
        prop_assert!(index.by_world().values().all(|v| v.is_empty()));
    }

    /// Invalid author keys and wrong-world / missing-header journals fail closed
    /// identically across `DashboardBuilder` and `AuthorIndexBuilder`.
    #[test]
    fn dashboard_and_index_reject_invalid_author_and_wrong_world(
        bad_author in "[A-Z0-9]{1,20}",
        version in 1u32..=MAX_JOURNAL_VERSION,
    ) {
        prop_assert!(matches!(
            DashboardBuilder::new(&bad_author, 100),
            Err(DashboardError::Author)
        ));
        prop_assert!(matches!(
            AuthorIndexBuilder::new(&bad_author, 100),
            Err(IndexError::Author)
        ));

        let author = valid_author_hex(0xab);
        let Ok(mut db) = DashboardBuilder::new(&author, 100) else {
            return Err(TestCaseError::fail("valid author"));
        };
        let Ok(mut ib) = AuthorIndexBuilder::new(&author, 100) else {
            return Err(TestCaseError::fail("valid author"));
        };
        let empty = Records::new();

        // Empty journal fails with MissingHeader
        prop_assert!(matches!(
            db.add_world("world-a", Cursor::new(b"".as_slice()), &empty),
            Err(DashboardError::MissingHeader { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            ib.add_world("world-a", Cursor::new(b"".as_slice()), &empty),
            Err(IndexError::MissingHeader { .. })
        ), "assertion failed");

        // Wrong world header fails with WrongWorld
        let Some(other_bytes) = minimal_journal_bytes("world-b", version, false) else {
            return Err(TestCaseError::fail("journal serialization"));
        };
        prop_assert!(matches!(
            db.add_world("world-a", Cursor::new(other_bytes.as_slice()), &empty),
            Err(DashboardError::WrongWorld { ref found, .. }) if found == "world-b"
        ), "assertion failed");
        prop_assert!(matches!(
            ib.add_world("world-a", Cursor::new(other_bytes.as_slice()), &empty),
            Err(IndexError::WrongWorld { ref found, .. }) if found == "world-b"
        ), "assertion failed");
    }

    /// `creator_placement::compute_signals` is invariant to `under_review`,
    /// satisfies recency/continuity/transparency bounds, and `verify_served`
    /// detects any single-signal tamper with exact `SignalKind` attribution.
    #[test]
    fn placement_signals_invariance_bounds_and_verify_served(
        now_days in 100u64..=10_000,
        first_listed_ago_days in 0u64..=90,
        mut pub_ago_days in prop::collection::vec(0u64..=90, 0..10),
        worlds in prop::collection::btree_set("[a-z]{3,8}", 0..6),
        logged_mask in prop::collection::vec(any::<bool>(), 6..7),
        under_review in any::<bool>(),
    ) {
        let now_ms = now_days.saturating_mul(DAY_MS);
        // Sort ascending in publication time (descending in "days ago")
        pub_ago_days.sort_unstable_by(|a, b| b.cmp(a));
        let publication_times_ms: Vec<u64> = pub_ago_days
            .iter()
            .map(|&d| now_ms.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();
        let world_vec: Vec<String> = worlds.into_iter().collect();
        let transparency_worlds: Vec<String> = world_vec
            .iter()
            .enumerate()
            .filter(|(i, _)| logged_mask.get(*i).copied().unwrap_or(false))
            .map(|(_, w)| w.clone())
            .collect();

        let facts = ListingFacts {
            identity: ProgramIdentity {
                author: valid_author_hex(0x11),
                name: "demo".to_owned(),
                version: 1,
                content_hash: valid_author_hex(0x22),
            },
            first_listed_at_ms: now_ms.saturating_sub(first_listed_ago_days.saturating_mul(DAY_MS)),
            publication_times_ms,
            worlds: world_vec.clone(),
            transparency_worlds: transparency_worlds.clone(),
            under_review,
        };

        let mut flipped = facts.clone();
        flipped.under_review = !under_review;

        let signals = compute_signals(&facts, now_ms);
        let flipped_signals = compute_signals(&flipped, now_ms);
        // Signals never read `under_review`
        prop_assert_eq!(signals, flipped_signals);

        // Continuity bounds
        prop_assert_eq!(signals.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            signals.continuity.listed_before_window,
            first_listed_ago_days >= CONTINUITY_WINDOW_DAYS
        );
        prop_assert_eq!(
            signals.continuity.continuous,
            signals.continuity.listed_before_window
                && signals.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        // Update recency classification
        let rec = update_recency(&facts, now_ms);
        prop_assert_eq!(rec, signals.update_recency);
        match rec.age_days {
            None => prop_assert_eq!(rec.recency, Recency::Stale),
            Some(age) if age <= RECENCY_FRESH_DAYS => prop_assert_eq!(rec.recency, Recency::Fresh),
            Some(age) if age <= RECENCY_RECENT_DAYS => prop_assert_eq!(rec.recency, Recency::Recent),
            Some(_) => prop_assert_eq!(rec.recency, Recency::Stale),
        }

        // Transparency completeness
        let tc = transparency_completeness(&facts);
        prop_assert_eq!(tc, signals.transparency);
        prop_assert_eq!(tc.worlds, world_vec.len() as u64);
        prop_assert_eq!(tc.logged_worlds, transparency_worlds.len() as u64);
        prop_assert_eq!(tc.complete, tc.logged_worlds == tc.worlds);

        // Exact served signals verify Ok(())
        prop_assert_eq!(verify_served(&signals, &facts, now_ms), Ok(()));

        // Tampering continuity triggers Discrepancy with SignalKind::Continuity
        let mut tampered: PlacementSignals = signals;
        tampered.continuity.continuous = !tampered.continuity.continuous;
        let err = verify_served(&tampered, &facts, now_ms);
        prop_assert!(matches!(
            err,
            Err(ref d) if d.mismatched == vec![SignalKind::Continuity] && d.recomputed == signals
        ));

        // JSON round-trip
        let json = serde_json::to_string(&signals);
        prop_assert!(json.is_ok());
        if let Ok(s) = json {
            let decoded: Result<PlacementSignals, _> = serde_json::from_str(&s);
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, signals);
            }
        }
    }
}
