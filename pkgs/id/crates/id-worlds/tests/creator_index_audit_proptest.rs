//! Property-based tests for `id_worlds::creator_index` journal projection,
//! staleness detection, `fresh_or_rebuild` decision tree, and schema-gated JSON
//! round-trips (`src/creator_index.rs`, Refs #20785).

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, RebuildReason, fresh_or_rebuild,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn arb_hex32() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    })
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}".prop_map(String::from)
}

fn journal_created(world_id: &str, version: u32) -> Result<String, TestCaseError> {
    let line = match serde_json::to_string(&JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    }) {
        Ok(s) => s,
        Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
    };
    Ok(format!("{line}\n"))
}

proptest! {
    #[test]
    fn builder_rejects_bad_author_duplicate_world_and_bad_journals(
        author in arb_hex32(),
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        bad_version in (MAX_JOURNAL_VERSION.saturating_add(1))..(MAX_JOURNAL_VERSION.saturating_add(50)),
    ) {
        prop_assume!(world_a != world_b);
        prop_assert!(matches!(AuthorIndexBuilder::new("not-hex", 0), Err(IndexError::Author)), "expected the asserted error variant");

        let mut builder = match AuthorIndexBuilder::new(&author, 1_000) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("new failed: {err}"))),
        };
        let empty = Records::new();

        // Empty journal -> MissingHeader.
        prop_assert!(matches!(
            builder.add_world(&world_a, Cursor::new(b""), &empty),
            Err(IndexError::MissingHeader { .. })
        ), "expected the asserted error variant");

        // Wrong world in header -> WrongWorld.
        let wrong_j = journal_created(&world_b, 1)?;
        prop_assert!(matches!(
            builder.add_world(&world_a, Cursor::new(wrong_j.as_bytes()), &empty),
            Err(IndexError::WrongWorld { found, .. }) if found == world_b
        ), "expected the asserted error variant");

        // Unsupported version -> UnsupportedJournalVersion.
        let bad_ver_j = journal_created(&world_a, bad_version)?;
        prop_assert!(matches!(
            builder.add_world(&world_a, Cursor::new(bad_ver_j.as_bytes()), &empty),
            Err(IndexError::UnsupportedJournalVersion { version, .. }) if version == bad_version
        ), "expected the asserted error variant");

        // Valid world adds cleanly; adding it a second time yields DuplicateWorld.
        let ok_j = journal_created(&world_a, 1)?;
        prop_assert!(builder.add_world(&world_a, Cursor::new(ok_j.as_bytes()), &empty).is_ok());
        prop_assert!(matches!(
            builder.add_world(&world_a, Cursor::new(ok_j.as_bytes()), &empty),
            Err(IndexError::DuplicateWorld(w)) if w == world_a
        ), "expected the asserted error variant");

        let idx = builder.finish();
        prop_assert_eq!(idx.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
        prop_assert_eq!(idx.worlds.len(), 1);
        prop_assert!(idx.world(&world_a).is_some());
        prop_assert!(idx.by_world().contains_key(world_a.as_str()));
        // The IndexQuery struct literal is bound first: prop_assert!
        // stringifies its condition, so the literal's braces would be
        // read as format-string braces.
        let recent_query = IndexQuery { order: IndexOrder::RecentActivity, ..IndexQuery::default() };
        prop_assert!(idx.search(&recent_query).is_empty());
    }

    #[test]
    fn staleness_detects_changed_added_and_removed_worlds(
        author in arb_hex32(),
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        world_c in arb_world_id(),
        delta in 1u64..1_000,
    ) {
        prop_assume!(world_a != world_b && world_b != world_c && world_a != world_c);
        let mut builder = match AuthorIndexBuilder::new(&author, 500) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("new failed: {err}"))),
        };
        let j_a = journal_created(&world_a, 1)?;
        let j_b = journal_created(&world_b, 1)?;
        let empty = Records::new();

        prop_assert!(builder.add_world(&world_a, Cursor::new(j_a.as_bytes()), &empty).is_ok());
        prop_assert!(builder.add_world(&world_b, Cursor::new(j_b.as_bytes()), &empty).is_ok());
        let idx = builder.finish();

        let bytes_a = u64::try_from(j_a.len()).unwrap_or(0);
        let bytes_b = u64::try_from(j_b.len()).unwrap_or(0);

        // Exact match -> fresh.
        let mut current = BTreeMap::new();
        current.insert(world_a.clone(), bytes_a);
        current.insert(world_b.clone(), bytes_b);
        prop_assert!(idx.staleness(&current).is_fresh());

        // Mutate world_a length, remove world_b, add world_c.
        let mut drifted = BTreeMap::new();
        drifted.insert(world_a.clone(), bytes_a.saturating_add(delta));
        drifted.insert(world_c.clone(), 42);
        let stale = idx.staleness(&drifted);
        prop_assert!(!stale.is_fresh());
        prop_assert_eq!(stale.changed, vec![world_a]);
        prop_assert_eq!(stale.removed, vec![world_b]);
        prop_assert_eq!(stale.added, vec![world_c]);
    }

    #[test]
    fn fresh_or_rebuild_decision_tree_and_json_schema_gate(
        author_a in arb_hex32(),
        author_b in arb_hex32(),
        world_id in arb_world_id(),
        bad_version in 2u32..100,
    ) {
        prop_assume!(author_a != author_b);
        let mut builder = match AuthorIndexBuilder::new(&author_a, 777) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("new failed: {err}"))),
        };
        let j = journal_created(&world_id, 1)?;
        prop_assert!(builder.add_world(&world_id, Cursor::new(j.as_bytes()), &Records::new()).is_ok());
        let idx = builder.finish();

        let json = match idx.to_json() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        prop_assert_eq!(AuthorIndex::from_json(&json), Some(idx.clone()));

        // Wrong schema version rejected by from_json.
        let mut wrong_ver = idx.clone();
        wrong_ver.schema_version = bad_version;
        let bad_json = match wrong_ver.to_json() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("to_json failed: {err}"))),
        };
        prop_assert_eq!(AuthorIndex::from_json(&bad_json), None);

        let mut current = BTreeMap::new();
        current.insert(world_id.clone(), u64::try_from(j.len()).unwrap_or(0));

        // Fresh stored index does not invoke rebuild.
        let res_fresh: Result<(AuthorIndex, IndexStatus), ()> =
            fresh_or_rebuild(Some(&json), &author_a, &current, || Err(()));
        prop_assert_eq!(res_fresh, Ok((idx.clone(), IndexStatus::Fresh)));

        // Missing -> Rebuilt(Missing).
        let res_missing: Result<(AuthorIndex, IndexStatus), ()> =
            fresh_or_rebuild(None, &author_a, &current, || Ok(idx.clone()));
        prop_assert_eq!(res_missing, Ok((idx.clone(), IndexStatus::Rebuilt(RebuildReason::Missing))));

        // Unreadable -> Rebuilt(Unreadable).
        let res_unreadable: Result<(AuthorIndex, IndexStatus), ()> =
            fresh_or_rebuild(Some("{not-json"), &author_a, &current, || Ok(idx.clone()));
        prop_assert_eq!(res_unreadable, Ok((idx.clone(), IndexStatus::Rebuilt(RebuildReason::Unreadable))));

        // Other author -> Rebuilt(OtherAuthor).
        let res_other: Result<(AuthorIndex, IndexStatus), ()> =
            fresh_or_rebuild(Some(&json), &author_b, &current, || Ok(idx.clone()));
        prop_assert_eq!(res_other, Ok((idx.clone(), IndexStatus::Rebuilt(RebuildReason::OtherAuthor))));

        // Grown journal -> Rebuilt(Stale(_)).
        let mut grown = BTreeMap::new();
        grown.insert(world_id, u64::try_from(j.len()).unwrap_or(0).saturating_add(10));
        let res_stale: Result<(AuthorIndex, IndexStatus), ()> =
            fresh_or_rebuild(Some(&json), &author_a, &grown, || Ok(idx.clone()));
        prop_assert!(matches!(res_stale, Ok((_, IndexStatus::Rebuilt(RebuildReason::Stale(_))))), "expected the asserted error variant");
    }
}
