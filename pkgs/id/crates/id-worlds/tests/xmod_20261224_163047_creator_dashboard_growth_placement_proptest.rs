//! Cross-module property-based tests for `creator_dashboard`, `creator_growth`, and `creator_placement`.
//!
//! Additive audit coverage for `developing-today/code` (`pkgs/id/crates/id-worlds`, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeSet;
use std::io::Cursor;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::creator_growth::{AuthorGrowth, GROWTH_SCHEMA_VERSION, GrowthBuilder, GrowthError};
use id_worlds::creator_placement::{
    DAY_MS, ListingFacts, RECENCY_FRESH_DAYS, RECENCY_RECENT_DAYS, Recency, SignalKind,
    compute_signals, publication_continuity, transparency_completeness, update_recency,
    verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn valid_author_hex(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn created_journal(world_id: &str) -> Vec<u8> {
    let line = serde_json::json!({
        "entry": "created",
        "world_id": world_id,
        "version": MAX_JOURNAL_VERSION
    });
    format!("{line}\n").into_bytes()
}

fn sample_identity(author: String, name: String, version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author,
        name,
        version,
        content_hash: "aa".repeat(32),
    }
}

proptest! {
    #[test]
    fn dashboard_and_growth_builder_invariants_and_json_roundtrip(
        author_byte in any::<u8>(),
        built_at_ms in 1_000_u64..=2_000_000_000_000_u64,
        world_suffixes in prop::collection::btree_set("[a-z]{3,8}", 1..=5),
    ) {
        let author = valid_author_hex(author_byte);

        // Invalid author keys are rejected by both builders.
        prop_assert!(matches!(
            DashboardBuilder::new("not-hex", built_at_ms),
            Err(DashboardError::Author)
        ), "expected Err(DashboardError::Author)");
        prop_assert!(matches!(
            GrowthBuilder::new("UPPER".repeat(16).as_str(), built_at_ms),
            Err(GrowthError::Author)
        ), "expected Err(GrowthError::Author)");

        let Ok(mut db) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author must construct DashboardBuilder"));
        };
        let Ok(mut gb) = GrowthBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author must construct GrowthBuilder"));
        };

        let records = Records::default();
        let world_ids: Vec<String> = world_suffixes.into_iter().map(|s| format!("w-{s}")).collect();
        for wid in &world_ids {
            let bytes = created_journal(wid);
            prop_assert!(db.add_world(wid, Cursor::new(&bytes), &records).is_ok());
            prop_assert!(gb.add_world(wid, Cursor::new(&bytes)).is_ok());

            // Duplicate world is refused.
            prop_assert!(matches!(
                db.add_world(wid, Cursor::new(&bytes), &records),
                Err(DashboardError::DuplicateWorld(_))
            ), "expected Err(DashboardError::DuplicateWorld)");
            prop_assert!(matches!(
                gb.add_world(wid, Cursor::new(&bytes)),
                Err(GrowthError::DuplicateWorld(_))
            ), "expected Err(GrowthError::DuplicateWorld)");
        }

        // Wrong-world journal is refused.
        let wrong = created_journal("w-other-world");
        prop_assert!(matches!(
            db.add_world("w-expected-different", Cursor::new(&wrong), &records),
            Err(DashboardError::WrongWorld { .. })
        ), "expected Err(DashboardError::WrongWorld)");
        prop_assert!(matches!(
            gb.add_world("w-expected-different", Cursor::new(&wrong)),
            Err(GrowthError::WrongWorld { .. })
        ), "expected Err(GrowthError::WrongWorld)");

        let dash = db.finish(None);
        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dash.author.as_str(), author.as_str());
        prop_assert_eq!(dash.totals.worlds, world_ids.len() as u64);
        for wid in &world_ids {
            prop_assert!(dash.world(wid).is_some());
        }
        let Ok(dash_json) = dash.to_json() else {
            return Err(TestCaseError::fail("AuthorDashboard::to_json must succeed"));
        };
        prop_assert_eq!(AuthorDashboard::from_json(&dash_json), Some(dash));

        let growth = gb.finish();
        prop_assert_eq!(growth.schema_version, GROWTH_SCHEMA_VERSION);
        prop_assert_eq!(growth.author.as_str(), author.as_str());
        prop_assert_eq!(growth.worlds.len(), world_ids.len());
        for wid in &world_ids {
            prop_assert!(growth.world(wid).is_some());
        }
        let Ok(growth_json) = growth.to_json() else {
            return Err(TestCaseError::fail("AuthorGrowth::to_json must succeed"));
        };
        prop_assert_eq!(AuthorGrowth::from_json(&growth_json), Some(growth));
    }

    #[test]
    fn placement_signals_reproducibility_recency_and_transparency_invariants(
        now_days in 60_u64..=500_u64,
        pub_offsets in prop::collection::vec(0_u64..=50_u64, 0..=10),
        worlds in prop::collection::vec("[a-z]{3,6}", 0..=6),
        cover_mask in prop::collection::vec(any::<bool>(), 6..=6),
        under_review in any::<bool>(),
    ) {
        let now_ms = now_days * DAY_MS;
        let first_listed_at_ms = (now_days - 55) * DAY_MS;
        let pub_times: Vec<u64> = pub_offsets.iter().map(|d| (now_days - *d) * DAY_MS).collect();
        let mut reversed_times = pub_times.clone();
        reversed_times.reverse();

        let transparency_worlds: Vec<String> = worlds
            .iter()
            .enumerate()
            .filter(|(i, _)| cover_mask[*i % cover_mask.len()])
            .map(|(_, w)| w.clone())
            .collect();

        let id = sample_identity(valid_author_hex(0x11), "demo".to_owned(), 1);
        let facts = ListingFacts {
            identity: id.clone(),
            first_listed_at_ms,
            publication_times_ms: pub_times,
            worlds: worlds.clone(),
            transparency_worlds,
            under_review,
        };
        let facts_rev = ListingFacts {
            publication_times_ms: reversed_times,
            ..facts.clone()
        };

        // Continuity is invariant to publication timestamp ordering.
        prop_assert_eq!(
            publication_continuity(&facts, now_ms),
            publication_continuity(&facts_rev, now_ms)
        );

        // Update recency classification matches age thresholds.
        let rec = update_recency(&facts, now_ms);
        match rec.age_days {
            None => prop_assert_eq!(rec.recency, Recency::Stale),
            Some(age) if age <= RECENCY_FRESH_DAYS => prop_assert_eq!(rec.recency, Recency::Fresh),
            Some(age) if age <= RECENCY_RECENT_DAYS => {
                prop_assert_eq!(rec.recency, Recency::Recent);
            }
            Some(_) => prop_assert_eq!(rec.recency, Recency::Stale),
        }

        // Transparency completeness bounds.
        let unique_worlds: BTreeSet<&str> = worlds.iter().map(String::as_str).collect();
        let tc = transparency_completeness(&facts);
        prop_assert_eq!(tc.worlds, unique_worlds.len() as u64);
        prop_assert!(tc.logged_worlds <= tc.worlds);

        // verify_served accepts exact recomputation and flags tampered signals.
        let served = compute_signals(&facts, now_ms);
        prop_assert!(verify_served(&served, &facts, now_ms).is_ok());

        let mut tampered = served;
        tampered.continuity.continuous = !tampered.continuity.continuous;
        let Err(disc) = verify_served(&tampered, &facts, now_ms) else {
            return Err(TestCaseError::fail("tampered continuity must produce Discrepancy"));
        };
        prop_assert_eq!(disc.identity, id);
        prop_assert!(disc.mismatched.contains(&SignalKind::Continuity));
    }
}
