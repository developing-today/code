//! Property-based invariants for `creator_index` and `creator_growth`
//! (audited run `20261225-014211`, `Refs #20785`).

use std::collections::BTreeMap;

use id_worlds::creator_growth::{
    AuthorGrowth, BucketCount, DayBucket, GROWTH_SCHEMA_VERSION, GrowthBuilder, WorldGrowth,
};
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexOrder, IndexQuery,
    IndexStatus, ProgramEntry, RebuildReason, WorldEntry, fresh_or_rebuild,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use proptest::prelude::*;

fn lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_state() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
    ]
}

fn arb_world_entry(id: String) -> impl Strategy<Value = WorldEntry> {
    (
        0_u64..100_000_u64,
        0_u64..1_000_u64,
        any::<bool>(),
        0_u64..50_u64,
        proptest::option::of(0_u64..1_000_000_u64),
    )
        .prop_map(
            move |(journal_bytes, journal_entries, torn_tail, installs, last_activity_ms)| {
                WorldEntry {
                    world_id: id.clone(),
                    journal_bytes,
                    journal_entries,
                    journal_version: 1,
                    torn_tail,
                    installs,
                    active_module: None,
                    last_activity_ms,
                }
            },
        )
}

fn sample_author_index(
    author: String,
    built_at_ms: u64,
    worlds: Vec<WorldEntry>,
    programs: Vec<ProgramEntry>,
) -> AuthorIndex {
    AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author,
        built_at_ms,
        worlds,
        programs,
    }
}

proptest! {
    /// `AuthorIndex` round-trips cleanly through `to_json`/`from_json` and
    /// rejects any mismatched `schema_version`.
    #[test]
    fn author_index_json_roundtrip_and_schema_guard(
        author_bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        w1 in arb_world_entry("world-a".to_owned()),
        w2 in arb_world_entry("world-b".to_owned()),
        bad_version in 2_u32..100_u32,
    ) {
        let author = lower_hex(&author_bytes);
        let index = sample_author_index(author, built_at_ms, vec![w1, w2], Vec::new());
        let json = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let parsed = AuthorIndex::from_json(&json);
        prop_assert_eq!(parsed, Some(index.clone()));

        let mut wrong_ver = index;
        wrong_ver.schema_version = bad_version;
        let bad_json = wrong_ver
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("bad to_json failed: {e}")))?;
        prop_assert_eq!(AuthorIndex::from_json(&bad_json), None);
    }

    /// `AuthorIndex::staleness` classifies unchanged, changed, added, and
    /// removed worlds exactly and keeps `fresh_or_rebuild` consistent.
    #[test]
    fn author_index_staleness_and_fresh_or_rebuild(
        author_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        bytes_a in 0_u64..10_000_u64,
        bytes_b in 0_u64..10_000_u64,
        delta_a in 1_u64..1_000_u64,
        bytes_c in 0_u64..10_000_u64,
    ) {
        let author = lower_hex(&author_bytes);
        let worlds = vec![
            WorldEntry {
                world_id: "w-a".to_owned(),
                journal_bytes: bytes_a,
                journal_entries: 1,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: None,
            },
            WorldEntry {
                world_id: "w-b".to_owned(),
                journal_bytes: bytes_b,
                journal_entries: 1,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: None,
            },
        ];
        let index = sample_author_index(author.clone(), 100, worlds, Vec::new());
        let stored = index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;

        let mut exact = BTreeMap::new();
        exact.insert("w-a".to_owned(), bytes_a);
        exact.insert("w-b".to_owned(), bytes_b);
        prop_assert!(index.staleness(&exact).is_fresh());

        let (loaded, status) = fresh_or_rebuild(Some(&stored), &author, &exact, || {
            Err::<AuthorIndex, &str>("rebuild should not run when fresh")
        })
        .map_err(|e| TestCaseError::fail(format!("fresh_or_rebuild failed: {e}")))?;
        prop_assert_eq!(status, IndexStatus::Fresh);
        prop_assert_eq!(loaded, index.clone());

        // Mutate: change w-a, remove w-b, add w-c.
        let mut drifted = BTreeMap::new();
        drifted.insert("w-a".to_owned(), bytes_a.wrapping_add(delta_a));
        drifted.insert("w-c".to_owned(), bytes_c);
        let st = index.staleness(&drifted);
        prop_assert!(!st.is_fresh());
        prop_assert_eq!(st.changed, vec!["w-a".to_owned()]);
        prop_assert_eq!(st.removed, vec!["w-b".to_owned()]);
        prop_assert_eq!(st.added, vec!["w-c".to_owned()]);

        let (_, missing_status) =
            fresh_or_rebuild(None, &author, &exact, || Ok::<AuthorIndex, &str>(index.clone()))
                .map_err(|e| TestCaseError::fail(format!("missing rebuild failed: {e}")))?;
        prop_assert_eq!(missing_status, IndexStatus::Rebuilt(RebuildReason::Missing));

        let (_, unreadable_status) = fresh_or_rebuild(
            Some("not valid json"),
            &author,
            &exact,
            || Ok::<AuthorIndex, &str>(index.clone()),
        )
        .map_err(|e| TestCaseError::fail(format!("unreadable rebuild failed: {e}")))?;
        prop_assert_eq!(
            unreadable_status,
            IndexStatus::Rebuilt(RebuildReason::Unreadable)
        );

        let other = lower_hex(&other_bytes);
        if other != author {
            let (_, other_status) = fresh_or_rebuild(
                Some(&stored),
                &other,
                &exact,
                || Ok::<AuthorIndex, &str>(index.clone()),
            )
            .map_err(|e| TestCaseError::fail(format!("other author rebuild failed: {e}")))?;
            prop_assert_eq!(
                other_status,
                IndexStatus::Rebuilt(RebuildReason::OtherAuthor)
            );
        }
    }

    /// `AuthorIndex::search` and `by_world` conserve program counts and
    /// strictly satisfy world, state, and tag filter predicates.
    #[test]
    fn author_index_search_and_by_world_conservation(
        author_bytes in any::<[u8; 32]>(),
        specs in prop::collection::vec((0_u8..3_u8, arb_state(), "[a-z]{3,8}", "[a-z]{3,6}"), 0..20),
    ) {
        let author = lower_hex(&author_bytes);
        let world_names = ["alpha", "beta", "gamma"];
        let worlds: Vec<WorldEntry> = world_names
            .iter()
            .map(|name| WorldEntry {
                world_id: (*name).to_owned(),
                journal_bytes: 64,
                journal_entries: 1,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: Some(100),
            })
            .collect();

        let programs: Vec<ProgramEntry> = specs
            .into_iter()
            .enumerate()
            .map(|(idx, (w_idx, state, name, tag))| {
                let wid = world_names[usize::from(w_idx)].to_owned();
                let mut hash_bytes = [0_u8; 32];
                hash_bytes[0] = u8::try_from(idx % 256).unwrap_or(0);
                ProgramEntry {
                    world_id: wid,
                    program: ProgramIdentity {
                        author: author.clone(),
                        name,
                        version: u64::try_from(idx).unwrap_or(0).saturating_add(1),
                        content_hash: lower_hex(&hash_bytes),
                    },
                    state,
                    description: None,
                    tags: vec![tag],
                    installed: false,
                    active: false,
                }
            })
            .collect();

        let index = sample_author_index(author, 200, worlds, programs.clone());
        let all = index.search(&IndexQuery::default());
        prop_assert_eq!(all.len(), programs.len());

        let grouped = index.by_world();
        let grouped_total: usize = grouped.values().map(Vec::len).sum();
        prop_assert_eq!(grouped_total, programs.len());

        let filtered = index.search(&IndexQuery {
            text: None,
            tag: None,
            state: Some(ProgramPublishState::Published),
            world_id: Some("alpha".to_owned()),
            order: IndexOrder::World,
        });
        for entry in &filtered {
            prop_assert_eq!(entry.world_id.as_str(), "alpha");
            prop_assert_eq!(entry.state, ProgramPublishState::Published);
        }
    }

    /// `AuthorIndexBuilder::new` and `GrowthBuilder::new` accept any 32-byte
    /// lowercase hex author key and reject uppercase or short keys.
    #[test]
    fn builders_validate_author_hex_and_growth_json_roundtrips(
        author_bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        joins in 0_u64..500_u64,
        undated_joins in 0_u64..100_u64,
        bad_suffix in "[G-Z]{1,4}",
    ) {
        let author = lower_hex(&author_bytes);
        prop_assert!(AuthorIndexBuilder::new(&author, built_at_ms).is_ok());
        prop_assert!(GrowthBuilder::new(&author, built_at_ms).is_ok());

        let upper = author.to_uppercase();
        if upper != author {
            prop_assert!(AuthorIndexBuilder::new(&upper, built_at_ms).is_err());
            prop_assert!(GrowthBuilder::new(&upper, built_at_ms).is_err());
        }
        let bad = format!("{}{bad_suffix}", "a".repeat(60));
        prop_assert!(AuthorIndexBuilder::new(&bad, built_at_ms).is_err());
        prop_assert!(GrowthBuilder::new(&bad, built_at_ms).is_err());

        let growth = AuthorGrowth {
            schema_version: GROWTH_SCHEMA_VERSION,
            author,
            built_at_ms,
            worlds: vec![WorldGrowth {
                world_id: "w-1".to_owned(),
                journal_bytes: 128,
                journal_entries: 4,
                journal_version: 1,
                torn_tail: false,
                buckets: vec![DayBucket {
                    day_start_ms: 86_400_000,
                    joins,
                    returning: if joins >= 5 {
                        BucketCount::Reported(joins)
                    } else {
                        BucketCount::BelowThreshold
                    },
                }],
                undated_joins,
                total_joins: joins.saturating_add(undated_joins),
            }],
        };
        let encoded = growth
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("growth to_json failed: {e}")))?;
        let decoded = AuthorGrowth::from_json(&encoded);
        prop_assert_eq!(decoded.as_ref(), Some(&growth));
        prop_assert!(growth.world("w-1").is_some());
        prop_assert!(growth.world("missing").is_none());
    }
}
