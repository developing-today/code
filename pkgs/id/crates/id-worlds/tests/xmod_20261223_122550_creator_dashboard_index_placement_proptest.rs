//! Cross-module property-based tests for `creator_dashboard`, `creator_index`,
//! and `creator_placement` (run 20261223-122550, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::creator_dashboard::{AuthorDashboard, DashboardBuilder, DashboardError};
use id_worlds::creator_index::{
    AuthorIndex, AuthorIndexBuilder, IndexError, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::creator_placement::{
    CONTINUITY_MAX_GAP_DAYS, CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, RECENCY_FRESH_DAYS,
    RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum SyntheticEntry {
    Issued { participant_id: u64, at_ms: u64 },
    Revoked { participant_id: u64, at_ms: u64 },
    Installed { module_idx: u8 },
    Chat { msg_idx: u8 },
}

fn synthetic_entry_strategy() -> impl Strategy<Value = SyntheticEntry> {
    prop_oneof![
        (1_u64..10_000, 1_u64..1_000_000_000_000).prop_map(|(participant_id, at_ms)| {
            SyntheticEntry::Issued {
                participant_id,
                at_ms,
            }
        }),
        (1_u64..10_000, 1_u64..1_000_000_000_000).prop_map(|(participant_id, at_ms)| {
            SyntheticEntry::Revoked {
                participant_id,
                at_ms,
            }
        }),
        (0_u8..16).prop_map(|module_idx| SyntheticEntry::Installed { module_idx }),
        (0_u8..16).prop_map(|msg_idx| SyntheticEntry::Chat { msg_idx }),
    ]
}

fn render_journal(world_id: &str, entries: &[SyntheticEntry], torn_tail: bool) -> String {
    let mut out = format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": MAX_JOURNAL_VERSION
        })
    );
    let mut seq = 1_u64;
    for entry in entries {
        match entry {
            SyntheticEntry::Issued {
                participant_id,
                at_ms,
            } => {
                out.push_str(&format!(
                    "{}\n",
                    serde_json::json!({
                        "entry": "issued",
                        "participant": {
                            "id": participant_id,
                            "display_name": format!("user-{participant_id}")
                        },
                        "digest": "ab".repeat(32),
                        "scopes": 1,
                        "issued_at": at_ms
                    })
                ));
            }
            SyntheticEntry::Revoked {
                participant_id,
                at_ms,
            } => {
                out.push_str(&format!(
                    "{}\n",
                    serde_json::json!({
                        "entry": "revoked",
                        "participant_id": participant_id,
                        "revoked_at": at_ms
                    })
                ));
            }
            SyntheticEntry::Installed { module_idx } => {
                let hash = format!("{module_idx:02x}").repeat(32);
                out.push_str(&format!(
                    "{}\n",
                    serde_json::json!({
                        "entry": "committed",
                        "event": {
                            "sequence": seq,
                            "participant_id": 0,
                            "kind": {
                                "kind": "program_installed",
                                "data": {"module_hash": hash}
                            }
                        }
                    })
                ));
                seq += 1;
            }
            SyntheticEntry::Chat { msg_idx } => {
                out.push_str(&format!(
                    "{}\n",
                    serde_json::json!({
                        "entry": "committed",
                        "event": {
                            "sequence": seq,
                            "participant_id": 1,
                            "kind": {
                                "kind": "chat",
                                "data": format!("msg-{msg_idx}")
                            }
                        }
                    })
                ));
                seq += 1;
            }
        }
    }
    if torn_tail {
        out.push_str("{\"entry\":\"issued\",\"partial\":true");
    }
    out
}

proptest! {
    #[test]
    fn dashboard_and_index_agree_on_journal_projection_and_round_trip(
        author_byte in any::<u8>(),
        built_at_ms in 1_u64..2_000_000_000_000,
        world_specs in prop::collection::vec(
            (
                "[a-z][a-z0-9-]{1,10}",
                prop::collection::vec(synthetic_entry_strategy(), 0..20),
                any::<bool>(),
            ),
            1..=3
        ),
    ) {
        let author = format!("{author_byte:02x}").repeat(32);
        let mut dash_builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("DashboardBuilder::new failed: {e}")))?;
        let mut idx_builder = AuthorIndexBuilder::new(&author, built_at_ms)
            .map_err(|e| TestCaseError::fail(format!("AuthorIndexBuilder::new failed: {e}")))?;

        let records = Records::default();
        let mut seen = BTreeSet::new();
        let mut current_bytes = BTreeMap::new();

        for (world_id, entries, torn_tail) in &world_specs {
            let journal = render_journal(world_id, entries, *torn_tail);
            if !seen.insert(world_id.clone()) {
                prop_assert!(matches!(
                    dash_builder.add_world(world_id, Cursor::new(journal.as_bytes()), &records),
                    Err(DashboardError::DuplicateWorld(_))
                ));
                prop_assert!(matches!(
                    idx_builder.add_world(world_id, Cursor::new(journal.as_bytes()), &records),
                    Err(IndexError::DuplicateWorld(_))
                ));
                continue;
            }
            dash_builder
                .add_world(world_id, Cursor::new(journal.as_bytes()), &records)
                .map_err(|e| TestCaseError::fail(format!("dash add_world failed: {e}")))?;
            idx_builder
                .add_world(world_id, Cursor::new(journal.as_bytes()), &records)
                .map_err(|e| TestCaseError::fail(format!("idx add_world failed: {e}")))?;
        }

        let dashboard = dash_builder.finish(None);
        let index = idx_builder.finish();

        prop_assert_eq!(dashboard.worlds.len(), index.worlds.len());
        prop_assert_eq!(dashboard.totals.worlds, dashboard.worlds.len() as u64);

        let mut sum_issued = 0_u64;
        let mut sum_revoked = 0_u64;
        let mut sum_runs = 0_u64;
        for (d_row, i_row) in dashboard.worlds.iter().zip(index.worlds.iter()) {
            prop_assert_eq!(&d_row.world_id, &i_row.world_id);
            prop_assert_eq!(d_row.journal_bytes, i_row.journal_bytes);
            prop_assert_eq!(d_row.journal_entries, i_row.journal_entries);
            prop_assert_eq!(d_row.journal_version, i_row.journal_version);
            prop_assert_eq!(d_row.torn_tail, i_row.torn_tail);
            prop_assert_eq!(d_row.program_runs, i_row.installs);
            prop_assert_eq!(&d_row.active_module, &i_row.active_module);
            prop_assert_eq!(d_row.last_activity_ms, i_row.last_activity_ms);
            current_bytes.insert(i_row.world_id.clone(), i_row.journal_bytes);
            sum_issued += d_row.joins_issued;
            sum_revoked += d_row.joins_revoked;
            sum_runs += d_row.program_runs;
        }
        prop_assert_eq!(dashboard.totals.joins_issued, sum_issued);
        prop_assert_eq!(dashboard.totals.joins_revoked, sum_revoked);
        prop_assert_eq!(dashboard.totals.program_runs, sum_runs);

        let dash_json = dashboard
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("dashboard to_json failed: {e}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&dash_json), Some(dashboard));

        let idx_json = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("index to_json failed: {e}")))?;
        prop_assert_eq!(AuthorIndex::from_json(&idx_json), Some(index.clone()));

        let fresh = fresh_or_rebuild::<&str>(Some(&idx_json), &author, &current_bytes, || {
            Err("unexpected rebuild")
        })
        .map_err(|e| TestCaseError::fail(format!("fresh_or_rebuild failed: {e}")))?;
        prop_assert_eq!(fresh.1, IndexStatus::Fresh);

        let mut grown = current_bytes.clone();
        if let Some((first_world, bytes)) = grown.iter_mut().next() {
            let expected_changed = first_world.clone();
            *bytes = bytes.saturating_add(1);
            let rebuilt = fresh_or_rebuild::<&str>(Some(&idx_json), &author, &grown, || {
                Ok(index.clone())
            })
            .map_err(|e| TestCaseError::fail(format!("stale rebuild failed: {e}")))?;
            match rebuilt.1 {
                IndexStatus::Rebuilt(RebuildReason::Stale(s)) => {
                    prop_assert!(!s.is_fresh());
                    prop_assert_eq!(s.changed, vec![expected_changed]);
                }
                other => {
                    return Err(TestCaseError::fail(format!("expected Stale, got {other:?}")));
                }
            }
        }
    }

    #[test]
    fn creator_placement_signals_are_deterministic_and_review_independent(
        now_days in 60_u64..500,
        first_listed_days in 0_u64..500,
        mut pub_offsets in prop::collection::vec(0_u64..500, 0..16),
        worlds in prop::collection::vec("[a-z]{3,8}", 0..6),
        transparency_worlds in prop::collection::vec("[a-z]{3,8}", 0..6),
        under_review in any::<bool>(),
    ) {
        let now_ms = now_days * DAY_MS;
        pub_offsets.sort_unstable();
        let publication_times_ms: Vec<u64> = pub_offsets.iter().map(|&d| d * DAY_MS).collect();
        let facts = ListingFacts {
            identity: ProgramIdentity {
                author: "11".repeat(32),
                name: "demo-world".to_owned(),
                version: 1,
                content_hash: "22".repeat(32),
            },
            first_listed_at_ms: first_listed_days * DAY_MS,
            publication_times_ms,
            worlds,
            transparency_worlds,
            under_review,
        };
        let mut flipped = facts.clone();
        flipped.under_review = !facts.under_review;

        let signals = compute_signals(&facts, now_ms);
        let flipped_signals = compute_signals(&flipped, now_ms);
        prop_assert_eq!(signals, flipped_signals);
        prop_assert!(verify_served(&signals, &facts, now_ms).is_ok());

        prop_assert_eq!(signals.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(
            signals.continuity.continuous,
            signals.continuity.listed_before_window
                && signals.continuity.longest_gap_days <= CONTINUITY_MAX_GAP_DAYS
        );

        prop_assert!(signals.transparency.logged_worlds <= signals.transparency.worlds);
        prop_assert_eq!(
            signals.transparency.complete,
            signals.transparency.logged_worlds == signals.transparency.worlds
        );
        if facts.worlds.is_empty() {
            prop_assert!(signals.transparency.complete);
        }

        if let Some(&newest) = facts.publication_times_ms.iter().max() {
            let expected_age = now_ms.saturating_sub(newest) / DAY_MS;
            prop_assert_eq!(signals.update_recency.age_days, Some(expected_age));
            let expected_recency = if expected_age <= RECENCY_FRESH_DAYS {
                Recency::Fresh
            } else if expected_age <= RECENCY_RECENT_DAYS {
                Recency::Recent
            } else {
                Recency::Stale
            };
            prop_assert_eq!(signals.update_recency.recency, expected_recency);
        } else {
            prop_assert_eq!(signals.update_recency.age_days, None);
            prop_assert_eq!(signals.update_recency.recency, Recency::Stale);
        }

        let mut bad = signals;
        bad.continuity.continuous = !bad.continuity.continuous;
        bad.transparency.complete = !bad.transparency.complete;
        let Err(discrepancy) = verify_served(&bad, &facts, now_ms) else {
            return Err(TestCaseError::fail("expected Discrepancy on tampered signals"));
        };
        prop_assert_eq!(
            discrepancy.mismatched,
            vec![SignalKind::Continuity, SignalKind::Transparency]
        );
    }

    #[test]
    fn dashboard_and_index_reject_invalid_headers_and_authors(
        bad_author in "[0-9a-f]{0,63}|[g-z]{64}",
        world_id in "[a-z][a-z0-9]{2,8}",
        other_world_id in "[a-z][a-z0-9]{2,8}",
        bad_version in prop_oneof![Just(0_u32), (MAX_JOURNAL_VERSION + 1)..(MAX_JOURNAL_VERSION + 50)],
    ) {
        prop_assert!(matches!(
            DashboardBuilder::new(&bad_author, 100),
            Err(DashboardError::Author)
        ));
        prop_assert!(matches!(
            AuthorIndexBuilder::new(&bad_author, 100),
            Err(IndexError::Author)
        ));

        let author = "aa".repeat(32);
        let records = Records::default();
        let mut dash = DashboardBuilder::new(&author, 100)
            .map_err(|e| TestCaseError::fail(format!("dash new failed: {e}")))?;
        let mut idx = AuthorIndexBuilder::new(&author, 100)
            .map_err(|e| TestCaseError::fail(format!("idx new failed: {e}")))?;

        prop_assert!(matches!(
            dash.add_world(&world_id, Cursor::new(b""), &records),
            Err(DashboardError::MissingHeader { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            idx.add_world(&world_id, Cursor::new(b""), &records),
            Err(IndexError::MissingHeader { .. })
        ), "assertion failed");

        let bad_ver_journal = format!(
            "{}\n",
            serde_json::json!({"entry": "created", "world_id": world_id, "version": bad_version})
        );
        prop_assert!(matches!(
            dash.add_world(&world_id, Cursor::new(bad_ver_journal.as_bytes()), &records),
            Err(DashboardError::UnsupportedJournalVersion { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            idx.add_world(&world_id, Cursor::new(bad_ver_journal.as_bytes()), &records),
            Err(IndexError::UnsupportedJournalVersion { .. })
        ), "assertion failed");

        if world_id != other_world_id {
            let wrong_world = format!(
                "{}\n",
                serde_json::json!({"entry": "created", "world_id": other_world_id, "version": MAX_JOURNAL_VERSION})
            );
            prop_assert!(matches!(
                dash.add_world(&world_id, Cursor::new(wrong_world.as_bytes()), &records),
                Err(DashboardError::WrongWorld { .. })
            ), "assertion failed");
            prop_assert!(matches!(
                idx.add_world(&world_id, Cursor::new(wrong_world.as_bytes()), &records),
                Err(IndexError::WrongWorld { .. })
            ), "assertion failed");
        }

        let malformed = "not-json\n";
        prop_assert!(matches!(
            dash.add_world(&world_id, Cursor::new(malformed.as_bytes()), &records),
            Err(DashboardError::Malformed { line: 1, .. })
        ), "assertion failed");
        prop_assert!(matches!(
            idx.add_world(&world_id, Cursor::new(malformed.as_bytes()), &records),
            Err(IndexError::Malformed { line: 1, .. })
        ), "assertion failed");

        prop_assert!(dash.finish(None).worlds.is_empty());
        prop_assert!(idx.finish().worlds.is_empty());
    }
}
