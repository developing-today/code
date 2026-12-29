use super::*;
use crate::stage::provision_staging_db;
use crate::sweep::{FilterOutcome, ReasonCode, filter_candidate};
use std::collections::HashSet;

const OWNER: &str = "aa01";
const OWNER2: &str = "aa02";
const STRANGER: &str = "bb01";

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atlas-id-leg-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn ev(author: &str, seq: u64, text: &str) -> IdEvent {
    IdEvent {
        author: author.to_string(),
        seq,
        id: format!("{author}-{seq}"),
        group: None,
        applied: true,
        kind: "note".to_string(),
        text: Some(text.to_string()),
        blobs: Vec::new(),
        secret: false,
    }
}

fn chain(author: &str, next_seq: u64) -> IdChain {
    IdChain {
        author: author.to_string(),
        next_seq,
        oldest_seq: 0,
    }
}

fn feed(chains: Vec<IdChain>, events: Vec<IdEvent>) -> IdFeed {
    IdFeed {
        chains,
        events: events
            .into_iter()
            .map(|e| ((e.author.clone(), e.seq), e))
            .collect(),
    }
}

fn gate() -> IdGate {
    IdGate {
        owners: [OWNER, OWNER2].iter().map(ToString::to_string).collect(),
        group_rosters: BTreeMap::new(),
    }
}

fn refs(plan: &IdPlan) -> Vec<String> {
    plan.items
        .iter()
        .map(|item| item.facts.source_ref.clone())
        .collect()
}

fn measurements() -> Measurements {
    Measurements {
        src_free_bytes: 20 * 1024 * 1024 * 1024,
        src_volume_bytes: 20 * 1024 * 1024 * 1024,
        stg_free_bytes: 20 * 1024 * 1024 * 1024,
        ..Measurements::default()
    }
}

/// Oracle: the JSONL form round-trips chains and events; a duplicate
/// chain and a malformed line are refused with the line number.
#[test]
fn feed_parses_lines_and_refuses_duplicates() {
    let text = format!(
        "{}\n\n{}\n",
        serde_json::json!({"chain": {"author": OWNER, "next_seq": 1}}),
        serde_json::json!({"event": {"author": OWNER, "seq": 0, "id": "e0", "applied": true, "text": "hi"}}),
    );
    let parsed = IdFeed::from_jsonl(&text).expect("feed parses");
    assert_eq!(parsed.chains().expect("chains"), vec![chain(OWNER, 1)]);
    let event = parsed.event(OWNER, 0).expect("read").expect("event");
    assert_eq!(event.text.as_deref(), Some("hi"));
    assert!(parsed.event(OWNER, 1).expect("read").is_none());

    let dup = format!(
        "{}\n{}\n",
        serde_json::json!({"chain": {"author": OWNER, "next_seq": 1}}),
        serde_json::json!({"chain": {"author": OWNER, "next_seq": 2}}),
    );
    let event = |text| serde_json::json!({"event": ev(OWNER, 0, text)});
    let conflict = format!("{}\n{}", event("first"), event("second"));
    let conflict = IdFeed::from_jsonl(&conflict).expect_err("conflicting positions refused");
    assert!(conflict.to_string().contains("duplicate event position"));
    let err = IdFeed::from_jsonl(&dup).expect_err("duplicate chain refused");
    assert!(err.to_string().contains("line 2"), "{err}");

    let err = IdFeed::from_jsonl("{\"nope\": 1}").expect_err("bad line refused");
    assert!(err.to_string().contains("line 1"), "{err}");
}

/// Oracle: inventory §5a — own identities only; a group only when its
/// whole known roster is the owner's.
#[test]
fn gate_admits_owner_events_and_all_owner_groups_only() {
    let mut g = gate();
    g.group_rosters.insert(
        "solo".to_string(),
        [OWNER, OWNER2].iter().map(ToString::to_string).collect(),
    );
    g.group_rosters.insert(
        "shared".to_string(),
        [OWNER, STRANGER].iter().map(ToString::to_string).collect(),
    );
    g.group_rosters.insert("empty".to_string(), BTreeSet::new());

    assert!(g.admits(&ev(OWNER, 0, "x")));
    assert!(!g.admits(&ev(STRANGER, 0, "x")));
    let in_group = |group: &str| IdEvent {
        group: Some(group.to_string()),
        ..ev(OWNER, 0, "x")
    };
    assert!(g.admits(&in_group("solo")));
    assert!(!g.admits(&in_group("shared")));
    assert!(!g.admits(&in_group("empty")));
    assert!(!g.admits(&in_group("unknown")));
}

/// Oracle: a plan reads each chain to its head, stages admitted events,
/// counts the rest as skipped without a candidate, and moves every
/// cursor past what it read.
#[test]
fn plan_reads_to_head_and_skips_outside_gate() {
    let source = feed(
        vec![chain(STRANGER, 1), chain(OWNER, 2)],
        vec![
            ev(OWNER, 0, "one"),
            ev(OWNER, 1, "two"),
            ev(STRANGER, 0, "theirs"),
        ],
    );
    let plan = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    assert_eq!(plan.read, 3);
    assert_eq!(plan.skipped, 1);
    assert_eq!(refs(&plan), vec![event_ref(OWNER, 0), event_ref(OWNER, 1)]);
    assert_eq!(plan.next.cursors.get(OWNER), Some(&2));
    assert_eq!(plan.next.cursors.get(STRANGER), Some(&1));
    assert!(plan.new_gaps.is_empty());

    // From the advanced cursors nothing is new.
    let again = super::plan(&source, &gate(), &plan.next, "t1").expect("plan again");
    assert_eq!(again.read, 0);
    assert!(again.items.is_empty());
}

/// Oracle: a cursor behind a prune cut and a missing position inside
/// the range both record a gap; the cursor still reaches the head and
/// nothing is invented.
#[test]
fn plan_records_gaps_behind_cut_and_holes() {
    let source = feed(
        vec![IdChain {
            author: OWNER.to_string(),
            next_seq: 6,
            oldest_seq: 2,
        }],
        vec![ev(OWNER, 2, "a"), ev(OWNER, 4, "c"), ev(OWNER, 5, "d")],
    );
    let plan = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    let gaps: Vec<(u64, u64)> = plan
        .new_gaps
        .iter()
        .map(|gap| (gap.from_seq, gap.to_seq))
        .collect();
    assert_eq!(gaps, vec![(0, 2), (3, 4)]);
    assert_eq!(plan.read, 3);
    assert_eq!(plan.next.cursors.get(OWNER), Some(&6));
    assert_eq!(plan.next.gaps.len(), 2);

    // A trailing hole is a gap too.
    let tail = feed(vec![chain(OWNER, 3)], vec![ev(OWNER, 0, "a")]);
    let plan = super::plan(&tail, &gate(), &IdCursorState::default(), "t0").expect("plan");
    let gaps: Vec<(u64, u64)> = plan
        .new_gaps
        .iter()
        .map(|gap| (gap.from_seq, gap.to_seq))
        .collect();
    assert_eq!(gaps, vec![(1, 3)]);
}

/// Oracle: an event not yet applied is offered (and held by the §2
/// filter), kept on the re-offer list, and staged once it applies.
#[test]
fn unapplied_event_is_held_and_reoffered() {
    let pending = IdEvent {
        applied: false,
        ..ev(OWNER, 0, "waiting")
    };
    let source = feed(vec![chain(OWNER, 1)], vec![pending]);
    let first = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    assert_eq!(refs(&first), vec![event_ref(OWNER, 0)]);
    assert!(matches!(
        filter_candidate(ID_SOURCE_CLASS, &first.items[0].facts, &HashSet::new()),
        FilterOutcome::Hold(None)
    ));
    assert!(first.next.held.contains(&(OWNER.to_string(), 0)));
    assert_eq!(first.next.cursors.get(OWNER), Some(&1));

    let applied = feed(vec![chain(OWNER, 1)], vec![ev(OWNER, 0, "waiting")]);
    let second = plan(&applied, &gate(), &first.next, "t1").expect("plan");
    assert_eq!(refs(&second), vec![event_ref(OWNER, 0)]);
    assert_eq!(
        filter_candidate(ID_SOURCE_CLASS, &second.items[0].facts, &HashSet::new()),
        FilterOutcome::Accept
    );
    assert!(second.next.held.is_empty());
}

/// Oracle: a secret-tier event carries no text and no content address
/// and is held; its blobs are not staged.
#[test]
fn secret_event_is_held_without_text() {
    let secret = IdEvent {
        secret: true,
        blobs: vec![IdBlobRef {
            hash: "b1".to_string(),
            text: Some("blob text".to_string()),
        }],
        ..ev(OWNER, 0, "do not stage")
    };
    let source = feed(vec![chain(OWNER, 1)], vec![secret]);
    let plan = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    assert_eq!(plan.items.len(), 1);
    let item = &plan.items[0];
    assert!(item.text.is_empty());
    assert_eq!(item.facts.content_address, None);
    assert_eq!(item.sensitivity, Tier::Secret);
    assert_eq!(
        filter_candidate(ID_SOURCE_CLASS, &item.facts, &HashSet::new()),
        FilterOutcome::Hold(Some(ReasonCode::SecretTierHeld))
    );
    assert!(plan.next.held.contains(&(OWNER.to_string(), 0)));
}

/// Oracle: a blob is staged once, only through a staged event, and only
/// when it has text.
#[test]
fn blobs_follow_staged_events_only() {
    let text_blob = IdBlobRef {
        hash: "b-text".to_string(),
        text: Some("attachment".to_string()),
    };
    let binary_blob = IdBlobRef {
        hash: "b-bin".to_string(),
        text: None,
    };
    let first = IdEvent {
        blobs: vec![text_blob.clone(), binary_blob],
        ..ev(OWNER, 0, "with blobs")
    };
    let second = IdEvent {
        blobs: vec![text_blob.clone()],
        ..ev(OWNER, 1, "same blob")
    };
    let held = IdEvent {
        applied: false,
        blobs: vec![IdBlobRef {
            hash: "b-held".to_string(),
            text: Some("held attachment".to_string()),
        }],
        ..ev(OWNER, 2, "held")
    };
    let empty = IdEvent {
        text: None,
        blobs: Vec::new(),
        ..ev(OWNER, 3, "")
    };
    let source = feed(vec![chain(OWNER, 4)], vec![first, second, held, empty]);
    let plan = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    assert_eq!(
        refs(&plan),
        vec![
            event_ref(OWNER, 0),
            blob_ref("b-text"),
            event_ref(OWNER, 1),
            event_ref(OWNER, 2),
            event_ref(OWNER, 3),
        ]
    );
    let empty_item = plan.items.last().expect("empty event");
    assert_eq!(
        filter_candidate(ID_SOURCE_CLASS, &empty_item.facts, &HashSet::new()),
        FilterOutcome::Reject(ReasonCode::NoQuestion)
    );
}

/// Oracle: the dry run reports the plan and writes nothing.
#[test]
fn dry_run_changes_nothing() {
    let dir = temp_dir("dry");
    let source = feed(
        vec![chain(OWNER, 1), chain(STRANGER, 1)],
        vec![ev(OWNER, 0, "one"), ev(STRANGER, 0, "theirs")],
    );
    let report = dry_run(&source, &gate(), &dir, "host-a", "t0").expect("dry run");
    assert_eq!(report["read"], 2);
    assert_eq!(report["skipped_outside_gate"], 1);
    assert_eq!(report["candidates"].as_array().expect("array").len(), 1);
    assert_eq!(report["cursors_after_commit"][OWNER], 1);
    assert!(!dir.exists(), "the dry run creates no state");
    assert_eq!(
        load_cursor_state(&dir, "host-a").expect("load"),
        IdCursorState::default()
    );
}

/// Oracle: #6019 §6 — cursors advance only once the batch's manifest
/// records are in the sweep state; an empty plan commits directly.
#[test]
fn commit_refuses_without_durable_manifest() {
    let dir = temp_dir("commit");
    let source = feed(vec![chain(OWNER, 1)], vec![ev(OWNER, 0, "one")]);
    let plan = plan(&source, &gate(), &IdCursorState::default(), "t0").expect("plan");
    let err = commit_plan(&dir, "host-a", "batch-1", &plan).expect_err("no manifest yet");
    assert!(err.to_string().contains("cursors not advanced"), "{err}");
    assert_eq!(
        load_cursor_state(&dir, "host-a").expect("load"),
        IdCursorState::default()
    );

    let empty = feed(vec![chain(STRANGER, 1)], vec![ev(STRANGER, 0, "theirs")]);
    let plan = super::plan(&empty, &gate(), &IdCursorState::default(), "t0").expect("plan");
    assert!(plan.items.is_empty());
    commit_plan(&dir, "host-a", "batch-1", &plan).expect("empty plan commits");
    assert_eq!(
        load_cursor_state(&dir, "host-a")
            .expect("load")
            .cursors
            .get(STRANGER),
        Some(&1)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Oracle: the built request is one `atlas-sweep run-once` accepts; the
/// first run stages the event and its blob and stores the cursors; a
/// second run reads nothing; a replay from a lost cursor stages nothing
/// new (duplicate content).
#[test]
fn run_and_stage_lands_once_and_replays_as_duplicates() {
    let root = temp_dir("e2e");
    let state_dir = root.join("state");
    let db = root.join("staging.db");
    std::fs::create_dir_all(&root).expect("fixture dir");
    provision_staging_db(&db).expect("provision staging DB");
    let conn = Connection::open(&db).expect("open staging DB");
    let source = feed(
        vec![chain(OWNER, 2), chain(STRANGER, 1)],
        vec![
            IdEvent {
                blobs: vec![IdBlobRef {
                    hash: "b-text".to_string(),
                    text: Some("attachment".to_string()),
                }],
                ..ev(OWNER, 0, "first note")
            },
            IdEvent {
                applied: false,
                ..ev(OWNER, 1, "pending note")
            },
            ev(STRANGER, 0, "theirs"),
        ],
    );
    let run = |run_id: &str, batch_id: &str, at: &str| {
        run_and_stage(
            &source,
            &gate(),
            &state_dir,
            &conn,
            "unit-id-leg",
            run_id,
            batch_id,
            "host-a",
            at,
            1,
            measurements(),
            Vec::new(),
        )
        .expect("run")
    };

    let first = run("run-1", "batch-1", "2026-12-03T00:00:00Z");
    assert_eq!(first.status, RunStatus::Completed);
    let report = first.report.as_ref().expect("report");
    assert_eq!(report.items_accepted, 2, "event and blob");
    assert_eq!(report.items_held, 1, "pending event");
    assert!(
        first
            .records
            .iter()
            .all(|record| !record.source_ref.contains(STRANGER)),
        "outside the gate is absent, not rejected"
    );
    let cursors = load_cursor_state(&state_dir, "host-a").expect("cursors");
    assert_eq!(cursors.cursors.get(OWNER), Some(&2));
    assert!(cursors.held.contains(&(OWNER.to_string(), 1)));

    // Only the held event is re-offered; nothing new is staged.
    let second = run("run-2", "batch-2", "2026-12-03T01:00:00Z");
    assert_eq!(second.status, RunStatus::Completed);
    assert_eq!(second.records.len(), 1);
    assert_eq!(second.records[0].outcome, "held");

    // A lost cursor replays the range: everything is a duplicate.
    std::fs::remove_file(cursor_path(&state_dir, "host-a")).expect("drop cursors");
    let replay = run("run-3", "batch-3", "2026-12-03T02:00:00Z");
    assert_eq!(replay.status, RunStatus::Completed);
    let report = replay.report.as_ref().expect("report");
    assert_eq!(report.items_accepted, 0);
    assert!(replay.records.iter().any(|record| {
        record.reason_code.as_deref() == Some(ReasonCode::DuplicateContent.name())
    }));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn id_leg_refuses_a_different_chain_or_position_even_on_reoffer() {
    let alice = "a1".repeat(32);
    let bob = "b2".repeat(32);
    let gate = IdGate {
        owners: [alice.clone(), bob.clone()].into(),
        ..IdGate::default()
    };
    for event in [ev(&bob, 0, "wrong author"), ev(&alice, 1, "wrong position")] {
        let mut source = feed(vec![chain(&alice, 1)], vec![]);
        source.events.insert((alice.clone(), 0), event);
        let mut state = IdCursorState::default();
        assert!(plan(&source, &gate, &state, "t0").is_err());
        state.cursors.insert(alice.clone(), 1);
        state.held.insert((alice.clone(), 0));
        assert!(plan(&source, &gate, &state, "t1").is_err());
    }
}

#[test]
fn id_leg_stamps_only_the_admitted_author_and_resolves_the_published_session() {
    use crate::filters::Sensitivity;
    use crate::launchpad::{LaunchpadScope, OWNER_DIMENSION, owner_dimension};
    use crate::manifest::{Manifest, builtin_manifest, publish_manifest_local};
    use crate::search::run_get_chunk_scoped;
    use crate::{LocalBackend, SearchBackend};

    let root = temp_dir("owner");
    std::fs::create_dir_all(&root).expect("fixture dir");
    let db = root.join("stage.db");
    provision_staging_db(&db).expect("stage");
    let stage = Connection::open(db).expect("stage");
    let alice = "a1".repeat(32);
    let bob = "b2".repeat(32);
    let upper = alice.to_uppercase();
    let gate = IdGate {
        owners: [alice.clone(), bob.clone(), upper.clone()].into(),
        ..IdGate::default()
    };
    let unit = "id-fixture";
    let run = |source: &IdFeed| {
        run_and_stage(
            source,
            &gate,
            &root.join("state"),
            &stage,
            unit,
            "run-1",
            "batch-1",
            "host-a",
            "2026-12-03T00:00:00Z",
            1,
            measurements(),
            Vec::new(),
        )
    };
    let duplicate = feed(
        vec![chain(&alice, 1), chain(&alice, 1)],
        vec![ev(&alice, 0, "duplicate")],
    );
    assert!(run(&duplicate).is_err());
    let count: i64 = stage
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .expect("count");
    assert_eq!(count, 0);
    let source = feed(
        vec![chain(&alice, 2), chain(&bob, 1), chain(&upper, 1)],
        vec![
            IdEvent {
                blobs: vec![IdBlobRef {
                    hash: "shared".into(),
                    text: Some(bob.clone()),
                }],
                ..ev(&alice, 0, &bob)
            },
            IdEvent {
                secret: true,
                ..ev(&alice, 1, "held")
            },
            ev(&bob, 0, &alice),
            ev(&upper, 0, "noncanonical"),
        ],
    );
    let outcome = run(&source).expect("staged");
    assert_eq!(outcome.status, RunStatus::Completed);
    assert_eq!(outcome.report.expect("report").items_held, 1);
    let a = event_ref(&alice, 0);
    let b = event_ref(&bob, 0);
    let legacy = event_ref(&alice, 2);
    crate::stage::stage_sweep_item(
        &stage,
        unit,
        ID_SOURCE_CLASS.name(),
        &legacy,
        "ordinary-sweep",
        &alice,
        Tier::Internal,
        "t1",
    )
    .expect("ordinary sweep cannot claim an owner by copying a source ref");
    let labels = |key: &str| {
        stage
            .query_row(
                "SELECT json_extract(meta, '$.extras.generic_labels.owner') FROM items
                 WHERE source = ?1 AND sensitivity = 'internal'",
                [key],
                |row| row.get::<_, Option<String>>(0),
            )
            .expect("unchanged tier")
    };
    assert_eq!(labels(&a), Some(serde_json::json!([alice]).to_string()));
    assert_eq!(labels(&b), Some(serde_json::json!([bob]).to_string()));
    assert_eq!(labels(&blob_ref("shared")), None);
    assert_eq!(labels(&event_ref(&upper, 0)), None);
    assert_eq!(labels(&legacy), None);

    // ID is the message key. Session keys come from the target store.
    // Use a stricter published tier to isolate the own-data predicate.
    let path = root.join("publish.db");
    let mut corpus = Connection::open(&path).expect("publish");
    let tx = corpus.transaction().expect("transaction");
    tx.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, client TEXT, title TEXT, created_at TEXT);
         CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT, role TEXT, text TEXT);
         CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT, chunk_idx INTEGER,
                              text TEXT, sensitivity TEXT);
         INSERT INTO sessions(id, client) VALUES ('sa','id'), ('sb','id'), ('sc','id'), ('sd','id');
         INSERT INTO messages VALUES ('side', 'sb', 'user', 'other');",
    )
    .expect("publish schema");
    for (i, key, session) in [
        (1, a.clone(), "sa"),
        (2, b, "sb"),
        (3, legacy, "sc"),
        (4, blob_ref("shared"), "sd"),
    ] {
        let text: String = stage
            .query_row("SELECT text FROM items WHERE source = ?1", [&key], |row| {
                row.get(0)
            })
            .expect("staged content");
        tx.execute(
            "INSERT INTO messages VALUES (?1, ?2, 'user', ?3)",
            [key.as_str(), session, text.as_str()],
        )
        .expect("message");
        tx.execute(
            "INSERT INTO chunks VALUES (?1, ?2, 0, ?3, 'local-only')",
            rusqlite::params![i, key, text],
        )
        .expect("chunk");
    }
    let stamps = staged_owner_labels(&stage, unit, &tx).expect("resolve");
    assert_eq!(stamps.len(), 1, "no mixed, legacy or blob sessions");
    assert_eq!(stamps[0].session_id, "sa");
    assert_eq!(stamps[0].dimension, OWNER_DIMENSION);
    assert_eq!(stamps[0].values, [alice.clone()]);
    // A stale or partially rebuilt content store must not transfer an
    // old event's owner to another message, session or chunk.
    for edit in [
        "UPDATE sessions SET client = 'other' WHERE id = 'sa'",
        "UPDATE messages SET session_id = 'sb' WHERE session_id = 'sa'",
        "UPDATE messages SET session_id = 'missing' WHERE session_id = 'sa'",
        "UPDATE messages SET text = 'another event' WHERE session_id = 'sa'",
        "UPDATE chunks SET text = 'stale' WHERE id = 1",
        "UPDATE chunks SET chunk_idx = 1 WHERE id = 1",
        "DELETE FROM chunks WHERE id = 1",
        "INSERT INTO messages VALUES (NULL, 'sa', 'user', 'other')",
    ] {
        tx.execute_batch("SAVEPOINT edit").expect("save");
        tx.execute(edit, []).expect("change mapping");
        let refused = staged_owner_labels(&stage, unit, &tx).expect("project edit");
        assert!(refused.is_empty(), "{edit}");
        tx.execute_batch("ROLLBACK TO edit; RELEASE edit")
            .expect("restore");
    }

    // Embed-time splits may change the number of chunks, preserving
    // their exact sequence and contents.
    tx.execute_batch(
        "INSERT INTO chunks SELECT 5, message_id, 1, substr(text, 5), sensitivity
             FROM chunks WHERE id = 1;
         UPDATE chunks SET text = substr(text, 1, 4) WHERE id = 1;",
    )
    .expect("split event");
    let split = staged_owner_labels(&stage, unit, &tx).expect("project split");
    assert_eq!(split, stamps);
    let mut dims = builtin_manifest().dimensions;
    dims.push(owner_dimension());
    publish_manifest_local(&tx, &Manifest::sealed(1, dims), &split).expect("publish");
    tx.commit().expect("commit");

    let backend =
        LocalBackend::open_publish_file(path.to_str().expect("path"), "vec").expect("open");
    let owners = backend.chunk_owners(&[1, 2, 3, 4, 5]).expect("owner read");
    assert_eq!(owners.len(), 2);
    assert_eq!(owners[&1], [alice.clone()]);
    assert_eq!(owners[&5], owners[&1]);
    let read = |id, actor: &str| {
        let scope = LaunchpadScope::new(actor).expect("scope");
        run_get_chunk_scoped(&backend, id, &scope, Sensitivity::Private)
    };
    assert_eq!(read(1, &alice).expect("own")["session_id"], "sa");
    assert_eq!(read(5, &alice).expect("own split")["session_id"], "sa");
    assert!(read(1, &bob).is_err());
    assert!(read(5, &bob).is_err());
    for id in [2, 3, 4] {
        assert!(read(id, &alice).is_err());
        assert!(read(id, &bob).is_err());
    }
    drop(backend);
    let tx = corpus.transaction().expect("second transaction");
    for field in [
        "$.extras.generic_labels.owner[0]",
        "$.fields.identity",
        "$.fields.content_hash",
    ] {
        stage.execute_batch("SAVEPOINT edit").expect("save stage");
        let replacement = if field.starts_with("$.fields.") {
            format!("sha256:{bob}")
        } else {
            bob.clone()
        };
        stage
            .execute(
                "UPDATE items SET meta = json_set(meta, ?1, ?2) WHERE source = ?3",
                [field, replacement.as_str(), a.as_str()],
            )
            .expect("mismatched metadata");
        let mismatch = staged_owner_labels(&stage, unit, &tx).expect("mismatch");
        assert!(mismatch.is_empty(), "{field}");
        stage
            .execute_batch("ROLLBACK TO edit; RELEASE edit")
            .expect("restore stage");
    }
    assert_eq!(
        staged_owner_labels(&stage, unit, &tx).expect("restored"),
        stamps
    );
    // A different producer can use the same source key under another
    // content address. Promotion maps both sources to one message ID.
    crate::stage::stage_sweep_item(
        &stage,
        unit,
        SourceClass::CodeRepo.name(),
        &a,
        "another-address",
        "different content",
        Tier::Internal,
        "t2",
    )
    .expect("colliding source");
    let ambiguous = staged_owner_labels(&stage, unit, &tx).expect("ambiguous");
    assert!(ambiguous.is_empty());
    tx.rollback().expect("rollback");
    drop(corpus);
    drop(stage);
    let _ = std::fs::remove_dir_all(&root);
}
