//! Property-based tests for `id_worlds::creator_dashboard` (#20785).

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn valid_author_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<u8>(), 32).prop_map(|bytes| encode_hex(&bytes))
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn created_journal_line(world_id: &str, version: u32) -> Result<Vec<u8>, TestCaseError> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    };
    let mut buf = serde_json::to_vec(&entry)
        .map_err(|err| TestCaseError::fail(format!("failed to serialize Created entry: {err}")))?;
    buf.push(b'\n');
    Ok(buf)
}

proptest! {
    #[test]
    fn builder_accepts_any_32_byte_lowercase_hex_author(
        author in valid_author_strategy(),
        built_at_ms in any::<u64>(),
    ) {
        let builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("valid author rejected: {err}")))?;
        let dash = builder.finish(None);
        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dash.author, author);
        prop_assert_eq!(dash.built_at_ms, built_at_ms);
        prop_assert!(dash.worlds.is_empty());
        prop_assert_eq!(dash.totals.worlds, 0);
    }

    #[test]
    fn builder_rejects_malformed_or_uppercase_author_keys(
        author in valid_author_strategy(),
        extra in "[a-f0-9]{1,8}",
        built_at_ms in any::<u64>(),
    ) {
        // Too long
        let too_long = format!("{author}{extra}");
        prop_assert!(matches!(
            DashboardBuilder::new(&too_long, built_at_ms),
            Err(DashboardError::Author)
        ));

        // Too short
        let too_short = &author[..62];
        prop_assert!(matches!(
            DashboardBuilder::new(too_short, built_at_ms),
            Err(DashboardError::Author)
        ));

        // Uppercase hex is rejected when at least one letter a-f is present
        let upper = author.to_ascii_uppercase();
        if upper != author {
            prop_assert!(matches!(
                DashboardBuilder::new(&upper, built_at_ms),
                Err(DashboardError::Author)
            ));
        }
    }

    #[test]
    fn worlds_are_sorted_totals_match_and_json_round_trips(
        author in valid_author_strategy(),
        built_at_ms in any::<u64>(),
        worlds in prop::collection::btree_map(
            world_id_strategy(),
            1_u32..=MAX_JOURNAL_VERSION,
            1..8,
        ),
        missing_id in "zzz-[a-z0-9]{1,8}",
    ) {
        let mut builder = DashboardBuilder::new(&author, built_at_ms)
            .map_err(|err| TestCaseError::fail(format!("builder init failed: {err}")))?;
        let records = Records::new();

        // Insert in reverse lexicographical order to verify output sorting
        for (world_id, version) in worlds.iter().rev() {
            let journal = created_journal_line(world_id, *version)?;
            builder
                .add_world(world_id, journal.as_slice(), &records)
                .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;
        }

        // Adding any existing world again fails with DuplicateWorld
        if let Some((dup_id, dup_ver)) = worlds.iter().next() {
            let dup_journal = created_journal_line(dup_id, *dup_ver)?;
            let dup_res = builder.add_world(dup_id, dup_journal.as_slice(), &records);
            prop_assert!(matches!(dup_res, Err(DashboardError::DuplicateWorld(_))));
        }

        let dash = builder.finish(None);
        let expected_ids: Vec<&str> = worlds.keys().map(String::as_str).collect();
        let actual_ids: Vec<&str> = dash.worlds.iter().map(|w| w.world_id.as_str()).collect();
        prop_assert_eq!(actual_ids, expected_ids);
        prop_assert_eq!(dash.totals.worlds, worlds.len() as u64);

        for (world_id, version) in &worlds {
            let Some(row) = dash.world(world_id) else {
                return Err(TestCaseError::fail(format!("missing world {world_id}")));
            };
            prop_assert_eq!(row.journal_version, *version);
            prop_assert_eq!(row.journal_entries, 1);
            prop_assert!(!row.torn_tail);
        }
        prop_assert!(dash.world(&missing_id).is_none());

        let encoded = dash
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;
        let Some(decoded) = AuthorDashboard::from_json(&encoded) else {
            return Err(TestCaseError::fail("from_json rejected valid dashboard".to_owned()));
        };
        prop_assert_eq!(decoded, dash);
    }

    #[test]
    fn journal_validation_enforces_header_world_version_and_torn_tail(
        author in valid_author_strategy(),
        world_id in world_id_strategy(),
        other_suffix in "[a-z0-9]{1,6}",
        bad_version in prop_oneof![Just(0_u32), (MAX_JOURNAL_VERSION + 1)..=(MAX_JOURNAL_VERSION + 100)],
        torn_fragment in r"[a-z0-9 _:{}\[\]]{1,24}",
    ) {
        let records = Records::new();

        // Empty journal -> MissingHeader
        let mut b_empty = DashboardBuilder::new(&author, 0)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        prop_assert!(matches!(
            b_empty.add_world(&world_id, [].as_slice(), &records),
            Err(DashboardError::MissingHeader { .. })
        ), "assertion failed");

        // Mismatched world_id -> WrongWorld
        let wrong_world = format!("{world_id}-{other_suffix}");
        let wrong_journal = created_journal_line(&wrong_world, 1)?;
        let mut b_wrong = DashboardBuilder::new(&author, 0)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        prop_assert!(matches!(
            b_wrong.add_world(&world_id, wrong_journal.as_slice(), &records),
            Err(DashboardError::WrongWorld { .. })
        ), "assertion failed");

        // Unsupported journal version -> UnsupportedJournalVersion
        let bad_ver_journal = created_journal_line(&world_id, bad_version)?;
        let mut b_ver = DashboardBuilder::new(&author, 0)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        prop_assert!(matches!(
            b_ver.add_world(&world_id, bad_ver_journal.as_slice(), &records),
            Err(DashboardError::UnsupportedJournalVersion { version, .. }) if version == bad_version
        ), "assertion failed");

        // Duplicate Created header -> Malformed on line 2
        let mut dup_header = created_journal_line(&world_id, 1)?;
        dup_header.extend_from_slice(&created_journal_line(&world_id, 1)?);
        let mut b_dup = DashboardBuilder::new(&author, 0)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        prop_assert!(matches!(
            b_dup.add_world(&world_id, dup_header.as_slice(), &records),
            Err(DashboardError::Malformed { line: 2, .. })
        ), "assertion failed");

        // Unterminated trailing fragment -> accepted with torn_tail = true
        let mut torn_journal = created_journal_line(&world_id, 1)?;
        torn_journal.extend_from_slice(torn_fragment.as_bytes());
        let mut b_torn = DashboardBuilder::new(&author, 0)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        b_torn
            .add_world(&world_id, torn_journal.as_slice(), &records)
            .map_err(|err| TestCaseError::fail(format!("torn tail should be accepted: {err}")))?;
        let dash = b_torn.finish(None);
        let Some(row) = dash.world(&world_id) else {
            return Err(TestCaseError::fail("torn-tail world missing from dashboard".to_owned()));
        };
        prop_assert!(row.torn_tail);
        prop_assert_eq!(row.journal_entries, 1);
    }

    #[test]
    fn from_json_rejects_tampered_schema_totals_or_unknown_fields(
        author in valid_author_strategy(),
        world_id in world_id_strategy(),
        wrong_schema in (DASHBOARD_SCHEMA_VERSION + 1)..=(DASHBOARD_SCHEMA_VERSION + 100),
    ) {
        let mut builder = DashboardBuilder::new(&author, 42)
            .map_err(|err| TestCaseError::fail(format!("builder failed: {err}")))?;
        let journal = created_journal_line(&world_id, 1)?;
        builder
            .add_world(&world_id, journal.as_slice(), &Records::new())
            .map_err(|err| TestCaseError::fail(format!("add_world failed: {err}")))?;
        let dash = builder.finish(None);
        let raw = dash
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("to_json failed: {err}")))?;

        // Wrong schema_version
        let mut v_schema: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        v_schema["schema_version"] = serde_json::json!(wrong_schema);
        prop_assert!(AuthorDashboard::from_json(&v_schema.to_string()).is_none());

        // Tampered totals.worlds
        let mut v_totals: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        v_totals["totals"]["worlds"] = serde_json::json!(99);
        prop_assert!(AuthorDashboard::from_json(&v_totals.to_string()).is_none());

        // Unknown top-level field (deny_unknown_fields)
        let mut v_extra: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|err| TestCaseError::fail(format!("parse failed: {err}")))?;
        if let Some(obj) = v_extra.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(AuthorDashboard::from_json(&v_extra.to_string()).is_none());
    }
}
