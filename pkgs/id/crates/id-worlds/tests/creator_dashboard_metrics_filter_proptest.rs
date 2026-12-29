//! Property-based integration tests for `id_worlds::creator_dashboard`
//! covering author-key validation, duplicate/wrong-world/unsupported-version
//! refusal, multi-world `DashboardTotals` aggregation, and `AuthorDashboard`
//! JSON round-trips.

use std::collections::BTreeSet;
use std::io::Cursor;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(b"0123456789abcdef".to_vec()), 64)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = Vec::new();
    for entry in entries {
        let bytes = serde_json::to_vec(entry)?;
        out.extend_from_slice(&bytes);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn prop_builder_validates_author_hex_and_empty_finish(
        author in hex64_strategy(),
        short_len in 0usize..64usize,
        built_at_ms in any::<u64>(),
    ) {
        let short_author = &author[..short_len];
        prop_assert!(matches!(
            DashboardBuilder::new(short_author, built_at_ms),
            Err(DashboardError::Author)
        ));

        let builder_res = DashboardBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(builder) = builder_res {
            let dash = builder.finish(None);
            prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
            prop_assert_eq!(&dash.author, &author);
            prop_assert_eq!(dash.built_at_ms, built_at_ms);
            prop_assert!(dash.worlds.is_empty());
            prop_assert_eq!(dash.totals.worlds, 0);
            prop_assert_eq!(dash.totals.joins_revoked, 0);
        }
    }

    #[test]
    fn prop_add_world_rejects_duplicate_wrong_world_and_future_version(
        author in hex64_strategy(),
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        extra_ver in 1u32..=50u32,
        built_at_ms in any::<u64>(),
    ) {
        prop_assume!(world_a != world_b);
        let builder_res = DashboardBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(mut builder) = builder_res {
            let records = Records::new();

            // Wrong world header refused.
            let wrong_entries = [JournalEntry::Created {
                world_id: world_b.clone(),
                version: MAX_JOURNAL_VERSION,
            }];
            if let Ok(bytes) = encode_journal(&wrong_entries) {
                let res = builder.add_world(&world_a, Cursor::new(bytes), &records);
                prop_assert!(matches!(
                    res,
                    Err(DashboardError::WrongWorld { world_id, found })
                        if world_id == world_a && found == world_b
                ), "expected WrongWorld for mismatched journal header");
            }

            // Unsupported future version refused.
            let future_ver = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
            let future_entries = [JournalEntry::Created {
                world_id: world_a.clone(),
                version: future_ver,
            }];
            if let Ok(bytes) = encode_journal(&future_entries) {
                let res = builder.add_world(&world_a, Cursor::new(bytes), &records);
                prop_assert!(matches!(
                    res,
                    Err(DashboardError::UnsupportedJournalVersion { version, .. })
                        if version == future_ver
                ), "expected UnsupportedJournalVersion for future journal version");
            }

            // Valid add succeeds, then duplicate add is refused.
            let valid_entries = [JournalEntry::Created {
                world_id: world_a.clone(),
                version: MAX_JOURNAL_VERSION,
            }];
            if let Ok(bytes) = encode_journal(&valid_entries) {
                prop_assert!(builder.add_world(&world_a, Cursor::new(&bytes), &records).is_ok());
                let dup = builder.add_world(&world_a, Cursor::new(&bytes), &records);
                prop_assert!(matches!(dup, Err(DashboardError::DuplicateWorld(id)) if id == world_a));
            }
        }
    }

    #[test]
    fn prop_multi_world_totals_aggregate_and_json_roundtrips(
        author in hex64_strategy(),
        built_at_ms in any::<u64>(),
        raw_worlds in prop::collection::vec((world_id_strategy(), 0usize..=6usize), 1..=6),
    ) {
        let mut seen = BTreeSet::new();
        let mut unique_worlds = Vec::new();
        for (wid, rev_count) in raw_worlds {
            if seen.insert(wid.clone()) {
                unique_worlds.push((wid, rev_count));
            }
        }

        let builder_res = DashboardBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(mut builder) = builder_res {
            let records = Records::new();
            let mut expected_revoked: u64 = 0;

            for (wid, rev_count) in &unique_worlds {
                let mut entries = Vec::with_capacity(rev_count.saturating_add(1));
                entries.push(JournalEntry::Created {
                    world_id: wid.clone(),
                    version: MAX_JOURNAL_VERSION,
                });
                for idx in 0..*rev_count {
                    let pid = u64::try_from(idx).unwrap_or(0).saturating_add(1);
                    entries.push(JournalEntry::Revoked {
                        participant_id: pid,
                        by: None,
                        revoked_at: Some(pid.saturating_mul(10)),
                    });
                }
                expected_revoked = expected_revoked
                    .saturating_add(u64::try_from(*rev_count).unwrap_or(0));
                if let Ok(bytes) = encode_journal(&entries) {
                    prop_assert!(builder.add_world(wid, Cursor::new(bytes), &records).is_ok());
                }
            }

            let dash = builder.finish(None);
            let expected_world_count = u64::try_from(unique_worlds.len()).unwrap_or(0);
            prop_assert_eq!(dash.totals.worlds, expected_world_count);
            prop_assert_eq!(dash.totals.joins_revoked, expected_revoked);

            for (wid, rev_count) in &unique_worlds {
                let row = dash.world(wid);
                prop_assert!(row.is_some());
                if let Some(w) = row {
                    prop_assert_eq!(w.joins_revoked, u64::try_from(*rev_count).unwrap_or(0));
                }
            }

            let encoded = dash.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                prop_assert_eq!(AuthorDashboard::from_json(&json), Some(dash));
            }
        }
    }
}
