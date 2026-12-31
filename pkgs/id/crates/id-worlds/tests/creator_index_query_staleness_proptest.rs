//! Property-based tests for `id_worlds::creator_index` builder validation,
//! staleness partitioning, `fresh_or_rebuild` precedence, search filtering and
//! ordering, `by_world` grouping, and JSON schema-version gating.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, ProgramEntry, RebuildReason, WorldEntry, fresh_or_rebuild,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn bytes_to_lower_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn arb_hex32() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|b| bytes_to_lower_hex(&b))
}

fn arb_state() -> impl Strategy<Value = ProgramPublishState> {
    prop_oneof![
        Just(ProgramPublishState::Draft),
        Just(ProgramPublishState::Published),
    ]
}

fn arb_world_entry(world_id: String) -> impl Strategy<Value = WorldEntry> {
    (
        1u64..100_000u64,
        1u64..500u64,
        1u32..=MAX_JOURNAL_VERSION,
        any::<bool>(),
        0u64..20u64,
        prop_oneof![Just(None), (0u64..1_000_000u64).prop_map(Some)],
    )
        .prop_map(
            move |(
                journal_bytes,
                journal_entries,
                journal_version,
                torn_tail,
                installs,
                last_activity_ms,
            )| WorldEntry {
                world_id: world_id.clone(),
                journal_bytes,
                journal_entries,
                journal_version,
                torn_tail,
                installs,
                active_module: None,
                last_activity_ms,
            },
        )
}

fn arb_author_index() -> impl Strategy<Value = AuthorIndex> {
    (
        arb_hex32(),
        any::<u64>(),
        prop::collection::btree_set("[a-z0-9-]{2,10}", 1..6),
    )
        .prop_flat_map(|(author, built_at_ms, world_ids)| {
            let world_id_vec: Vec<String> = world_ids.into_iter().collect();
            let world_strats: Vec<_> = world_id_vec.iter().cloned().map(arb_world_entry).collect();
            let prog_strat = prop::collection::vec(
                (
                    0usize..world_id_vec.len(),
                    "[a-z]{2,8}",
                    1u64..10u64,
                    arb_hex32(),
                    arb_state(),
                    prop_oneof![Just(None), "[a-zA-Z0-9 ]{1,16}".prop_map(Some)],
                    prop::collection::vec("[a-zA-Z]{2,8}", 0..4),
                    any::<bool>(),
                    any::<bool>(),
                ),
                0..10,
            );
            (
                Just(author),
                Just(built_at_ms),
                Just(world_id_vec),
                world_strats,
                prog_strat,
            )
        })
        .prop_map(|(author, built_at_ms, world_id_vec, worlds, raw_progs)| {
            let mut programs: Vec<ProgramEntry> = raw_progs
                .into_iter()
                .map(
                    |(
                        w_idx,
                        name,
                        version,
                        content_hash,
                        state,
                        description,
                        tags,
                        installed,
                        active,
                    )| {
                        ProgramEntry {
                            world_id: world_id_vec[w_idx].clone(),
                            program: ProgramIdentity {
                                author: author.clone(),
                                name,
                                version,
                                content_hash,
                            },
                            state,
                            description,
                            tags,
                            installed,
                            active,
                        }
                    },
                )
                .collect();
            programs.sort_by(|a, b| {
                (&a.world_id, &a.program.name, a.program.version).cmp(&(
                    &b.world_id,
                    &b.program.name,
                    b.program.version,
                ))
            });
            AuthorIndex {
                schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
                author,
                built_at_ms,
                worlds,
                programs,
            }
        })
}

proptest! {
    #[test]
    fn builder_rejects_bad_author_header_version_and_duplicate_world(
        author in arb_hex32(),
        bad_author in "[a-z0-9]{0,63}",
        world_id in "[a-z0-9-]{2,12}",
        other_world in "other-[a-z0-9]{2,8}",
        built_at_ms in any::<u64>(),
    ) {
        prop_assert!(matches!(
            AuthorIndexBuilder::new(&bad_author, built_at_ms),
            Err(IndexError::Author)
        ));

        let created = AuthorIndexBuilder::new(&author, built_at_ms);
        prop_assert!(created.is_ok());
        if let Ok(mut builder) = created {
            let records = Records::default();

            // Empty journal -> MissingHeader.
            prop_assert!(matches!(
                builder.add_world(&world_id, Cursor::new(Vec::<u8>::new()), &records),
                Err(IndexError::MissingHeader { .. })
            ), "expected MissingHeader");

            // Wrong world in header -> WrongWorld.
            let wrong_header = serde_json::to_string(&JournalEntry::Created {
                world_id: other_world,
                version: 1,
            });
            prop_assert!(wrong_header.is_ok());
            if let Ok(line) = wrong_header {
                let bytes = format!("{line}\n").into_bytes();
                prop_assert!(matches!(
                    builder.add_world(&world_id, Cursor::new(bytes), &records),
                    Err(IndexError::WrongWorld { .. })
                ), "expected WrongWorld");
            }

            // Unsupported journal version -> UnsupportedJournalVersion.
            let bad_ver = serde_json::to_string(&JournalEntry::Created {
                world_id: world_id.clone(),
                version: MAX_JOURNAL_VERSION.saturating_add(1),
            });
            prop_assert!(bad_ver.is_ok());
            if let Ok(line) = bad_ver {
                let bytes = format!("{line}\n").into_bytes();
                prop_assert!(matches!(
                    builder.add_world(&world_id, Cursor::new(bytes), &records),
                    Err(IndexError::UnsupportedJournalVersion { .. })
                ), "expected UnsupportedJournalVersion");
            }

            // Valid header + unterminated torn tail succeeds and flags torn_tail = true.
            let ok_header = serde_json::to_string(&JournalEntry::Created {
                world_id: world_id.clone(),
                version: 1,
            });
            prop_assert!(ok_header.is_ok());
            if let Ok(line) = ok_header {
                let complete_len = u64::try_from(line.len().saturating_add(1)).unwrap_or(u64::MAX);
                let with_torn_tail = format!("{line}\n{{\"partial\":").into_bytes();
                prop_assert!(builder.add_world(&world_id, Cursor::new(with_torn_tail), &records).is_ok());

                // Duplicate world is rejected without corrupting builder.
                let dup_bytes = format!("{line}\n").into_bytes();
                prop_assert!(matches!(
                    builder.add_world(&world_id, Cursor::new(dup_bytes), &records),
                    Err(IndexError::DuplicateWorld(ref dup)) if dup == &world_id
                ));

                let index = builder.finish();
                prop_assert_eq!(index.schema_version, AUTHOR_INDEX_SCHEMA_VERSION);
                prop_assert_eq!(index.worlds.len(), 1);
                let entry = index.world(&world_id);
                prop_assert!(entry.is_some());
                if let Some(w) = entry {
                    prop_assert!(w.torn_tail);
                    prop_assert_eq!(w.journal_bytes, complete_len);
                    prop_assert_eq!(w.journal_entries, 1);
                }
            }
        }
    }

    #[test]
    fn staleness_partitions_changed_added_and_removed_worlds(
        index in arb_author_index(),
        delta_map in prop::collection::btree_map("[a-z0-9-]{2,10}", 0u64..100_000u64, 0..8),
    ) {
        let mut current = BTreeMap::new();
        for w in &index.worlds {
            current.insert(w.world_id.clone(), w.journal_bytes);
        }
        // Matching current map must be strictly fresh.
        prop_assert!(index.staleness(&current).is_fresh());

        // Compare against arbitrary `delta_map`.
        let st = index.staleness(&delta_map);
        let indexed_ids: BTreeSet<&str> = index.worlds.iter().map(|w| w.world_id.as_str()).collect();

        let expected_removed: Vec<String> = index
            .worlds
            .iter()
            .filter(|w| !delta_map.contains_key(&w.world_id))
            .map(|w| w.world_id.clone())
            .collect();
        let expected_changed: Vec<String> = index
            .worlds
            .iter()
            .filter(|w| delta_map.get(&w.world_id).is_some_and(|&b| b != w.journal_bytes))
            .map(|w| w.world_id.clone())
            .collect();
        let expected_added: Vec<String> = delta_map
            .keys()
            .filter(|id| !indexed_ids.contains(id.as_str()))
            .cloned()
            .collect();

        prop_assert_eq!(&st.removed, &expected_removed);
        prop_assert_eq!(&st.changed, &expected_changed);
        prop_assert_eq!(&st.added, &expected_added);
        prop_assert_eq!(
            st.is_fresh(),
            expected_removed.is_empty() && expected_changed.is_empty() && expected_added.is_empty()
        );
    }

    #[test]
    fn fresh_or_rebuild_precedence_and_lazy_rebuild(
        index in arb_author_index(),
        other_author in arb_hex32(),
        wrong_version in (0u32..10u32).prop_filter("wrong ver", |&v| v != AUTHOR_INDEX_SCHEMA_VERSION),
    ) {
        prop_assume!(other_author != index.author);
        let mut current = BTreeMap::new();
        for w in &index.worlds {
            current.insert(w.world_id.clone(), w.journal_bytes);
        }

        let encoded = index.to_json();
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            // 1. Fresh index returns IndexStatus::Fresh without calling rebuild.
            let mut called = false;
            let res: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&json), &index.author, &current, || {
                    called = true;
                    Ok(index.clone())
                });
            prop_assert!(!called);
            prop_assert_eq!(res, Ok((index.clone(), IndexStatus::Fresh)));

            // 2. Missing stored index -> RebuildReason::Missing.
            let res_missing: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(None, &index.author, &current, || Ok(index.clone()));
            prop_assert_eq!(
                res_missing,
                Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::Missing)))
            );

            // 3. Unreadable / wrong schema version -> RebuildReason::Unreadable.
            let wrong_ver = format!(
                "{{\"schema_version\":{wrong_version},\"author\":\"{}\",\"built_at_ms\":0,\"worlds\":[],\"programs\":[]}}",
                index.author
            );
            let res_bad: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&wrong_ver), &index.author, &current, || Ok(index.clone()));
            prop_assert_eq!(
                res_bad,
                Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::Unreadable)))
            );

            // 4. Different author -> RebuildReason::OtherAuthor.
            let res_other: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&json), &other_author, &current, || Ok(index.clone()));
            prop_assert_eq!(
                res_other,
                Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::OtherAuthor)))
            );

            // 5. Stale current map -> RebuildReason::Stale.
            let mut stale_map = current.clone();
            stale_map.insert("brand-new-world".to_owned(), 42);
            let expected_staleness = index.staleness(&stale_map);
            let res_stale: Result<(AuthorIndex, IndexStatus), &'static str> =
                fresh_or_rebuild(Some(&json), &index.author, &stale_map, || Ok(index.clone()));
            prop_assert_eq!(
                res_stale,
                Ok((index.clone(), IndexStatus::Rebuilt(RebuildReason::Stale(expected_staleness))))
            );
        }
    }

    #[test]
    fn search_filtering_ordering_and_by_world_partition(
        index in arb_author_index(),
        state_filter in prop_oneof![Just(None), arb_state().prop_map(Some)],
        text_filter in prop_oneof![Just(None), "[a-zA-Z]{1,3}".prop_map(Some)],
        order in prop_oneof![
            Just(IndexOrder::Name),
            Just(IndexOrder::World),
            Just(IndexOrder::RecentActivity),
        ],
    ) {
        let query = IndexQuery {
            text: text_filter.clone(),
            tag: None,
            state: state_filter,
            world_id: None,
            order,
        };
        let hits = index.search(&query);

        // Every returned entry satisfies all active filters.
        let needle = text_filter.as_deref().map(str::to_lowercase);
        for p in &hits {
            if let Some(st) = state_filter {
                prop_assert_eq!(p.state, st);
            }
            if let Some(ref n) = needle {
                let matched = p.program.name.to_lowercase().contains(n)
                    || p.world_id.to_lowercase().contains(n)
                    || p.description
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(n));
                prop_assert!(matched);
            }
        }

        // Verify ordering invariant across consecutive pairs.
        for pair in hits.windows(2) {
            let a = pair[0];
            let b = pair[1];
            match order {
                IndexOrder::Name => {
                    prop_assert!(
                        (&a.program.name, a.program.version, &a.world_id)
                            <= (&b.program.name, b.program.version, &b.world_id)
                    );
                }
                IndexOrder::World => {
                    prop_assert!(
                        (&a.world_id, &a.program.name, a.program.version)
                            <= (&b.world_id, &b.program.name, b.program.version)
                    );
                }
                IndexOrder::RecentActivity => {
                    let act = |p: &ProgramEntry| {
                        index
                            .world(&p.world_id)
                            .and_then(|w| w.last_activity_ms)
                            .map_or(0, |t| t.saturating_add(1))
                    };
                    prop_assert!(
                        act(a) > act(b)
                            || (act(a) == act(b)
                                && (&a.program.name, a.program.version)
                                    <= (&b.program.name, b.program.version))
                    );
                }
            }
        }

        // `by_world` includes every world in `index.worlds` and partitions all programs.
        let grouped = index.by_world();
        for w in &index.worlds {
            prop_assert!(grouped.contains_key(w.world_id.as_str()));
        }
        let total_grouped: usize = grouped.values().map(Vec::len).sum();
        prop_assert_eq!(total_grouped, index.programs.len());
    }
}
