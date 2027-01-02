//! Property-based invariants for `id_worlds::creator_index`.
//!
//! Covers schema constants, author-key validation, journal ingestion (headers,
//! wrong-world, unsupported version, torn tail, duplicate world), JSON round-trips
//! with schema-version gating, `AuthorIndex::staleness` classification, and
//! `fresh_or_rebuild` decision branches.

use std::collections::BTreeMap;
use std::io::Cursor;

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexQuery,
    IndexStatus, MAX_JOURNAL_LINE_BYTES, RebuildReason, fresh_or_rebuild,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn arb_author_hex() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn make_created_journal(world_id: &str, version: u32, torn_suffix: &str) -> Vec<u8> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    };
    let mut line = serde_json::to_string(&entry).unwrap_or_default();
    line.push('\n');
    line.push_str(torn_suffix);
    line.into_bytes()
}

#[test]
fn creator_index_constants_match_contract() {
    assert_eq!(AUTHOR_INDEX_SCHEMA_VERSION, 1);
    assert_eq!(MAX_JOURNAL_LINE_BYTES, 4 * 1024 * 1024);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `AuthorIndexBuilder::new` accepts any 32-byte lower-case hex author key and
    /// rejects malformed keys with `IndexError::Author`.
    #[test]
    fn builder_author_key_validation(
        valid_author in arb_author_hex(),
        bad_short in "[0-9a-f]{0,63}",
        bad_upper in "[0-9A-F]{64}",
        built_at_ms in any::<u64>(),
    ) {
        let ok_builder = AuthorIndexBuilder::new(&valid_author, built_at_ms);
        prop_assert!(ok_builder.is_ok());

        let short_err = AuthorIndexBuilder::new(&bad_short, built_at_ms);
        prop_assert!(matches!(short_err, Err(IndexError::Author)));

        if bad_upper.chars().any(|c| c.is_ascii_uppercase()) {
            let upper_err = AuthorIndexBuilder::new(&bad_upper, built_at_ms);
            prop_assert!(matches!(upper_err, Err(IndexError::Author)));
        }
    }

    /// Adding valid worlds, finishing, and round-tripping through `to_json` / `from_json`
    /// preserves all world metadata, marks torn tails accurately without counting torn bytes,
    /// and rejects duplicate world additions.
    #[test]
    fn builder_and_json_roundtrip_invariants(
        author in arb_author_hex(),
        built_at_ms in any::<u64>(),
        world_ids in prop::collection::btree_set(arb_world_id(), 1..5),
        has_torn_tail in any::<bool>(),
    ) {
        let builder_res = AuthorIndexBuilder::new(&author, built_at_ms);
        prop_assert!(builder_res.is_ok());
        if let Ok(mut builder) = builder_res {
            let empty_records = Records::new();
            let torn = if has_torn_tail { "{\"partial\":" } else { "" };
            let mut expected_bytes = BTreeMap::new();

            for world_id in &world_ids {
                let bytes = make_created_journal(world_id, 1, torn);
                let complete_len = u64::try_from(bytes.len().saturating_sub(torn.len())).unwrap_or(0);
                expected_bytes.insert(world_id.clone(), complete_len);

                let add_res = builder.add_world(world_id, Cursor::new(bytes), &empty_records);
                prop_assert!(add_res.is_ok());

                // Duplicate world must be refused with DuplicateWorld.
                let dup_bytes = make_created_journal(world_id, 1, "");
                let dup_res = builder.add_world(world_id, Cursor::new(dup_bytes), &empty_records);
                prop_assert!(matches!(dup_res, Err(IndexError::DuplicateWorld(_))));
            }

            let index = builder.finish();
            prop_assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
            prop_assert_eq!(&index.author, &author);
            prop_assert_eq!(index.built_at_ms, built_at_ms);
            prop_assert_eq!(index.worlds.len(), world_ids.len());
            prop_assert_eq!(index.by_world().len(), world_ids.len());
            prop_assert!(index.search(&IndexQuery::default()).is_empty());

            for world_id in &world_ids {
                let entry = index.world(world_id);
                prop_assert!(entry.is_some());
                if let Some(w) = entry {
                    prop_assert_eq!(w.torn_tail, has_torn_tail);
                    prop_assert_eq!(w.journal_bytes, expected_bytes[world_id]);
                    prop_assert_eq!(w.journal_entries, 1);
                }
            }

            // JSON round-trip must be lossless.
            let encoded = index.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let decoded = AuthorIndex::from_json(&json_str);
                prop_assert_eq!(decoded, Some(index));
            }
        }
    }

    /// `add_world` refuses empty journals (`MissingHeader`), wrong-world headers
    /// (`WrongWorld`), and out-of-range journal versions (`UnsupportedJournalVersion`).
    #[test]
    fn add_world_rejects_invalid_headers(
        author in arb_author_hex(),
        world_a in arb_world_id(),
        world_b in arb_world_id(),
        extra_ver in 1_u32..100_u32,
    ) {
        prop_assume!(world_a != world_b);
        if let Ok(mut builder) = AuthorIndexBuilder::new(&author, 0) {
            let empty_records = Records::new();

            let empty_res = builder.add_world(&world_a, Cursor::new(Vec::<u8>::new()), &empty_records);
            prop_assert!(
                matches!(empty_res, Err(IndexError::MissingHeader { .. })),
                "expected MissingHeader"
            );

            let wrong_bytes = make_created_journal(&world_b, 1, "");
            let wrong_res = builder.add_world(&world_a, Cursor::new(wrong_bytes), &empty_records);
            prop_assert!(
                matches!(wrong_res, Err(IndexError::WrongWorld { .. })),
                "expected WrongWorld"
            );

            let zero_ver_bytes = make_created_journal(&world_a, 0, "");
            let zero_res = builder.add_world(&world_a, Cursor::new(zero_ver_bytes), &empty_records);
            prop_assert!(
                matches!(
                    zero_res,
                    Err(IndexError::UnsupportedJournalVersion { version: 0, .. })
                ),
                "expected UnsupportedJournalVersion version 0"
            );

            let high_ver = MAX_JOURNAL_VERSION.saturating_add(extra_ver);
            let high_bytes = make_created_journal(&world_a, high_ver, "");
            let high_res = builder.add_world(&world_a, Cursor::new(high_bytes), &empty_records);
            prop_assert!(
                matches!(
                    high_res,
                    Err(IndexError::UnsupportedJournalVersion { .. })
                ),
                "expected UnsupportedJournalVersion"
            );
        }
    }

    /// `AuthorIndex::staleness` classifies exact matches as fresh and accurately partitions
    /// `changed`, `added`, and `removed` worlds.
    #[test]
    fn staleness_and_fresh_or_rebuild_invariants(
        author in arb_author_hex(),
        other_author in arb_author_hex(),
        w_keep in arb_world_id(),
        w_change in arb_world_id(),
        w_remove in arb_world_id(),
        w_add in arb_world_id(),
        delta in 1_u64..1024_u64,
    ) {
        prop_assume!(author != other_author);
        prop_assume!(
            w_keep != w_change
                && w_keep != w_remove
                && w_keep != w_add
                && w_change != w_remove
                && w_change != w_add
                && w_remove != w_add
        );

        if let Ok(mut builder) = AuthorIndexBuilder::new(&author, 42) {
            let empty_records = Records::new();
            let mut baseline = BTreeMap::new();
            for wid in [&w_keep, &w_change, &w_remove] {
                let bytes = make_created_journal(wid, 1, "");
                let len = u64::try_from(bytes.len()).unwrap_or(0);
                baseline.insert(wid.clone(), len);
                prop_assert!(builder.add_world(wid, Cursor::new(bytes), &empty_records).is_ok());
            }
            let index = builder.finish();

            // Exact baseline is fresh.
            let fresh_check = index.staleness(&baseline);
            prop_assert!(fresh_check.is_fresh());

            // Mutated map exercises changed, added, and removed simultaneously.
            let mut mutated = BTreeMap::new();
            mutated.insert(w_keep.clone(), baseline[&w_keep]);
            mutated.insert(w_change.clone(), baseline[&w_change].saturating_add(delta));
            mutated.insert(w_add.clone(), delta);

            let stale = index.staleness(&mutated);
            prop_assert!(!stale.is_fresh());
            prop_assert_eq!(stale.changed.clone(), vec![w_change.clone()]);
            prop_assert_eq!(stale.added.clone(), vec![w_add.clone()]);
            prop_assert_eq!(stale.removed.clone(), vec![w_remove.clone()]);

            // Verify fresh_or_rebuild branches.
            if let Ok(json_str) = index.to_json() {
                let res_fresh: Result<(AuthorIndex, IndexStatus), ()> =
                    fresh_or_rebuild(Some(&json_str), &author, &baseline, || Err(()));
                prop_assert_eq!(res_fresh, Ok((index.clone(), IndexStatus::Fresh)));

                let res_missing: Result<(AuthorIndex, IndexStatus), ()> =
                    fresh_or_rebuild(None, &author, &baseline, || Ok(index.clone()));
                prop_assert_eq!(
                    res_missing,
                    Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::Missing)))
                );

                let res_unreadable: Result<(AuthorIndex, IndexStatus), ()> =
                    fresh_or_rebuild(Some("{not valid json"), &author, &baseline, || Ok(index.clone()));
                prop_assert_eq!(
                    res_unreadable,
                    Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::Unreadable)))
                );

                let res_other: Result<(AuthorIndex, IndexStatus), ()> =
                    fresh_or_rebuild(Some(&json_str), &other_author, &baseline, || Ok(index.clone()));
                prop_assert_eq!(
                    res_other,
                    Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::OtherAuthor)))
                );

                let res_stale: Result<(AuthorIndex, IndexStatus), ()> =
                    fresh_or_rebuild(Some(&json_str), &author, &mutated, || Ok(index.clone()));
                prop_assert_eq!(
                    res_stale,
                    Ok((index, IndexStatus::Rebuilt(RebuildReason::Stale(stale))))
                );
            }
        }
    }
}
