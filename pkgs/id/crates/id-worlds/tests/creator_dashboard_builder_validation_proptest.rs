//! Property-based tests for `id_worlds::creator_dashboard` builder validation,
//! deterministic world ordering, totals aggregation, and JSON round-tripping.

use std::collections::BTreeSet;
use std::io::Cursor;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn hex_author_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<u8>(), 32).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,19}".prop_map(String::from)
}

fn created_header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version,
        })
    )
}

proptest! {
    #[test]
    fn builder_rejects_non_32byte_lowercase_hex_author(
        bad_author in prop_oneof![
            "[0-9a-f]{0,63}",
            "[0-9a-f]{65,80}",
            "[0-9A-F]{64}",
            "[g-z]{64}",
        ],
        built_at_ms in any::<u64>(),
    ) {
        prop_assume!(
            bad_author.len() != 64
                || !bad_author.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        let res = DashboardBuilder::new(&bad_author, built_at_ms);
        prop_assert!(matches!(res, Err(DashboardError::Author)));
    }

    #[test]
    fn builder_orders_worlds_rejects_duplicates_and_roundtrips_json(
        author in hex_author_strategy(),
        built_at_ms in any::<u64>(),
        raw_world_ids in prop::collection::vec(world_id_strategy(), 1..8),
    ) {
        let mut unique_ids = Vec::new();
        let mut seen = BTreeSet::new();
        for wid in raw_world_ids {
            if seen.insert(wid.clone()) {
                unique_ids.push(wid);
            }
        }

        let Ok(mut builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid 32-byte lowercase hex author rejected"));
        };
        let records = Records::default();

        for wid in &unique_ids {
            let line = created_header_line(wid, MAX_JOURNAL_VERSION);
            let add_res = builder.add_world(wid, Cursor::new(line.as_bytes()), &records);
            prop_assert!(add_res.is_ok());
        }

        if let Some(first_id) = unique_ids.first() {
            let dup_line = created_header_line(first_id, MAX_JOURNAL_VERSION);
            let dup_res = builder.add_world(first_id, Cursor::new(dup_line.as_bytes()), &records);
            prop_assert!(matches!(
                dup_res,
                Err(DashboardError::DuplicateWorld(ref found)) if found == first_id
            ));
        }

        let dashboard = builder.finish(None);
        prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(&dashboard.author, &author);
        prop_assert_eq!(dashboard.built_at_ms, built_at_ms);
        prop_assert_eq!(dashboard.worlds.len(), unique_ids.len());
        prop_assert_eq!(
            dashboard.totals.worlds,
            u64::try_from(unique_ids.len()).unwrap_or(u64::MAX)
        );

        let mut expected_sorted = unique_ids;
        expected_sorted.sort();
        let actual_ids: Vec<&str> = dashboard.worlds.iter().map(|w| w.world_id.as_str()).collect();
        let expected_refs: Vec<&str> = expected_sorted.iter().map(String::as_str).collect();
        prop_assert_eq!(actual_ids, expected_refs);

        for wid in &expected_sorted {
            prop_assert!(dashboard.world(wid).is_some());
        }

        let Ok(encoded) = dashboard.to_json() else {
            return Err(TestCaseError::fail("dashboard serialization failed"));
        };
        let decoded = AuthorDashboard::from_json(&encoded);
        prop_assert_eq!(decoded, Some(dashboard));
    }

    #[test]
    fn builder_rejects_wrong_world_and_unsupported_journal_version(
        author in hex_author_strategy(),
        built_at_ms in any::<u64>(),
        expected_id in world_id_strategy(),
        other_id in world_id_strategy(),
        extra_ver in 1u32..100u32,
    ) {
        prop_assume!(expected_id != other_id);
        let Ok(mut builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author rejected"));
        };
        let records = Records::default();

        let wrong_world_line = created_header_line(&other_id, MAX_JOURNAL_VERSION);
        let wrong_res = builder.add_world(
            &expected_id,
            Cursor::new(wrong_world_line.as_bytes()),
            &records,
        );
        prop_assert!(matches!(
            wrong_res,
            Err(DashboardError::WrongWorld { ref world_id, ref found })
                if world_id == &expected_id && found == &other_id
        ), "expected Err");

        let bad_version = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
        let bad_ver_line = created_header_line(&expected_id, bad_version);
        let ver_res = builder.add_world(
            &expected_id,
            Cursor::new(bad_ver_line.as_bytes()),
            &records,
        );
        prop_assert!(matches!(
            ver_res,
            Err(DashboardError::UnsupportedJournalVersion { ref world_id, version })
                if world_id == &expected_id && version == bad_version
        ), "expected Err");

        let dashboard = builder.finish(None);
        prop_assert!(dashboard.worlds.is_empty());
        prop_assert_eq!(dashboard.totals.worlds, 0);
    }

    #[test]
    fn from_json_rejects_tampered_totals_and_schema_version(
        author in hex_author_strategy(),
        built_at_ms in any::<u64>(),
        wid in world_id_strategy(),
        bad_schema_delta in 1u32..100u32,
    ) {
        let Ok(mut builder) = DashboardBuilder::new(&author, built_at_ms) else {
            return Err(TestCaseError::fail("valid author rejected"));
        };
        let line = created_header_line(&wid, MAX_JOURNAL_VERSION);
        let add_res = builder.add_world(&wid, Cursor::new(line.as_bytes()), &Records::default());
        prop_assert!(add_res.is_ok());

        let dashboard = builder.finish(None);
        let Ok(mut val) = serde_json::to_value(&dashboard) else {
            return Err(TestCaseError::fail("dashboard to_value failed"));
        };

        let mut wrong_schema = val.clone();
        if let Some(obj) = wrong_schema.as_object_mut() {
            obj.insert(
                "schema_version".to_owned(),
                serde_json::json!(DASHBOARD_SCHEMA_VERSION.saturating_add(bad_schema_delta)),
            );
        }
        let Ok(wrong_schema_json) = serde_json::to_string(&wrong_schema) else {
            return Err(TestCaseError::fail("wrong_schema to_string failed"));
        };
        prop_assert!(AuthorDashboard::from_json(&wrong_schema_json).is_none());

        if let Some(totals) = val.get_mut("totals").and_then(serde_json::Value::as_object_mut) {
            totals.insert("worlds".to_owned(), serde_json::json!(99u64));
        }
        let Ok(bad_totals_json) = serde_json::to_string(&val) else {
            return Err(TestCaseError::fail("bad_totals to_string failed"));
        };
        prop_assert!(AuthorDashboard::from_json(&bad_totals_json).is_none());
    }
}
