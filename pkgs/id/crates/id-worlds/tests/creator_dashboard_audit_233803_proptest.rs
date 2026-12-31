//! Property-based and boundary audit tests for `id_worlds::creator_dashboard`.
//!
//! Refs #20785.

use std::fmt::Write as _;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError, DashboardTotals,
    QueueCounts, WorldDashboard,
};
use id_worlds::creator_index::MAX_JOURNAL_LINE_BYTES;
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn encode_lower_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn valid_author_hex() -> String {
    encode_lower_hex(&[0x1a_u8; 32])
}

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version,
        })
    )
}

fn issued_line(id: u64, display_name: &str, at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "issued",
            "participant": { "id": id, "display_name": display_name },
            "digest": "ab".repeat(32),
            "scopes": 1,
            "issued_at": at,
        })
    )
}

fn revoked_line(id: u64, at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "revoked",
            "participant_id": id,
            "digest": "cd".repeat(32),
            "revoked_at": at,
        })
    )
}

proptest! {
    #[test]
    fn prop_author_key_validation_accepts_only_64_lowercase_hex(
        raw_bytes in prop::array::uniform32(any::<u8>()),
        built_at_ms in any::<u64>(),
    ) {
        let lower = encode_lower_hex(&raw_bytes);
        prop_assert!(DashboardBuilder::new(&lower, built_at_ms).is_ok());

        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(matches!(
                DashboardBuilder::new(&upper, built_at_ms),
                Err(DashboardError::Author)
            ));
        }

        let short = &lower[..62];
        prop_assert!(matches!(
            DashboardBuilder::new(short, built_at_ms),
            Err(DashboardError::Author)
        ));

        let long = format!("{lower}00");
        prop_assert!(matches!(
            DashboardBuilder::new(&long, built_at_ms),
            Err(DashboardError::Author)
        ));
    }

    #[test]
    fn prop_multi_world_totals_ordering_and_json_roundtrip(
        built_at_ms in any::<u64>(),
        world_specs in prop::collection::vec(
            (
                "[a-z0-9]{1,8}",
                prop::collection::vec(1_000_u64..10_000_000_u64, 0..=4),
                prop::collection::vec(1_000_u64..10_000_000_u64, 0..=4),
                any::<bool>(),
            ),
            1..=5,
        ),
    ) {
        let author = valid_author_hex();
        let Ok(mut builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid 32-byte lowercase hex author must succeed"));
        };

        let mut expected_worlds = std::collections::BTreeMap::<String, (u64, u64, Option<u64>, bool)>::new();
        let empty_records = Records::new();

        for (idx, (suffix, issued_times, revoked_times, torn_tail)) in world_specs.into_iter().enumerate() {
            let world_id = format!("w-{idx}-{suffix}");
            let mut journal = header_line(&world_id, MAX_JOURNAL_VERSION);
            let mut max_ts: Option<u64> = None;

            for (p_idx, ts) in issued_times.iter().copied().enumerate() {
                let pid = u64::try_from(p_idx).unwrap_or(u64::MAX).saturating_add(1);
                journal.push_str(&issued_line(pid, "secret-visitor-name", ts));
                max_ts = Some(max_ts.map_or(ts, |cur| cur.max(ts)));
            }
            for (p_idx, ts) in revoked_times.iter().copied().enumerate() {
                let pid = u64::try_from(p_idx).unwrap_or(u64::MAX).saturating_add(100);
                journal.push_str(&revoked_line(pid, ts));
                max_ts = Some(max_ts.map_or(ts, |cur| cur.max(ts)));
            }
            if torn_tail {
                journal.push_str("{\"entry\":\"partial\"");
            }

            let res = builder.add_world(&world_id, journal.as_bytes(), &empty_records);
            prop_assert!(res.is_ok());

            expected_worlds.insert(
                world_id,
                (
                    u64::try_from(issued_times.len()).unwrap_or(u64::MAX),
                    u64::try_from(revoked_times.len()).unwrap_or(u64::MAX),
                    max_ts,
                    torn_tail,
                ),
            );
        }

        let dashboard = builder.finish(None);
        prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dashboard.author.as_str(), author.as_str());
        prop_assert_eq!(dashboard.built_at_ms, built_at_ms);
        prop_assert_eq!(
            dashboard.totals.worlds,
            u64::try_from(expected_worlds.len()).unwrap_or(u64::MAX)
        );

        let world_ids: Vec<&str> = dashboard.worlds.iter().map(|w| w.world_id.as_str()).collect();
        let expected_ids: Vec<&str> = expected_worlds.keys().map(String::as_str).collect();
        prop_assert_eq!(world_ids, expected_ids);

        let mut sum_issued = 0_u64;
        let mut sum_revoked = 0_u64;
        for row in &dashboard.worlds {
            let Some(&(exp_issued, exp_revoked, exp_max_ts, exp_torn)) = expected_worlds.get(&row.world_id) else {
                return Err(TestCaseError::fail("unexpected world row"));
            };
            prop_assert_eq!(row.joins_issued, exp_issued);
            prop_assert_eq!(row.joins_revoked, exp_revoked);
            prop_assert_eq!(row.last_activity_ms, exp_max_ts);
            prop_assert_eq!(row.torn_tail, exp_torn);
            sum_issued = sum_issued.saturating_add(exp_issued);
            sum_revoked = sum_revoked.saturating_add(exp_revoked);
        }
        prop_assert_eq!(dashboard.totals.joins_issued, sum_issued);
        prop_assert_eq!(dashboard.totals.joins_revoked, sum_revoked);

        let Ok(json) = dashboard.to_json() else {
            return Err(TestCaseError::fail("to_json must succeed"));
        };
        prop_assert!(!json.contains("secret-visitor-name"));
        prop_assert_eq!(AuthorDashboard::from_json(&json), Some(dashboard));
    }

    #[test]
    fn prop_from_json_rejects_tampered_totals_schema_or_duplicate_worlds(
        joins_a in 0_u64..10_000_u64,
        joins_b in 0_u64..10_000_u64,
        bad_version in 2_u32..1_000_u32,
    ) {
        let row_a = WorldDashboard {
            world_id: String::from("world-a"),
            journal_bytes: 128,
            journal_entries: 1,
            journal_version: MAX_JOURNAL_VERSION,
            torn_tail: false,
            joins_issued: joins_a,
            joins_revoked: 0,
            program_runs: 0,
            active_module: None,
            draft_programs: 0,
            published_programs: 0,
            queue_open: 0,
            queue_closed: 0,
            last_activity_ms: None,
        };
        let row_b = WorldDashboard {
            world_id: String::from("world-b"),
            joins_issued: joins_b,
            ..row_a.clone()
        };
        let base = AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: valid_author_hex(),
            built_at_ms: 1_700_000_000_000,
            worlds: vec![row_a.clone(), row_b],
            queue: QueueCounts::default(),
            totals: DashboardTotals {
                worlds: 2,
                joins_issued: joins_a.saturating_add(joins_b),
                ..DashboardTotals::default()
            },
        };

        let Ok(valid_json) = base.to_json() else {
            return Err(TestCaseError::fail("valid dashboard must serialize"));
        };
        prop_assert_eq!(AuthorDashboard::from_json(&valid_json), Some(base.clone()));

        let mut wrong_schema = base.clone();
        wrong_schema.schema_version = bad_version;
        if let Ok(bad_json) = wrong_schema.to_json() {
            prop_assert!(AuthorDashboard::from_json(&bad_json).is_none());
        }

        let mut wrong_totals = base.clone();
        wrong_totals.totals.joins_issued = wrong_totals.totals.joins_issued.wrapping_add(1);
        if let Ok(bad_json) = wrong_totals.to_json() {
            prop_assert!(AuthorDashboard::from_json(&bad_json).is_none());
        }

        let duplicate_worlds = AuthorDashboard {
            worlds: vec![row_a.clone(), row_a],
            totals: DashboardTotals {
                worlds: 2,
                joins_issued: joins_a.saturating_add(joins_a),
                ..DashboardTotals::default()
            },
            ..base
        };
        if let Ok(dup_json) = duplicate_worlds.to_json() {
            prop_assert!(AuthorDashboard::from_json(&dup_json).is_none());
        }
    }

    #[test]
    fn prop_rejected_world_leaves_builder_unchanged(
        fault_kind in 0_u8..4_u8,
        ts in 1_000_u64..1_000_000_u64,
    ) {
        let Ok(mut builder) = DashboardBuilder::new(&valid_author_hex(), 42) else {
            return Err(TestCaseError::fail("valid author must succeed"));
        };
        let empty_records = Records::new();
        let mut ok_journal = header_line("alpha", MAX_JOURNAL_VERSION);
        ok_journal.push_str(&issued_line(1, "alice", ts));
        prop_assert!(builder.add_world("alpha", ok_journal.as_bytes(), &empty_records).is_ok());

        match fault_kind % 4 {
            0 => {
                let dup = header_line("alpha", MAX_JOURNAL_VERSION);
                prop_assert!(matches!(
                    builder.add_world("alpha", dup.as_bytes(), &empty_records),
                    Err(DashboardError::DuplicateWorld(_))
                ));
            }
            1 => {
                let wrong = header_line("other-world", MAX_JOURNAL_VERSION);
                let matches_check_1 = matches!(
                    builder.add_world("beta", wrong.as_bytes(), &empty_records),
                    Err(DashboardError::WrongWorld { .. })
                );
                prop_assert!(matches_check_1);
            }
            2 => {
                let bad_ver = header_line("beta", MAX_JOURNAL_VERSION.saturating_add(1));
                let matches_check_2 = matches!(
                    builder.add_world("beta", bad_ver.as_bytes(), &empty_records),
                    Err(DashboardError::UnsupportedJournalVersion { .. })
                );
                prop_assert!(matches_check_2);
            }
            _ => {
                let mut malformed = header_line("beta", MAX_JOURNAL_VERSION);
                malformed.push_str("{not-valid-json}\n");
                let matches_check_3 = matches!(
                    builder.add_world("beta", malformed.as_bytes(), &empty_records),
                    Err(DashboardError::Malformed { line: 2, .. })
                );
                prop_assert!(matches_check_3);
            }
        }

        let finished = builder.finish(None);
        prop_assert_eq!(finished.totals.worlds, 1);
        prop_assert_eq!(finished.totals.joins_issued, 1);
        prop_assert!(finished.world("alpha").is_some());
        prop_assert!(finished.world("beta").is_none());
    }
}

#[test]
fn boundary_oversized_journal_line_and_missing_header_rejected() -> Result<(), DashboardError> {
    let mut builder = DashboardBuilder::new(&valid_author_hex(), 100)?;
    let records = Records::new();

    assert!(matches!(
        builder.add_world("empty", b"".as_slice(), &records),
        Err(DashboardError::MissingHeader { .. })
    ));

    assert!(matches!(
        builder.add_world("torn-only", b"{\"entry\":\"created\"".as_slice(), &records),
        Err(DashboardError::MissingHeader { .. })
    ));

    let mut oversized = header_line("huge", MAX_JOURNAL_VERSION);
    oversized.push_str(&"x".repeat(MAX_JOURNAL_LINE_BYTES.saturating_add(1)));
    oversized.push('\n');
    assert!(matches!(
        builder.add_world("huge", oversized.as_bytes(), &records),
        Err(DashboardError::OversizedLine { line: 2, .. })
    ));
    Ok(())
}

#[test]
fn boundary_from_json_rejects_unknown_fields_and_invalid_author() -> serde_json::Result<()> {
    let base = AuthorDashboard {
        schema_version: DASHBOARD_SCHEMA_VERSION,
        author: valid_author_hex(),
        built_at_ms: 500,
        worlds: Vec::new(),
        queue: QueueCounts::default(),
        totals: DashboardTotals::default(),
    };
    let mut value = serde_json::to_value(&base)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert(String::from("unexpected_extra_field"), serde_json::json!(1));
    }
    let with_extra = serde_json::to_string(&value)?;
    assert!(AuthorDashboard::from_json(&with_extra).is_none());

    let bad_author = AuthorDashboard {
        author: String::from("not-valid-hex"),
        ..base
    };
    let bad_json = bad_author.to_json()?;
    assert!(AuthorDashboard::from_json(&bad_json).is_none());
    Ok(())
}
