//! Audit and property-based tests for `id_worlds::creator_index` (Refs #20785).
//!
//! Covers `AuthorIndexBuilder::add_world` error paths and builder atomicity,
//! `JournalEntry::System` + `Committed` install tracking and `last_activity_ms`
//! max aggregation across `Issued`/`Revoked`, `Checkpoint`-only journal gap
//! pinning, `IndexOrder::RecentActivity` `Some(0)` vs `None` and `u64::MAX`
//! boundary behavior, case-insensitive `search` + `by_world` conservation, and
//! `fresh_or_rebuild` lazy-closure short-circuiting.
//!
//! # ABI.md Drift Audit (`2027-01-01T01:09:59Z`)
//!
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at base `5089b6950d39ebe8d43377838caf2152deb1e973`.
//!
//! - **Surface**: Pure Rust `id-worlds` property-based integration test suite for `creator_index`;
//!   defines no `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `roc_alloc` FFI symbols.
//! - **Drift Status**: Zero ABI drift detected; no Roc host/guest calling-convention boundary is
//!   crossed by this test module.

use std::collections::BTreeMap;
use std::io::Cursor;

use ed25519_dalek::SigningKey;
use id_worlds::creator_index::{
    AUTHOR_INDEX_SCHEMA_VERSION, AuthorIndex, AuthorIndexBuilder, IndexError, IndexOrder,
    IndexQuery, IndexStatus, ProgramEntry, RebuildReason, WorldEntry, fresh_or_rebuild,
};
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, record_fact,
};
use id_worlds::world::{
    JournalEntry, MAX_JOURNAL_VERSION, Participant, Records, WorldEvent, WorldEventKind,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn jsonl(entries: &[JournalEntry]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for entry in entries {
        let line = serde_json::to_vec(entry).map_err(|e| format!("{e}"))?;
        out.extend_from_slice(&line);
        out.push(b'\n');
    }
    Ok(out)
}

fn created(world_id: &str, version: u32) -> JournalEntry {
    JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    }
}

fn issued_at(id: u64, ts: Option<u64>) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("p-{id}"),
        },
        digest: format!("{id:064x}"),
        scopes: 1,
        parent: None,
        expires_at: None,
        uses: None,
        used: 0,
        subject: None,
        issued_at: ts,
    }
}

fn revoked_at(id: u64, ts: Option<u64>) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id: id,
        by: None,
        revoked_at: ts,
    }
}

fn system_install(seq: u64, module_hash: &str) -> JournalEntry {
    JournalEntry::System {
        event: WorldEvent {
            sequence: seq,
            participant_id: 0,
            kind: WorldEventKind::ProgramInstalled {
                module_hash: module_hash.to_owned(),
                seed: 1,
                provenance: None,
                trust: None,
            },
        },
    }
}

fn committed_install(seq: u64, module_hash: &str) -> JournalEntry {
    JournalEntry::Committed {
        event: WorldEvent {
            sequence: seq,
            participant_id: 1,
            kind: WorldEventKind::ProgramInstalled {
                module_hash: module_hash.to_owned(),
                seed: 2,
                provenance: None,
                trust: None,
            },
        },
    }
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `AuthorIndexBuilder::add_world` refuses missing header, wrong world id,
    /// unsupported journal version, malformed lines, duplicate worlds, and bad
    /// publish-state records without mutating the builder.
    #[test]
    fn prop_add_world_errors_are_atomic_and_preserve_builder(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        bad_ver in (MAX_JOURNAL_VERSION.saturating_add(1))..=(MAX_JOURNAL_VERSION.saturating_add(100)),
        key_byte in 1_u8..=250_u8,
    ) {
        prop_assume!(world_a != world_b);
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let author = encode_hex(&key.verifying_key().to_bytes());
        let mut builder = AuthorIndexBuilder::new(&author, 100)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        // 1. Empty journal -> MissingHeader.
        let err_empty = builder.add_world(&world_a, Cursor::new(b""), &Records::new());
        prop_assert!(matches!(err_empty, Err(IndexError::MissingHeader { .. })), "expected MissingHeader");

        // 2. Wrong world id in header -> WrongWorld.
        let wrong_bytes = jsonl(&[created(&world_b, 1)]).map_err(TestCaseError::fail)?;
        let err_wrong = builder.add_world(&world_a, Cursor::new(&wrong_bytes), &Records::new());
        prop_assert!(matches!(err_wrong, Err(IndexError::WrongWorld { .. })), "expected WrongWorld");

        // 3. Unsupported journal versions (0 and > MAX_JOURNAL_VERSION).
        let ver0_bytes = jsonl(&[created(&world_a, 0)]).map_err(TestCaseError::fail)?;
        let err_v0 = builder.add_world(&world_a, Cursor::new(&ver0_bytes), &Records::new());
        prop_assert!(matches!(err_v0, Err(IndexError::UnsupportedJournalVersion { version: 0, .. })), "expected UnsupportedJournalVersion version 0");

        let ver_hi_bytes = jsonl(&[created(&world_a, bad_ver)]).map_err(TestCaseError::fail)?;
        let err_hi = builder.add_world(&world_a, Cursor::new(&ver_hi_bytes), &Records::new());
        prop_assert!(matches!(err_hi, Err(IndexError::UnsupportedJournalVersion { .. })), "expected UnsupportedJournalVersion");

        // 4. Malformed line 2 -> Malformed { line: 2 }.
        let mut bad_line = jsonl(&[created(&world_a, 1)]).map_err(TestCaseError::fail)?;
        bad_line.extend_from_slice(b"{not-valid-json}\n");
        let err_mal = builder.add_world(&world_a, Cursor::new(&bad_line), &Records::new());
        prop_assert!(matches!(err_mal, Err(IndexError::Malformed { line: 2, .. })), "expected Malformed line 2");

        // 5. Malformed publish-state record -> Records error.
        let good_bytes = jsonl(&[created(&world_a, 1)]).map_err(TestCaseError::fail)?;
        let mut bad_records = Records::new();
        bad_records.insert(
            format!("{RECORD_KEY_PREFIX}broken"),
            serde_json::json!({ "not_a_fact": true }),
        );
        let err_rec = builder.add_world(&world_a, Cursor::new(&good_bytes), &bad_records);
        prop_assert!(matches!(err_rec, Err(IndexError::Records { .. })), "expected Records error");

        // Builder must still be completely clean: adding world_a now succeeds,
        // and adding world_a a second time fails with DuplicateWorld.
        builder
            .add_world(&world_a, Cursor::new(&good_bytes), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let err_dup = builder.add_world(&world_a, Cursor::new(&good_bytes), &Records::new());
        prop_assert!(matches!(err_dup, Err(IndexError::DuplicateWorld(_))));

        let index = builder.finish();
        prop_assert_eq!(index.worlds.len(), 1);
        prop_assert_eq!(&index.worlds[0].world_id, &world_a);
    }

    /// Verifies `last_activity_ms` tracks the maximum across `Issued` and
    /// `Revoked` timestamps, `installs` counts both `System` and `Committed`
    /// `ProgramInstalled` events, `installed` vs `active` flags distinguish
    /// historical from latest modules, and blank lines count toward bytes only.
    #[test]
    fn prop_activity_max_system_committed_installs_and_blank_line_bytes(
        world_id in world_id_strategy(),
        ts_a in any::<u64>(),
        ts_b in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&[7_u8; 32]);
        let author = encode_hex(&key.verifying_key().to_bytes());

        let bundle_v1 = export(
            b"payload-v1".to_vec(),
            ProgramSpec {
                name: "demo".into(),
                version: 1,
                licence: None,
                description: Some("First Version".into()),
                categories: &["tools"],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let bundle_v2 = export(
            b"payload-v2".to_vec(),
            ProgramSpec {
                name: "demo".into(),
                version: 2,
                licence: None,
                description: Some("Second Version".into()),
                categories: &["games"],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        )
        .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let id_v1 = bundle_v1.identity();
        let id_v2 = bundle_v2.identity();

        let entries = vec![
            created(&world_id, 1),
            issued_at(1, Some(ts_a)),
            revoked_at(1, Some(ts_b)),
            system_install(1, &id_v1.content_hash),
            committed_install(2, &id_v2.content_hash),
        ];
        let mut raw = b"\n".to_vec();
        raw.extend_from_slice(&jsonl(&entries).map_err(TestCaseError::fail)?);
        raw.push(b'\n');

        let mut records = Records::new();
        let fact_v1 = ProgramPublishFact::published(id_v1.clone(), bundle_v1.record())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let fact_v2 = ProgramPublishFact::draft(id_v2.clone());
        record_fact(&mut records, &fact_v1).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        record_fact(&mut records, &fact_v2).map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let mut builder = AuthorIndexBuilder::new(&author, 999)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        builder
            .add_world(&world_id, Cursor::new(&raw), &records)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let index = builder.finish();

        let world = index
            .world(&world_id)
            .ok_or_else(|| TestCaseError::fail("world missing from index"))?;
        prop_assert_eq!(world.journal_bytes, u64::try_from(raw.len()).unwrap_or(0));
        prop_assert_eq!(world.journal_entries, 5);
        prop_assert!(!world.torn_tail);
        prop_assert_eq!(world.installs, 2);
        prop_assert_eq!(world.active_module.as_deref(), Some(id_v2.content_hash.as_str()));
        prop_assert_eq!(world.last_activity_ms, Some(ts_a.max(ts_b)));

        prop_assert_eq!(index.programs.len(), 2);
        let p1 = &index.programs[0];
        let p2 = &index.programs[1];
        prop_assert_eq!(p1.program.version, 1);
        prop_assert!(p1.installed);
        prop_assert!(!p1.active);
        prop_assert_eq!(p1.description.as_deref(), Some("First Version"));
        prop_assert_eq!(&p1.tags, &vec!["tools".to_owned()]);

        prop_assert_eq!(p2.program.version, 2);
        prop_assert!(p2.installed);
        prop_assert!(p2.active);
        prop_assert_eq!(p2.description.as_deref(), None);
        prop_assert!(p2.tags.is_empty());

        // Case-insensitive search on description and tag finds only published v1.
        let hits = index.search(&IndexQuery {
            text: Some("FIRST version".to_owned()),
            tag: Some("TOOLS".to_owned()),
            state: Some(ProgramPublishState::Published),
            world_id: Some(world_id),
            order: IndexOrder::Name,
        });
        prop_assert_eq!(hits.len(), 1);
        prop_assert_eq!(hits[0].program.version, 1);
    }

    /// `IndexOrder::RecentActivity` ranks `Some(0)` strictly ahead of `None`,
    /// ranks larger timestamps first, and `by_world()` conserves all worlds
    /// (including empty ones) and all programs.
    #[test]
    fn prop_recent_activity_none_last_and_by_world_conservation(
        mid_ts in 1_u64..(u64::MAX - 2),
    ) {
        let author = "ab".repeat(32);
        let make_world = |id: &str, last_activity_ms: Option<u64>| WorldEntry {
            world_id: id.to_owned(),
            journal_bytes: 64,
            journal_entries: 1,
            journal_version: 1,
            torn_tail: false,
            installs: 0,
            active_module: None,
            last_activity_ms,
        };
        let make_prog = |world_id: &str, name: &str| ProgramEntry {
            world_id: world_id.to_owned(),
            program: ProgramIdentity {
                author: author.clone(),
                name: name.to_owned(),
                version: 1,
                content_hash: "cd".repeat(32),
            },
            state: ProgramPublishState::Draft,
            description: None,
            tags: Vec::new(),
            installed: false,
            active: false,
        };

        let index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: 1,
            worlds: vec![
                make_world("w-empty", None),
                make_world("w-none", None),
                make_world("w-zero", Some(0)),
                make_world("w-mid", Some(mid_ts)),
                make_world("w-max", Some(u64::MAX)),
            ],
            programs: vec![
                make_prog("w-none", "p-none"),
                make_prog("w-zero", "p-zero"),
                make_prog("w-mid", "p-mid"),
                make_prog("w-max", "p-max"),
            ],
        };

        let ordered = index.search(&IndexQuery {
            order: IndexOrder::RecentActivity,
            ..IndexQuery::default()
        });
        let names: Vec<&str> = ordered.iter().map(|p| p.program.name.as_str()).collect();
        prop_assert_eq!(names, vec!["p-max", "p-mid", "p-zero", "p-none"]);

        let grouped = index.by_world();
        prop_assert_eq!(grouped.len(), index.worlds.len());
        prop_assert!(grouped.get("w-empty").is_some_and(Vec::is_empty));
        let total_grouped: usize = grouped.values().map(Vec::len).sum();
        prop_assert_eq!(total_grouped, index.programs.len());
    }

    /// `fresh_or_rebuild` never invokes the rebuild closure when the stored
    /// index is valid, matches `author`, and is fresh; otherwise it invokes
    /// rebuild with the exact `RebuildReason`.
    #[test]
    fn prop_fresh_or_rebuild_short_circuits_and_classifies_reasons(
        world_id in world_id_strategy(),
        bytes in 1_u64..100_000_u64,
    ) {
        let author = "11".repeat(32);
        let other_author = "22".repeat(32);
        let stored_index = AuthorIndex {
            schema_version: AUTHOR_INDEX_SCHEMA_VERSION,
            author: author.clone(),
            built_at_ms: 50,
            worlds: vec![WorldEntry {
                world_id: world_id.clone(),
                journal_bytes: bytes,
                journal_entries: 1,
                journal_version: 1,
                torn_tail: false,
                installs: 0,
                active_module: None,
                last_activity_ms: None,
            }],
            programs: Vec::new(),
        };
        let wire = stored_index
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let mut current = BTreeMap::new();
        current.insert(world_id.clone(), bytes);

        // Fresh: rebuild closure must NOT run.
        let mut called = false;
        let (out, status) = fresh_or_rebuild::<String>(Some(&wire), &author, &current, || {
            called = true;
            Err("rebuild should not be called when fresh".to_owned())
        })
        .map_err(TestCaseError::fail)?;
        prop_assert!(!called);
        prop_assert_eq!(status, IndexStatus::Fresh);
        prop_assert_eq!(out, stored_index.clone());

        // Missing -> RebuildReason::Missing.
        let (_, st_missing) = fresh_or_rebuild::<String>(None, &author, &current, || {
            Ok(stored_index.clone())
        })
        .map_err(TestCaseError::fail)?;
        prop_assert_eq!(st_missing, IndexStatus::Rebuilt(RebuildReason::Missing));

        // OtherAuthor -> RebuildReason::OtherAuthor.
        let (_, st_other) =
            fresh_or_rebuild::<String>(Some(&wire), &other_author, &current, || {
                Ok(stored_index.clone())
            })
            .map_err(TestCaseError::fail)?;
        prop_assert_eq!(st_other, IndexStatus::Rebuilt(RebuildReason::OtherAuthor));

        // Changed journal bytes -> RebuildReason::Stale with world in `changed`.
        let mut grown = BTreeMap::new();
        grown.insert(world_id.clone(), bytes.saturating_add(1));
        let (_, st_stale) = fresh_or_rebuild::<String>(Some(&wire), &author, &grown, || {
            Ok(stored_index.clone())
        })
        .map_err(TestCaseError::fail)?;
        prop_assert!(matches!(
            st_stale,
            IndexStatus::Rebuilt(RebuildReason::Stale(ref s)) if s.changed == vec![world_id]
        ));
    }
}

#[test]
fn checkpoint_only_journal_pins_current_active_module_gap() -> Result<(), String> {
    let author = "aa".repeat(32);
    let mut builder = AuthorIndexBuilder::new(&author, 10).map_err(|e| format!("{e}"))?;
    let checkpoint = JournalEntry::Checkpoint {
        sequence: 1,
        module_hash: "ff".repeat(32),
        seed: 1,
        provenance: None,
        execution_profile: None,
        caps_ceiling: None,
        schedules: None,
        kv: None,
        blobs: None,
        transfers: None,
        lease: None,
        snapshot: String::new(),
        events: Vec::new(),
        admin_history: None,
        open_presence: None,
    };
    let raw = jsonl(&[created("compacted", 1), checkpoint])?;
    builder
        .add_world("compacted", Cursor::new(&raw), &Records::new())
        .map_err(|e| format!("{e}"))?;
    let index = builder.finish();
    let world = index
        .world("compacted")
        .ok_or_else(|| "compacted world missing".to_owned())?;
    if world.active_module.is_some() || world.installs != 0 {
        return Err(format!(
            "expected current checkpoint-only behavior (active_module: None, installs: 0), got {world:?}"
        ));
    }
    Ok(())
}
