//! Property-based edge-case tests for [`id_worlds::creator_dashboard`].
//!
//! Exercises `DashboardBuilder::new` author-hex validation, `add_world` journal
//! header/version/duplicate/torn-tail/malformed refusal gates, `Revoked` activity
//! tracking and multi-world totals aggregation, and `AuthorDashboard::{to_json,
//! from_json, world}` schema, uniqueness, and totals tamper rejection.

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn encode_journal(entries: &[JournalEntry]) -> Result<Vec<u8>, TestCaseError> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry)
            .map_err(|err| TestCaseError::fail(format!("encode JournalEntry failed: {err}")))?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

proptest! {
    #[test]
    fn builder_new_enforces_32_byte_lowercase_hex_author(
        valid_author in "[0-9a-f]{64}",
        built_at_ms in any::<u64>(),
        bad_author in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,80}",
            "[0-9A-F]{64}".prop_filter("must contain uppercase", |s| s.chars().any(|c| c.is_ascii_uppercase())),
            "[g-z]{64}",
        ],
    ) {
        prop_assert!(DashboardBuilder::new(&valid_author, built_at_ms).is_ok());
        prop_assert!(matches!(
            DashboardBuilder::new(&bad_author, built_at_ms),
            Err(DashboardError::Author)
        ));
    }

    #[test]
    fn add_world_rejects_missing_wrong_unsupported_duplicate_and_malformed_headers(
        author in "[0-9a-f]{64}",
        world_id in "[a-z][a-z0-9_-]{1,16}",
        other_world in "[a-z][a-z0-9_-]{1,16}",
        bad_version in prop_oneof![Just(0u32), (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 10)],
    ) {
        prop_assume!(world_id != other_world);
        let records = Records::new();

        // Empty journal -> MissingHeader.
        let mut b = DashboardBuilder::new(&author, 10)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        let matches_check_1 = matches!(
            b.add_world(&world_id, &b""[..], &records),
            Err(DashboardError::MissingHeader { .. })
        );
        prop_assert!(matches_check_1);

        // First entry not Created -> MissingHeader.
        let rev_only = encode_journal(&[JournalEntry::Revoked {
            participant_id: 1,
            by: None,
            revoked_at: Some(100),
        }])?;
        let matches_check_2 = matches!(
            b.add_world(&world_id, rev_only.as_slice(), &records),
            Err(DashboardError::MissingHeader { .. })
        );
        prop_assert!(matches_check_2);

        // Wrong world_id in header -> WrongWorld.
        let wrong = encode_journal(&[JournalEntry::Created {
            world_id: other_world,
            version: MAX_JOURNAL_VERSION,
        }])?;
        let matches_check_3 = matches!(
            b.add_world(&world_id, wrong.as_slice(), &records),
            Err(DashboardError::WrongWorld { .. })
        );
        prop_assert!(matches_check_3);

        // Unsupported journal version -> UnsupportedJournalVersion.
        let unsup = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: bad_version,
        }])?;
        let matches_check_4 = matches!(
            b.add_world(&world_id, unsup.as_slice(), &records),
            Err(DashboardError::UnsupportedJournalVersion { version, .. }) if version == bad_version
        );
        prop_assert!(matches_check_4);

        // Repeated Created header -> Malformed at line 2.
        let dup_hdr = encode_journal(&[
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
        ])?;
        let matches_check_5 = matches!(
            b.add_world(&world_id, dup_hdr.as_slice(), &records),
            Err(DashboardError::Malformed { line: 2, .. })
        );
        prop_assert!(matches_check_5);

        // Valid world followed by duplicate world_id -> DuplicateWorld.
        let valid = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        prop_assert!(b.add_world(&world_id, valid.as_slice(), &records).is_ok());
        prop_assert!(matches!(
            b.add_world(&world_id, valid.as_slice(), &records),
            Err(DashboardError::DuplicateWorld(ref w)) if w == &world_id
        ));
    }

    #[test]
    fn torn_tail_is_flagged_and_does_not_count_unterminated_entry(
        author in "[0-9a-f]{64}",
        world_id in "[a-z][a-z0-9_-]{1,16}",
        tail in "[a-z0-9{}\": ]{1,32}",
    ) {
        let mut bytes = encode_journal(&[JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION,
        }])?;
        let valid_len = u64::try_from(bytes.len()).unwrap_or(0);
        bytes.extend_from_slice(tail.as_bytes());

        let mut b = DashboardBuilder::new(&author, 42)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        b.add_world(&world_id, bytes.as_slice(), &Records::new())
            .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;

        let dash = b.finish(None);
        let Some(row) = dash.world(&world_id) else {
            return Err(TestCaseError::fail("projected world missing from dashboard"));
        };
        prop_assert!(row.torn_tail);
        prop_assert_eq!(row.journal_entries, 1);
        prop_assert_eq!(row.journal_bytes, valid_len);
    }

    #[test]
    fn revocations_aggregate_totals_last_activity_and_sorted_world_order(
        author in "[0-9a-f]{64}",
        built_at_ms in any::<u64>(),
        world_specs in proptest::collection::btree_map(
            "[a-z][a-z0-9]{1,8}",
            proptest::collection::vec(prop::option::of(0u64..=10_000_000), 0..=6),
            1..=5,
        ),
    ) {
        let mut builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        let records = Records::new();

        let mut expected_total_revoked = 0u64;
        for (world_id, timestamps) in &world_specs {
            let mut entries = vec![JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            }];
            for (idx, ts) in timestamps.iter().enumerate() {
                entries.push(JournalEntry::Revoked {
                    participant_id: u64::try_from(idx + 1).unwrap_or(1),
                    by: None,
                    revoked_at: *ts,
                });
            }
            let bytes = encode_journal(&entries)?;
            builder
                .add_world(world_id, bytes.as_slice(), &records)
                .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;
            expected_total_revoked = expected_total_revoked
                .saturating_add(u64::try_from(timestamps.len()).unwrap_or(0));
        }

        let dash = builder.finish(None);
        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dash.author.as_str(), author.as_str());
        prop_assert_eq!(dash.built_at_ms, built_at_ms);
        prop_assert_eq!(dash.totals.worlds, u64::try_from(world_specs.len()).unwrap_or(0));
        prop_assert_eq!(dash.totals.joins_revoked, expected_total_revoked);

        // Worlds must be ordered lexicographically by world_id.
        let ordered_ids: Vec<&str> = dash.worlds.iter().map(|w| w.world_id.as_str()).collect();
        let expected_ids: Vec<&str> = world_specs.keys().map(String::as_str).collect();
        prop_assert_eq!(ordered_ids, expected_ids);

        for (world_id, timestamps) in &world_specs {
            let Some(row) = dash.world(world_id) else {
                return Err(TestCaseError::fail("expected world missing"));
            };
            prop_assert_eq!(row.joins_revoked, u64::try_from(timestamps.len()).unwrap_or(0));
            let expected_last = timestamps.iter().copied().flatten().max();
            prop_assert_eq!(row.last_activity_ms, expected_last);
        }
    }

    #[test]
    fn json_round_trip_and_tamper_rejection(
        author in "[0-9a-f]{64}",
        world_id in "[a-z][a-z0-9_-]{1,12}",
        built_at_ms in any::<u64>(),
        bad_schema in 2u32..=10,
    ) {
        let mut builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        let bytes = encode_journal(&[
            JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION,
            },
            JournalEntry::Revoked {
                participant_id: 7,
                by: Some(2),
                revoked_at: Some(500),
            },
        ])?;
        builder
            .add_world(&world_id, bytes.as_slice(), &Records::new())
            .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;

        let dash = builder.finish(None);
        let encoded = dash
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        prop_assert_eq!(AuthorDashboard::from_json(&encoded), Some(dash.clone()));

        // Wrong schema_version is rejected.
        let mut wrong_ver = dash.clone();
        wrong_ver.schema_version = bad_schema;
        let wrong_ver_json = wrong_ver
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        prop_assert!(AuthorDashboard::from_json(&wrong_ver_json).is_none());

        // Mismatched totals are rejected.
        let mut bad_totals = dash.clone();
        bad_totals.totals.joins_revoked = bad_totals.totals.joins_revoked.wrapping_add(1);
        let bad_totals_json = bad_totals
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        prop_assert!(AuthorDashboard::from_json(&bad_totals_json).is_none());

        // Duplicate world entries in serialized JSON are rejected.
        let mut dup_worlds = dash;
        if let Some(first) = dup_worlds.worlds.first().cloned() {
            dup_worlds.worlds.push(first);
            dup_worlds.totals.worlds = 2;
            dup_worlds.totals.joins_revoked = 2;
            let dup_json = dup_worlds
                .to_json()
                .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
            prop_assert!(AuthorDashboard::from_json(&dup_json).is_none());
        }
    }
}
