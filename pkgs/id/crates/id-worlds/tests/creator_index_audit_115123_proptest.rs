//! Additive property-based and boundary tests for `id_worlds::creator_index`
//! (`AuthorIndex`, `AuthorIndexBuilder`, journal projection invariants,
//! search/ordering contracts, strict serde rejection, and `fresh_or_rebuild`;
//! Refs #20785).

use std::collections::BTreeMap;

use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, ProgramEntry, RebuildReason, WorldEntry, fresh_or_rebuild,
};
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::ProgramPublishState;
use id_worlds::world::{MAX_JOURNAL_VERSION, Records};
use proptest::prelude::*;

fn test_author_hex() -> String {
    "ab".repeat(32)
}

fn header_line(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "created",
            "world_id": world_id,
            "version": version
        })
    )
}

fn issued_line(id: u64, at_ms: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "issued",
            "participant": {"id": id, "display_name": format!("p{id}")},
            "digest": "00".repeat(32),
            "scopes": 1,
            "issued_at": at_ms
        })
    )
}

fn revoked_line(id: u64, at_ms: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "revoked",
            "participant_id": id,
            "by": null,
            "revoked_at": at_ms
        })
    )
}

fn install_line(sequence: u64, module_hash: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "committed",
            "event": {
                "sequence": sequence,
                "participant_id": 0,
                "kind": {
                    "kind": "program_installed",
                    "data": {"module_hash": module_hash}
                }
            }
        })
    )
}

#[derive(Clone, Debug)]
enum JournalOp {
    Issued(u64),
    Revoked(u64),
    Install(u8),
    BlankLine,
}

fn journal_op_strategy() -> impl Strategy<Value = JournalOp> {
    prop_oneof![
        any::<u64>().prop_map(JournalOp::Issued),
        any::<u64>().prop_map(JournalOp::Revoked),
        (0_u8..16_u8).prop_map(JournalOp::Install),
        Just(JournalOp::BlankLine),
    ]
}

fn make_program(
    author: &str,
    world_id: &str,
    name: &str,
    version: u64,
    state: ProgramPublishState,
    description: Option<&str>,
    tags: Vec<String>,
) -> ProgramEntry {
    ProgramEntry {
        world_id: world_id.to_owned(),
        program: ProgramIdentity {
            author: author.to_owned(),
            name: name.to_owned(),
            version,
            content_hash: format!("{version:064x}"),
        },
        state,
        description: description.map(str::to_owned),
        tags,
        installed: false,
        active: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_journal_activity_installs_and_active_module_invariants(
        ops in proptest::collection::vec(journal_op_strategy(), 0..=40),
        with_torn_tail in any::<bool>(),
    ) {
        let author = test_author_hex();
        let Ok(mut builder) = AuthorIndexBuilder::new(&author, 1000) else {
            return Err(TestCaseError::fail("valid 64-char hex author must construct builder"));
        };

        let mut journal = header_line("world-alpha", MAX_JOURNAL_VERSION);
        let mut expected_entries: u64 = 1;
        let mut expected_installs: u64 = 0;
        let mut expected_active: Option<String> = None;
        let mut expected_activity: Option<u64> = None;

        for (idx, op) in ops.iter().enumerate() {
            let seq = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
            match op {
                JournalOp::Issued(at_ms) => {
                    journal.push_str(&issued_line(seq, *at_ms));
                    expected_entries = expected_entries.saturating_add(1);
                    expected_activity = Some(expected_activity.map_or(*at_ms, |t| t.max(*at_ms)));
                }
                JournalOp::Revoked(at_ms) => {
                    journal.push_str(&revoked_line(seq, *at_ms));
                    expected_entries = expected_entries.saturating_add(1);
                    expected_activity = Some(expected_activity.map_or(*at_ms, |t| t.max(*at_ms)));
                }
                JournalOp::Install(tag) => {
                    let hash = format!("{tag:064x}");
                    journal.push_str(&install_line(seq, &hash));
                    expected_entries = expected_entries.saturating_add(1);
                    expected_installs = expected_installs.saturating_add(1);
                    expected_active = Some(hash);
                }
                JournalOp::BlankLine => {
                    journal.push('\n');
                }
            }
        }

        let complete_bytes = u64::try_from(journal.len()).unwrap_or(u64::MAX);
        if with_torn_tail {
            journal.push_str("{\"entry\":\"issued\",\"truncated\":true");
        }

        let records = Records::new();
        prop_assert!(builder.add_world("world-alpha", journal.as_bytes(), &records).is_ok());

        let index = builder.finish();
        let Some(world) = index.world("world-alpha") else {
            return Err(TestCaseError::fail("indexed world must be retrievable"));
        };

        prop_assert_eq!(world.journal_bytes, complete_bytes);
        prop_assert_eq!(world.journal_entries, expected_entries);
        prop_assert_eq!(world.journal_version, MAX_JOURNAL_VERSION);
        prop_assert_eq!(world.torn_tail, with_torn_tail);
        prop_assert_eq!(world.installs, expected_installs);
        prop_assert_eq!(&world.active_module, &expected_active);
        prop_assert_eq!(world.last_activity_ms, expected_activity);
    }

    #[test]
    fn prop_search_filters_and_orders_hold_over_synthetic_indexes(
        act_a in prop::option::of(any::<u64>()),
        act_b in prop::option::of(any::<u64>()),
        v1 in 1_u64..100_u64,
        v2 in 1_u64..100_u64,
        v3 in 1_u64..100_u64,
    ) {
        let author = test_author_hex();
        let worlds = vec![
            WorldEntry {
                world_id: "w-alpha".to_owned(),
                journal_bytes: 100,
                journal_entries: 1,
                journal_version: MAX_JOURNAL_VERSION,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: act_a,
            },
            WorldEntry {
                world_id: "w-beta".to_owned(),
                journal_bytes: 200,
                journal_entries: 1,
                journal_version: MAX_JOURNAL_VERSION,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: act_b,
            },
            WorldEntry {
                world_id: "w-empty".to_owned(),
                journal_bytes: 50,
                journal_entries: 1,
                journal_version: MAX_JOURNAL_VERSION,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: None,
            },
        ];

        let programs = vec![
            make_program(
                &author,
                "w-alpha",
                "zeta",
                v1,
                ProgramPublishState::Published,
                Some("Arcade Puzzle"),
                vec!["Games".to_owned(), "Logic".to_owned()],
            ),
            make_program(
                &author,
                "w-beta",
                "alpha",
                v2,
                ProgramPublishState::Draft,
                None,
                Vec::new(),
            ),
            make_program(
                &author,
                "w-alpha",
                "alpha",
                v3,
                ProgramPublishState::Published,
                Some("Canvas Studio"),
                vec!["Art".to_owned()],
            ),
        ];

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author,
            built_at_ms: 42,
            worlds,
            programs,
        };

        // Name order must be sorted by (name, version, world_id).
        let by_name = index.search(&IndexQuery {
            order: IndexOrder::Name,
            ..IndexQuery::default()
        });
        prop_assert_eq!(by_name.len(), 3);
        for pair in by_name.windows(2) {
            let a = (&pair[0].program.name, pair[0].program.version, &pair[0].world_id);
            let b = (&pair[1].program.name, pair[1].program.version, &pair[1].world_id);
            prop_assert!(a <= b);
        }

        // World order must be sorted by (world_id, name, version).
        let by_world_order = index.search(&IndexQuery {
            order: IndexOrder::World,
            ..IndexQuery::default()
        });
        prop_assert_eq!(by_world_order.len(), 3);
        for pair in by_world_order.windows(2) {
            let a = (&pair[0].world_id, &pair[0].program.name, pair[0].program.version);
            let b = (&pair[1].world_id, &pair[1].program.name, pair[1].program.version);
            prop_assert!(a <= b);
        }

        // Case-insensitive tag filter and state filter.
        let logic_hits = index.search(&IndexQuery {
            tag: Some("lOgIc".to_owned()),
            ..IndexQuery::default()
        });
        prop_assert_eq!(logic_hits.len(), 1);
        prop_assert_eq!(logic_hits[0].program.name.as_str(), "zeta");

        let draft_hits = index.search(&IndexQuery {
            state: Some(ProgramPublishState::Draft),
            ..IndexQuery::default()
        });
        prop_assert_eq!(draft_hits.len(), 1);
        prop_assert_eq!(draft_hits[0].world_id.as_str(), "w-beta");

        // by_world includes empty worlds and preserves total program count.
        let grouped = index.by_world();
        prop_assert_eq!(grouped.len(), 3);
        prop_assert!(grouped.get("w-empty").is_some_and(Vec::is_empty));
        let total_grouped: usize = grouped.values().map(Vec::len).sum();
        prop_assert_eq!(total_grouped, index.programs.len());
    }

    #[test]
    fn prop_from_json_rejects_unknown_fields_and_wrong_schema_version(
        built_at_ms in any::<u64>(),
        bad_version in (2_u32..1000_u32),
    ) {
        let author = test_author_hex();
        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms,
            worlds: vec![WorldEntry {
                world_id: "w1".to_owned(),
                journal_bytes: 64,
                journal_entries: 1,
                journal_version: MAX_JOURNAL_VERSION,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: Some(10),
            }],
            programs: Vec::new(),
        };

        let Ok(json) = index.to_json() else {
            return Err(TestCaseError::fail("AuthorIndex::to_json must succeed"));
        };
        prop_assert_eq!(AuthorIndex::from_json(&json), Some(index.clone()));

        // Injecting an unknown top-level field must be rejected by deny_unknown_fields.
        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("serialized JSON must parse as Value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        let Ok(tampered_json) = serde_json::to_string(&val) else {
            return Err(TestCaseError::fail("tampered Value must serialize"));
        };
        prop_assert!(AuthorIndex::from_json(&tampered_json).is_none());

        let current = BTreeMap::from([("w1".to_owned(), 64_u64)]);
        let res = fresh_or_rebuild(Some(&tampered_json), &author, &current, move || {
            Ok::<AuthorIndex, IndexError>(index)
        });
        prop_assert!(matches!(res, Ok((_, IndexStatus::Rebuilt(RebuildReason::Unreadable)))));

        // Wrong schema_version must be rejected.
        let Ok(mut ver_val) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("serialized JSON must parse as Value"));
        };
        if let Some(obj) = ver_val.as_object_mut() {
            obj.insert("schema_version".to_owned(), serde_json::json!(bad_version));
        }
        let Ok(bad_ver_json) = serde_json::to_string(&ver_val) else {
            return Err(TestCaseError::fail("bad version Value must serialize"));
        };
        prop_assert!(AuthorIndex::from_json(&bad_ver_json).is_none());
    }

    #[test]
    fn prop_builder_refuses_malformed_or_wrong_world_without_mutating_state(
        bad_kind in 0_u8..4_u8,
    ) {
        let author = test_author_hex();
        let Ok(mut builder) = AuthorIndexBuilder::new(&author, 500) else {
            return Err(TestCaseError::fail("valid builder must construct"));
        };
        let records = Records::new();
        let good_journal = header_line("good-world", MAX_JOURNAL_VERSION);
        prop_assert!(builder.add_world("good-world", good_journal.as_bytes(), &records).is_ok());

        match bad_kind {
            0 => {
                // Duplicate world
                let res = builder.add_world("good-world", good_journal.as_bytes(), &records);
                prop_assert!(matches!(res, Err(IndexError::DuplicateWorld(_))));
            }
            1 => {
                // Wrong world in header
                let wrong = header_line("other-world", MAX_JOURNAL_VERSION);
                let res = builder.add_world("bad-world", wrong.as_bytes(), &records);
                let is_wrong_world = matches!(res, Err(IndexError::WrongWorld { .. }));
                prop_assert!(is_wrong_world);
            }
            2 => {
                // Unsupported journal version
                let future = header_line("bad-world", MAX_JOURNAL_VERSION.saturating_add(1));
                let res = builder.add_world("bad-world", future.as_bytes(), &records);
                let is_unsupported =
                    matches!(res, Err(IndexError::UnsupportedJournalVersion { .. }));
                prop_assert!(is_unsupported);
            }
            _ => {
                // Malformed JSON line
                let malformed = format!("{}not-valid-json\n", header_line("bad-world", MAX_JOURNAL_VERSION));
                let res = builder.add_world("bad-world", malformed.as_bytes(), &records);
                let is_malformed_line_2 =
                    matches!(res, Err(IndexError::Malformed { line: 2, .. }));
                prop_assert!(is_malformed_line_2);
            }
        }

        let index = builder.finish();
        prop_assert_eq!(index.worlds.len(), 1);
        prop_assert!(index.world("good-world").is_some());
        prop_assert!(index.world("bad-world").is_none());
    }
}

#[test]
fn boundary_journal_version_zero_empty_and_revoked_activity_edge_cases() {
    let author = test_author_hex();
    let Ok(mut builder) = AuthorIndexBuilder::new(&author, 10) else {
        unreachable!("valid 64-char hex author must construct builder");
    };
    let records = Records::new();

    // Empty journal -> MissingHeader.
    assert!(matches!(
        builder.add_world("empty", b"".as_slice(), &records),
        Err(IndexError::MissingHeader { .. })
    ));

    // Version 0 -> UnsupportedJournalVersion.
    let v0 = header_line("v0-world", 0);
    assert!(matches!(
        builder.add_world("v0-world", v0.as_bytes(), &records),
        Err(IndexError::UnsupportedJournalVersion { version: 0, .. })
    ));

    // Revoked entry updates last_activity_ms cleanly.
    let revoked_journal = format!(
        "{}{}",
        header_line("rev-world", MAX_JOURNAL_VERSION),
        revoked_line(7, 12_345)
    );
    assert!(
        builder
            .add_world("rev-world", revoked_journal.as_bytes(), &records)
            .is_ok()
    );
    let index = builder.finish();
    let Some(rev_world) = index.world("rev-world") else {
        unreachable!("rev-world must be present in the finished index");
    };
    assert_eq!(rev_world.last_activity_ms, Some(12_345));
    assert_eq!(rev_world.journal_entries, 2);
}

#[test]
fn boundary_recent_activity_u64_max_and_none_ordering_and_fresh_or_rebuild_error_propagation() {
    let author = test_author_hex();
    let worlds = vec![
        WorldEntry {
            world_id: "w-none".to_owned(),
            journal_bytes: 10,
            journal_entries: 1,
            journal_version: MAX_JOURNAL_VERSION,
            torn_tail: false,
            installs: 0,
            active_module: None,
            last_activity_ms: None,
        },
        WorldEntry {
            world_id: "w-zero".to_owned(),
            journal_bytes: 10,
            journal_entries: 1,
            journal_version: MAX_JOURNAL_VERSION,
            torn_tail: false,
            installs: 0,
            active_module: None,
            last_activity_ms: Some(0),
        },
        WorldEntry {
            world_id: "w-max".to_owned(),
            journal_bytes: 10,
            journal_entries: 1,
            journal_version: MAX_JOURNAL_VERSION,
            torn_tail: false,
            installs: 0,
            active_module: None,
            last_activity_ms: Some(u64::MAX),
        },
    ];
    let programs = vec![
        make_program(
            &author,
            "w-none",
            "p-none",
            1,
            ProgramPublishState::Draft,
            None,
            Vec::new(),
        ),
        make_program(
            &author,
            "w-zero",
            "p-zero",
            1,
            ProgramPublishState::Draft,
            None,
            Vec::new(),
        ),
        make_program(
            &author,
            "w-max",
            "p-max",
            1,
            ProgramPublishState::Draft,
            None,
            Vec::new(),
        ),
    ];
    let index = AuthorIndex {
        schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
        author: author.clone(),
        built_at_ms: 99,
        worlds,
        programs,
    };

    let ordered = index.search(&IndexQuery {
        order: IndexOrder::RecentActivity,
        ..IndexQuery::default()
    });
    let names: Vec<&str> = ordered.iter().map(|p| p.program.name.as_str()).collect();
    assert_eq!(names, vec!["p-max", "p-zero", "p-none"]);

    // Fresh index must not invoke rebuild closure.
    let Ok(json) = index.to_json() else {
        unreachable!("AuthorIndex::to_json must succeed");
    };
    let current = BTreeMap::from([
        ("w-none".to_owned(), 10_u64),
        ("w-zero".to_owned(), 10_u64),
        ("w-max".to_owned(), 10_u64),
    ]);
    let mut rebuild_called = false;
    let fresh_res = fresh_or_rebuild(Some(&json), &author, &current, || {
        rebuild_called = true;
        Err::<AuthorIndex, &'static str>("must not be called")
    });
    assert!(matches!(fresh_res, Ok((_, IndexStatus::Fresh))));
    assert!(!rebuild_called);

    // Missing index propagates rebuild error cleanly.
    let err_res = fresh_or_rebuild(None, &author, &current, || {
        Err::<AuthorIndex, &'static str>("rebuild failed")
    });
    assert_eq!(err_res, Err("rebuild failed"));
}
