//! Cross-language fixtures for the hosted signed-object bridge
//! (#3818): the native side of the contract the TypeScript bridge in
//! pkgs/id/hosted-worker implements.
//!
//! - BLAKE3 of the official test-vector inputs (byte i = i mod 251)
//!   equals the values in the shared G1 fixture — the operation ID
//!   hash agrees across the languages.
//! - Events signed by the hosted-worker's TypeScript signer decode
//!   and ingest natively, under the IDs the TypeScript side computed
//!   — the wire format and the signature agree.
//! - Events signed here match the shared G1 fixture, which the
//!   TypeScript suite also decodes and verifies byte for byte.
//!
//! Oracle: p2panda-core's Hash (BLAKE3) and chain::decode /
//! EventStore::ingest_batch — the native implementation itself.
//!
//! ABI.md drift audit (Run 84): pure Rust cross-language fixture suite for the
//! hosted signed-object bridge; exposes no FFI/ABI symbols or Roc host shims
//! and introduces no drift against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, or `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::ingest::MemStorage;
use id::chain::{ChainExt, sign};
use id::event_store::{EventStore, Ingest};
use id::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use id::waiting::WaitingLimits;
use p2panda_core::{Hash, SigningKey};

const NOW_MS: u64 = 0;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex fixture"))
        .collect()
}

fn shared_vectors() -> serde_json::Value {
    serde_json::from_str(include_str!("fixtures/hosted-second-version-g1.json"))
        .expect("shared G1 fixture is valid JSON")
}

/// Shared BLAKE3 outputs for official test-vector inputs. If these
/// diverge, the two sides compute different operation IDs for the
/// same event bytes.
#[test]
fn blake3_vectors_agree_with_the_hosted_bridge() {
    let vectors = shared_vectors();
    let cases = vectors["blake3"].as_array().expect("shared BLAKE3 vectors");
    assert_eq!(
        cases.len(),
        11,
        "shared BLAKE3 fixture retains every vector"
    );
    for case in cases {
        let len = case["input_len"].as_u64().expect("fixture input length") as usize;
        let expected = case["digest_hex"].as_str().expect("fixture digest");
        let input: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        assert_eq!(
            hex(Hash::digest(&input).as_bytes()),
            expected,
            "length {len}"
        );
    }
}

#[test]
fn ts_signed_events_decode_and_ingest_natively() {
    let fixture = shared_vectors();
    let events = fixture["bridge_events"]["typescript_signed"]
        .as_array()
        .expect("shared TypeScript-signed event vectors");
    assert_eq!(
        events.len(),
        2,
        "shared bridge fixture retains both TypeScript-signed events"
    );
    let a_id = events[0]["id_hex"].as_str().expect("event A id");
    let b_id = events[1]["id_hex"].as_str().expect("event B id");
    let a = unhex(events[0]["bytes_hex"].as_str().expect("event A bytes"));
    let b = unhex(events[1]["bytes_hex"].as_str().expect("event B bytes"));
    let decoded_a = id::chain::decode(&a).expect("TS event A decodes natively");
    assert_eq!(hex(decoded_a.id.as_bytes()), a_id);
    let decoded_b = id::chain::decode(&b).expect("TS event B decodes natively");
    assert_eq!(hex(decoded_b.id.as_bytes()), b_id);

    let mut store = EventStore::open_with(&MemStorage::default(), WaitingLimits::default(), NOW_MS)
        .expect("open store");
    let outcomes = store.ingest_batch(&[a, b], NOW_MS).expect("ingest");
    assert_eq!(outcomes.len(), 2);
    assert!(
        matches!(&outcomes[0], Ingest::Accepted { id, .. } if hex(id.as_bytes()) == a_id),
        "A accepted: {:?}",
        outcomes[0]
    );
    assert!(
        matches!(&outcomes[1], Ingest::Accepted { id, .. } if hex(id.as_bytes()) == b_id),
        "B accepted: {:?}",
        outcomes[1]
    );
}

#[test]
fn shared_bridge_ingest_cut_matches_native_decisions_and_projection() {
    // Oracle: the shared equivalence fixture pins the outcomes and canonical
    // prefix for the same verified byte-exact inputs used by BridgeStore.
    let fixture = shared_vectors();
    let cut = &fixture["bridge_equivalence"];
    let events = fixture["bridge_events"]["typescript_signed"]
        .as_array()
        .expect("shared signed events");
    let a = unhex(events[0]["bytes_hex"].as_str().expect("event A bytes"));
    let b = unhex(events[1]["bytes_hex"].as_str().expect("event B bytes"));
    let invalid = unhex(
        cut["invalid_signature_A_hex"]
            .as_str()
            .expect("invalid signed bytes"),
    );
    let mut expected_invalid = a.clone();
    expected_invalid[40] ^= 0xff;
    assert_eq!(
        invalid, expected_invalid,
        "fixture changes only a signature byte"
    );
    assert!(
        id::chain::decode(&invalid).is_err(),
        "bad signature is not a verified event"
    );

    let limits = &cut["waiting_limits"];
    let per_author = limits["per_author"].as_u64().expect("per-author cap") as usize;
    let total = limits["total"].as_u64().expect("total cap") as usize;
    let max_age = limits["max_age_ms"].as_u64().expect("waiting age cap");
    let now = cut["now_ms"].as_u64().expect("fixed clock");
    let limits = WaitingLimits::new(per_author, max_age).with_total(total);
    assert_eq!(
        serde_json::json!({
            "waiting_limits": {
                "per_author": per_author,
                "total": total,
                "max_age_ms": max_age,
            },
            "now_ms": now,
        }),
        cut["policy_snapshot"],
        "the policy snapshot pins the waiting policy and fixed clock both stores are built from"
    );
    let storage = MemStorage::default();
    let mut store = EventStore::open_with(&storage, limits, now).expect("open store");
    let outcomes = store
        .ingest_batch(&[b.clone(), a.clone(), b.clone(), invalid], now)
        .expect("native ingest batch");
    assert_eq!(outcomes.len(), 4);
    let labels: Vec<String> = outcomes
        .iter()
        .map(|outcome| match outcome {
            Ingest::Waiting { .. } => "waiting".to_owned(),
            Ingest::Accepted { released, .. } => format!(
                "accepted+released:{}",
                released
                    .iter()
                    .map(|id| hex(id.as_bytes()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            Ingest::Duplicate { .. } => "duplicate".to_owned(),
            Ingest::Refused(id::event_store::Refusal::Malformed(_)) => {
                "refused:malformed".to_owned()
            }
            other => format!("unexpected:{other:?}"),
        })
        .collect();
    let expected_outcomes: Vec<&str> = cut["expected_outcomes"]
        .as_array()
        .expect("pinned outcomes")
        .iter()
        .map(|outcome| outcome.as_str().expect("outcome label"))
        .collect();
    assert_eq!(labels, expected_outcomes);
    assert_eq!(
        store.waiting_ids().expect("read waiting IDs"),
        [] as [Hash; 0]
    );

    let authors = common::ingest::authors_of(&[a.clone(), b.clone()]);
    let canonical =
        common::ingest::canonical(&store, &authors).expect("native canonical projection");
    let expected: Vec<&str> = cut["expected_applied"]
        .as_array()
        .expect("pinned applied IDs")
        .iter()
        .map(|id| id.as_str().expect("hex ID"))
        .collect();
    let actual: std::collections::BTreeSet<String> = canonical
        .applied
        .iter()
        .map(|id| hex(id.as_bytes()))
        .collect();
    assert_eq!(actual, expected.iter().map(|id| (*id).to_owned()).collect());
    assert_eq!(canonical.chains.len(), 1);
    let chain = canonical.chains.get(&authors[0]).expect("author chain");
    assert_eq!(chain.next_seq, 2);
    assert_eq!(
        chain.head.map(|id| hex(id.as_bytes())),
        expected.last().map(|id| (*id).to_owned())
    );
    assert!(!chain.frozen);
    assert!(canonical.proofs.is_empty());

    // The visible projection: the canonical record in author-neutral list
    // form — the same record the hosted suite builds from
    // BridgeStore::canonical and compares against this fixture.
    let mut projection_chains = Vec::new();
    let mut projection_applied = Vec::new();
    for (author, chain) in &canonical.chains {
        let mut ids = Vec::new();
        for seq in 0..chain.next_seq {
            let event = store
                .event(author, seq)
                .expect("read applied event")
                .expect("applied event is stored");
            ids.push(hex(event.id.as_bytes()));
        }
        projection_chains.push(serde_json::json!({
            "author": hex(author),
            "next_seq": chain.next_seq,
            "head": chain.head.map(|id| hex(id.as_bytes())),
            "frozen": chain.frozen,
        }));
        projection_applied.push(serde_json::json!({
            "author": hex(author),
            "ids": ids,
        }));
    }
    let projection_proofs: Vec<String> = canonical
        .proofs
        .iter()
        .map(|(author, (seq, first, second))| {
            format!(
                "{}:{}:{}:{}",
                hex(author),
                seq,
                hex(first.as_bytes()),
                hex(second.as_bytes())
            )
        })
        .collect();
    let projection_waiting: Vec<String> = store
        .waiting_ids()
        .expect("read waiting IDs")
        .iter()
        .map(|id| hex(id.as_bytes()))
        .collect();
    assert_eq!(
        serde_json::json!({
            "chains": projection_chains,
            "applied": projection_applied,
            "waiting": projection_waiting,
            "proofs": projection_proofs,
        }),
        cut["visible_projection"],
        "the visible projection pins the canonical record in author-neutral list form"
    );
}

fn ext(kind: &str) -> ChainExt {
    ChainExt {
        kind: kind.to_owned(),
        group: None,
        after: vec![],
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

/// Rust-signed events for the TypeScript suite to pin: a plain
/// chain (R1, R2 with a body and an `after`) and a session
/// checkpoint (R3). Printed for pinning; the assertions here hold
/// the native side self-consistent.
#[test]
fn rust_signed_events_for_the_hosted_bridge() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let r1 = sign(&key, 0, None, None, ext("message")).expect("sign R1");
    let mut ext2 = ext("message");
    ext2.after = vec![r1.id];
    let r2 = sign(&key, 1, Some(r1.id), Some(b"rust body"), ext2).expect("sign R2");
    let checkpoint = SessionCheckpoint {
        header: SessionHeader {
            session_id: Hash::digest(b"session"),
            purpose: "collab editing".to_owned(),
            participants: vec![key.verifying_key()],
            started_ms: 1_000,
            nonce: Hash::digest(b"nonce"),
            mac_key_commitment: Hash::digest(b"mac key"),
            mac_scope: MacScope::PerParticipant,
        },
        segment: SegmentCheckpoint {
            segment_seq: 0,
            prev_checkpoint: None,
            root: Hash::digest(b"root"),
            event_count: 256,
            start_ms: 1_000,
            end_ms: 2_800,
            audit_blob: None,
        },
    };
    let mut ext3 = ext(id::session_checkpoint::CHECKPOINT_KIND);
    ext3.checkpoint = Some(checkpoint);
    let r3 = sign(&key, 2, Some(r2.id), None, ext3).expect("sign R3");
    let fixture = shared_vectors();
    let expected = fixture["bridge_events"]["rust_signed"]
        .as_array()
        .expect("shared Rust-signed event vectors");
    assert_eq!(
        expected.len(),
        3,
        "shared bridge fixture retains all Rust-signed events"
    );
    for (event, vector) in [&r1, &r2, &r3].into_iter().zip(expected) {
        assert_eq!(
            hex(&event.bytes),
            vector["bytes_hex"].as_str().expect("fixture event bytes")
        );
        assert_eq!(
            hex(event.id.as_bytes()),
            vector["id_hex"].as_str().expect("fixture event id")
        );
    }

    let mut store = EventStore::open_with(&MemStorage::default(), WaitingLimits::default(), NOW_MS)
        .expect("open store");
    let outcomes = store
        .ingest_batch(
            &[r1.bytes.clone(), r2.bytes.clone(), r3.bytes.clone()],
            NOW_MS,
        )
        .expect("ingest");
    assert!(
        outcomes
            .iter()
            .all(|o| matches!(o, Ingest::Accepted { .. })),
        "all three accepted: {outcomes:?}"
    );
}

/// The native fixture pin for the fork/frozen limb (#22076): the
/// shared fixture carries the same TypeScript-signed fork bytes the
/// hosted fork/frozen suite signs at runtime, and the native store
/// must decide them the way the hosted stores decide their runtime
/// pair — first header accepted, second forms the fork, the proof
/// keeps the two lowest ids, the chain freezes at seq 0 with nothing
/// applied, proof-header re-deliveries are duplicates, and a third
/// rival that displaces neither proof header is refused frozen.
///
/// Oracle: the native decision procedure itself (`EventStore`), held
/// to the outcomes the shared fixture pins; the hosted half is
/// `hosted-worker/test/fork-frozen-equivalence.test.ts`.
#[test]
fn shared_fork_bytes_freeze_the_native_chain() {
    let fixture = shared_vectors();
    let fork = &fixture["bridge_fork"];
    let events = fork["events"].as_array().expect("shared fork events");
    assert_eq!(events.len(), 4, "shared fork fixture retains every event");
    let bytes: Vec<Vec<u8>> = events
        .iter()
        .map(|event| unhex(event["bytes_hex"].as_str().expect("fork event bytes")))
        .collect();
    let ids: Vec<String> = events
        .iter()
        .map(|event| event["id_hex"].as_str().expect("fork event id").to_owned())
        .collect();
    for (raw, id) in bytes.iter().zip(&ids) {
        let decoded = id::chain::decode(raw).expect("fork event decodes natively");
        assert_eq!(hex(decoded.id.as_bytes()), *id);
    }
    let author_hex = fork["author_hex"].as_str().expect("fork author");
    let first_hex = fork["proof_first_hex"]
        .as_str()
        .expect("proof first id")
        .to_owned();
    let second_hex = fork["proof_second_hex"]
        .as_str()
        .expect("proof second id")
        .to_owned();
    // The fixture pins the proof pair as the two lowest of the three
    // seq-0 ids, in order — the third rival displaces neither header.
    let mut seq0: Vec<&String> = ids[..3].iter().collect();
    seq0.sort();
    assert_eq!(*seq0[0], first_hex);
    assert_eq!(*seq0[1], second_hex);
    assert_ne!(*seq0[2], first_hex);
    assert_ne!(*seq0[2], second_hex);

    let storage = MemStorage::default();
    let mut store =
        EventStore::open_with(&storage, WaitingLimits::default(), NOW_MS).expect("open store");
    let outcomes = store
        .ingest_batch(&[bytes[0].clone(), bytes[1].clone()], NOW_MS)
        .expect("ingest the fork pair");
    assert!(
        matches!(&outcomes[0], Ingest::Accepted { id, .. } if hex(id.as_bytes()) == ids[0]),
        "first header accepted: {:?}",
        outcomes[0]
    );
    assert!(
        matches!(&outcomes[1], Ingest::Fork { seq, .. } if *seq == 0),
        "second header forms the fork at seq 0: {:?}",
        outcomes[1]
    );

    let authors = common::ingest::authors_of(&bytes[..2]);
    assert_eq!(authors.len(), 1);
    assert_eq!(hex(&authors[0]), author_hex);
    let canonical =
        common::ingest::canonical(&store, &authors).expect("native canonical projection");
    assert!(canonical.applied.is_empty(), "nothing at seq 0 is applied");
    assert_eq!(canonical.chains.len(), 1);
    let chain = canonical.chains.get(&authors[0]).expect("author chain");
    assert_eq!(chain.next_seq, 0);
    assert_eq!(chain.head, None);
    assert!(chain.frozen, "the chain freezes at the fork point");
    let (proof_seq, proof_first, proof_second) = canonical
        .proofs
        .get(&authors[0])
        .expect("a fork proof is stored");
    assert_eq!(*proof_seq, 0);
    assert_eq!(hex(proof_first.as_bytes()), first_hex);
    assert_eq!(hex(proof_second.as_bytes()), second_hex);

    // The visible projection pins the same canonical record in
    // author-neutral list form, as in the bounded ingest cut.
    let mut projection_chains = Vec::new();
    let mut projection_applied = Vec::new();
    for (author, chain) in &canonical.chains {
        let mut applied_ids = Vec::new();
        for seq in 0..chain.next_seq {
            let event = store
                .event(author, seq)
                .expect("read applied event")
                .expect("applied event is stored");
            applied_ids.push(hex(event.id.as_bytes()));
        }
        projection_chains.push(serde_json::json!({
            "author": hex(author),
            "next_seq": chain.next_seq,
            "head": chain.head.map(|id| hex(id.as_bytes())),
            "frozen": chain.frozen,
        }));
        projection_applied.push(serde_json::json!({
            "author": hex(author),
            "ids": applied_ids,
        }));
    }
    let projection_proofs: Vec<String> = canonical
        .proofs
        .iter()
        .map(|(author, (seq, first, second))| {
            format!(
                "{}:{}:{}:{}",
                hex(author),
                seq,
                hex(first.as_bytes()),
                hex(second.as_bytes())
            )
        })
        .collect();
    let projection_waiting: Vec<String> = store
        .waiting_ids()
        .expect("read waiting IDs")
        .iter()
        .map(|id| hex(id.as_bytes()))
        .collect();
    assert_eq!(
        serde_json::json!({
            "chains": projection_chains,
            "applied": projection_applied,
            "waiting": projection_waiting,
            "proofs": projection_proofs,
        }),
        fork["visible_projection"],
        "the visible projection pins the frozen canonical record in list form"
    );

    // Re-delivery of either proof header is a duplicate, never a
    // second decision, and the canonical state does not move.
    let before = common::ingest::canonical(&store, &authors).expect("canonical before");
    for raw in &bytes[..2] {
        let outcome = store
            .ingest_batch(std::slice::from_ref(raw), NOW_MS)
            .expect("re-deliver a proof header");
        assert!(
            matches!(&outcome[0], Ingest::Duplicate { .. }),
            "proof header re-delivery is a duplicate: {:?}",
            outcome[0]
        );
    }
    // The third rival displaces neither proof header: refused frozen,
    // and the recorded proof stands.
    let third = store
        .ingest_batch(&[bytes[2].clone()], NOW_MS)
        .expect("ingest the third rival");
    assert!(
        matches!(&third[0], Ingest::Refused(id::event_store::Refusal::Frozen)),
        "third rival is refused as frozen: {:?}",
        third[0]
    );
    assert_eq!(
        common::ingest::canonical(&store, &authors).expect("canonical after"),
        before,
        "duplicates and the frozen refusal move nothing"
    );

    // The seq-1 successor builds on a proof header: whatever label it
    // receives, it is never applied — the frozen canonical record is
    // unchanged after its delivery.
    let _ = store
        .ingest_batch(&[bytes[3].clone()], NOW_MS)
        .expect("ingest the successor");
    let after = common::ingest::canonical(&store, &authors).expect("canonical after successor");
    assert_eq!(after.chains, before.chains);
    assert_eq!(after.applied, before.applied);
    assert_eq!(after.proofs, before.proofs);
}

/// The native side of the policy-snapshot matrix (#22076, IDEA-0021):
/// the shared fixture now carries the same signed inputs and waiting
/// snapshots the hosted matrix suite
/// (`hosted-worker/test/policy-snapshot-matrix.test.ts`, PR #24178)
/// drives through the two hosted stores, and the native store must
/// decide every cell the same way — identical outcome labels per
/// delivery, an identical canonical record in author-neutral list
/// form (the visible projection), and an identical
/// application-visible projection: every applied event's author,
/// sequence, ID, kind and backlink, in (author, seq) order — the
/// graph an application reads, beyond the canonical record's IDs.
///
/// Oracle: the native decision procedure itself (`EventStore`), held
/// to the per-cell labels and projections the shared fixture pins,
/// which are the hosted stores' verified outcomes at the same cells.
#[test]
fn shared_policy_matrix_matches_native_decisions_and_projections() {
    let fixture = shared_vectors();
    let matrix = &fixture["bridge_policy_matrix"];
    let events = matrix["events"].as_array().expect("matrix events");
    assert_eq!(events.len(), 6, "matrix fixture retains every event");
    let mut bytes_by_name: std::collections::BTreeMap<String, Vec<u8>> =
        std::collections::BTreeMap::new();
    for event in events {
        let name = event["name"].as_str().expect("event name").to_owned();
        let raw = unhex(event["bytes_hex"].as_str().expect("event bytes"));
        let decoded = id::chain::decode(&raw).expect("matrix event decodes natively");
        assert_eq!(
            hex(decoded.id.as_bytes()),
            event["id_hex"].as_str().expect("event id"),
            "{name} id"
        );
        assert_eq!(
            u64::from(decoded.header.seq_num),
            event["seq"].as_u64().expect("event seq"),
            "{name} seq"
        );
        let authors = common::ingest::authors_of(std::slice::from_ref(&raw));
        assert_eq!(authors.len(), 1);
        assert_eq!(
            hex(&authors[0]),
            event["author_hex"].as_str().expect("event author"),
            "{name} author"
        );
        bytes_by_name.insert(name, raw);
    }

    let cells = matrix["cells"].as_array().expect("matrix cells");
    assert_eq!(cells.len(), 5, "matrix fixture retains every cell");
    for cell in cells {
        let cell_name = cell["name"].as_str().expect("cell name");
        let limits = &cell["waiting_limits"];
        let per_author = limits["per_author"].as_u64().expect("per-author cap") as usize;
        let total = limits["total"].as_u64().expect("total cap") as usize;
        let max_age = limits["max_age_ms"].as_u64().expect("waiting age cap");
        let limits = WaitingLimits::new(per_author, max_age).with_total(total);
        let steps = cell["steps"].as_array().expect("cell steps");
        let first_now = steps[0]["now_ms"].as_u64().expect("first step clock");
        let storage = MemStorage::default();
        let mut store = EventStore::open_with(&storage, limits, first_now).expect("open store");
        let mut delivered: Vec<Vec<u8>> = Vec::new();
        for step in steps {
            let now = step["now_ms"].as_u64().expect("step clock");
            let batch: Vec<Vec<u8>> = step["deliver"]
                .as_array()
                .expect("step deliveries")
                .iter()
                .map(|name| {
                    let raw = bytes_by_name
                        .get(name.as_str().expect("delivered event name"))
                        .expect("delivered event is in the fixture")
                        .clone();
                    delivered.push(raw.clone());
                    raw
                })
                .collect();
            let outcomes = store.ingest_batch(&batch, now).expect("native ingest step");
            let labels: Vec<String> = outcomes
                .iter()
                .map(|outcome| match outcome {
                    Ingest::Waiting { .. } => "waiting".to_owned(),
                    Ingest::Accepted { released, .. } => format!(
                        "accepted+released:{}",
                        released
                            .iter()
                            .map(|id| hex(id.as_bytes()))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                    Ingest::Duplicate { .. } => "duplicate".to_owned(),
                    Ingest::Refused(id::event_store::Refusal::WaitingFull) => {
                        "refused:waiting_full".to_owned()
                    }
                    Ingest::Refused(id::event_store::Refusal::Malformed(_)) => {
                        "refused:malformed".to_owned()
                    }
                    other => format!("unexpected:{other:?}"),
                })
                .collect();
            let expected: Vec<&str> = step["expected"]
                .as_array()
                .expect("pinned step outcomes")
                .iter()
                .map(|label| label.as_str().expect("outcome label"))
                .collect();
            assert_eq!(labels, expected, "cell {cell_name} step at {now}");
        }

        let authors = common::ingest::authors_of(&delivered);
        let canonical =
            common::ingest::canonical(&store, &authors).expect("native canonical projection");
        // The visible projection: the canonical record in
        // author-neutral list form, as in the bounded ingest cut.
        let mut projection_chains = Vec::new();
        let mut projection_applied = Vec::new();
        for (author, chain) in &canonical.chains {
            let mut ids = Vec::new();
            for seq in 0..chain.next_seq {
                let event = store
                    .event(author, seq)
                    .expect("read applied event")
                    .expect("applied event is stored");
                ids.push(hex(event.id.as_bytes()));
            }
            projection_chains.push(serde_json::json!({
                "author": hex(author),
                "next_seq": chain.next_seq,
                "head": chain.head.map(|id| hex(id.as_bytes())),
                "frozen": chain.frozen,
            }));
            projection_applied.push(serde_json::json!({
                "author": hex(author),
                "ids": ids,
            }));
        }
        let projection_proofs: Vec<String> = canonical
            .proofs
            .iter()
            .map(|(author, (seq, first, second))| {
                format!(
                    "{}:{}:{}:{}",
                    hex(author),
                    seq,
                    hex(first.as_bytes()),
                    hex(second.as_bytes())
                )
            })
            .collect();
        let projection_waiting: Vec<String> = store
            .waiting_ids()
            .expect("read waiting IDs")
            .iter()
            .map(|id| hex(id.as_bytes()))
            .collect();
        assert_eq!(
            serde_json::json!({
                "chains": projection_chains,
                "applied": projection_applied,
                "waiting": projection_waiting,
                "proofs": projection_proofs,
            }),
            cell["visible_projection"],
            "cell {cell_name} visible projection"
        );

        // The application-visible projection: the applied graph
        // itself — author, sequence, ID, kind and backlink of every
        // applied event, in (author, seq) order.
        let mut application_projection = Vec::new();
        for (author, chain) in &canonical.chains {
            for seq in 0..chain.next_seq {
                let event = store
                    .event(author, seq)
                    .expect("read applied event")
                    .expect("applied event is stored");
                application_projection.push(serde_json::json!({
                    "author": hex(author),
                    "seq": seq,
                    "id": hex(event.id.as_bytes()),
                    "kind": event.header.extensions.kind,
                    "backlink": event.header.backlink.map(|id| hex(id.as_bytes())),
                }));
            }
        }
        assert_eq!(
            serde_json::json!(application_projection),
            cell["application_projection"],
            "cell {cell_name} application-visible projection"
        );
    }
}
