//! Offline-replay verification and trust-projection integration tests for
//! [`id_store::replay_graph`] (Refs #4405, #28956).
//!
//! Covers expected-ID mismatch, payload/budget bounds, all 4 supported replay
//! kinds, multi-page lexicographic cursor pagination across `PAGE` boundaries,
//! predecessor chain persistence across cold reopen and pin rotation, and
//! pinning the `Trust::Invalid` quarantine-persistence and `contains()`
//! visibility/validation boundaries documented in `EXPOSITION.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use id_store::replay_graph::{MAX_BYTES, PAGE, ReplayGraph, Trust};
use serde::Serialize;
use tempfile::TempDir;

#[derive(Serialize)]
struct SignedBody<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: &'a Option<String>,
    issuer: &'a str,
    payload: &'a str,
}

#[derive(Serialize)]
struct RawEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn key_from_seed(seed: u8) -> (SigningKey, String) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let pub_hex = hex::encode(key.verifying_key().as_bytes());
    (key, pub_hex)
}

fn signed_envelope(
    key: &SigningKey,
    issuer_hex: &str,
    kind: &str,
    previous: Option<String>,
    raw_payload: &[u8],
) -> Vec<u8> {
    let payload = STANDARD.encode(raw_payload);
    let msg = SignedBody {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: issuer_hex,
        payload: &payload,
    };
    let sig = key.sign(&serde_json::to_vec(&msg).unwrap());
    let env = RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: Some(issuer_hex.to_owned()),
        payload,
        signature: Some(hex::encode(sig.to_bytes())),
    };
    serde_json::to_vec(&env).unwrap()
}

/// `put` must reject mismatched `expected` IDs, invalid Base64 payloads,
/// oversized envelopes (`> MAX_BYTES`), and issuer/signature fields exceeding
/// Launchpad UTF-16 budgets.
#[test]
fn put_rejects_mismatched_expected_id_and_oversized_or_bad_base64_payloads() {
    let dir = TempDir::new().unwrap();
    let (key, pub_hex) = key_from_seed(11);
    let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();

    let valid = signed_envelope(&key, &pub_hex, "run", None, b"hello");
    let wrong_id = "0".repeat(64);
    assert!(graph.put(&valid, Some(&wrong_id)).is_err());

    let bad_b64 = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "run",
        previous: None,
        issuer: None,
        payload: String::from("not-valid-base64!!!"),
        signature: None,
    })
    .unwrap();
    assert!(graph.put(&bad_b64, None).is_err());

    let huge = vec![b' '; MAX_BYTES + 1];
    assert!(graph.put(&huge, None).is_err());

    let overlong_issuer = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "run",
        previous: None,
        issuer: Some("a".repeat(257)),
        payload: STANDARD.encode(b"x"),
        signature: None,
    })
    .unwrap();
    assert!(graph.put(&overlong_issuer, None).is_err());
}

/// All 4 documented replay kinds (`run`, `receipt`, `artifact`, `encrypted`)
/// are admitted for a pinned issuer, while unknown kinds or wrong schema/
/// namespace values are refused.
#[test]
fn put_accepts_all_four_replay_kinds_and_rejects_unknown_kind_or_namespace() {
    let dir = TempDir::new().unwrap();
    let (key, pub_hex) = key_from_seed(12);
    let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();

    for kind in ["run", "receipt", "artifact", "encrypted"] {
        let env = signed_envelope(&key, &pub_hex, kind, None, kind.as_bytes());
        let ev = graph.put(&env, None).unwrap();
        assert_eq!(ev.trust, Trust::Pinned);
    }

    let bad_kind = signed_envelope(&key, &pub_hex, "score", None, b"nope");
    assert!(graph.put(&bad_kind, None).is_err());

    let bad_ns = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "private/replays",
        kind: "run",
        previous: None,
        issuer: None,
        payload: STANDARD.encode(b"x"),
        signature: None,
    })
    .unwrap();
    assert!(graph.put(&bad_ns, None).is_err());
}

/// Pins the current quarantine persistence behavior for `Trust::Invalid`:
/// half-signed (`issuer` without `signature`) and tampered-signature envelopes
/// classify as `Trust::Invalid`, stay hidden from default reads, yet are
/// persisted into redb and consume quarantine budget.
#[test]
fn half_signed_and_tampered_signature_classify_invalid_and_persist_in_quarantine_pinning_gap() {
    let dir = TempDir::new().unwrap();
    let (key, pub_hex) = key_from_seed(13);
    let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();

    let half_signed = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "receipt",
        previous: None,
        issuer: Some(pub_hex.clone()),
        payload: STANDARD.encode(b"half"),
        signature: None,
    })
    .unwrap();
    let ev_half = graph.put(&half_signed, None).unwrap();
    assert_eq!(ev_half.trust, Trust::Invalid);
    assert!(graph.get(&ev_half.id, false).is_err());
    assert!(graph.get(&ev_half.id, true).is_ok());

    let payload = STANDARD.encode(b"tampered");
    let bad_sig = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "receipt",
        previous: None,
        issuer: Some(pub_hex),
        payload,
        signature: Some("00".repeat(64)),
    })
    .unwrap();
    let ev_bad = graph.put(&bad_sig, None).unwrap();
    assert_eq!(ev_bad.trust, Trust::Invalid);
    assert!(graph.contains(&ev_bad.id).unwrap());
    assert!(graph.page(None, false).unwrap().is_empty());
    assert_eq!(graph.page(None, true).unwrap().len(), 2);
    drop(key);
}

/// Removing a key from `pins` on cold reopen downgrades its stored objects from
/// `Trust::Pinned` to `Trust::Unpinned`, hides them from default `get`/`page`,
/// and causes `predecessor()` to fail closed.
#[test]
fn unpinning_key_on_reopen_downgrades_pinned_to_unpinned_and_hides_predecessor() {
    let dir = TempDir::new().unwrap();
    let (key, pub_hex) = key_from_seed(14);

    let child_id = {
        let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();
        let root = signed_envelope(&key, &pub_hex, "run", None, b"root");
        let root_ev = graph.put(&root, None).unwrap();
        let child = signed_envelope(&key, &pub_hex, "run", Some(root_ev.id), b"child");
        let child_ev = graph.put(&child, None).unwrap();
        assert!(graph.predecessor(&child_ev.id).unwrap().is_some());
        child_ev.id
    };

    // Reopen with empty pin set: previously pinned objects downgrade to Unpinned.
    let reopened = ReplayGraph::open(dir.path(), &[]).unwrap();
    assert!(reopened.get(&child_id, false).is_err());
    assert!(reopened.predecessor(&child_id).is_err());
    let (ev, _) = reopened.get(&child_id, true).unwrap();
    assert_eq!(ev.trust, Trust::Unpinned);
}

/// Pins the current `contains()` contract: unlike `get()` and `page()`,
/// `contains()` does not reject non-canonical IDs via `check_id` and returns
/// `true` for quarantined `Trust::Invalid` entries.
#[test]
fn contains_accepts_non_canonical_id_and_exposes_quarantined_objects_pinning_gap() {
    let dir = TempDir::new().unwrap();
    let (_, pub_hex) = key_from_seed(15);
    let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();

    assert!(!graph.contains("not-a-valid-hex-id").unwrap());
    assert!(!graph.contains(&"A".repeat(64)).unwrap());

    let invalid = serde_json::to_vec(&RawEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind: "artifact",
        previous: None,
        issuer: Some(pub_hex),
        payload: STANDARD.encode(b"bad"),
        signature: Some("ff".repeat(64)),
    })
    .unwrap();
    let ev = graph.put(&invalid, None).unwrap();
    assert_eq!(ev.trust, Trust::Invalid);
    assert!(graph.contains(&ev.id).unwrap());
}

/// Multi-page cursor pagination across the `PAGE` (32) boundary must walk all
/// pinned entries in strict lexicographic order with zero gaps or duplicates
/// while excluding unpinned entries unless `include_untrusted` is `true`.
#[test]
fn multi_page_lexicographic_pagination_across_page_boundary_with_mixed_trust() {
    let dir = TempDir::new().unwrap();
    let (pinned_key, pinned_hex) = key_from_seed(16);
    let (unpinned_key, unpinned_hex) = key_from_seed(17);
    let graph = ReplayGraph::open(dir.path(), &[pinned_hex.clone()]).unwrap();

    let total_pinned = PAGE + 4;
    let mut expected_pinned = Vec::with_capacity(total_pinned);
    for i in 0..total_pinned {
        let env = signed_envelope(
            &pinned_key,
            &pinned_hex,
            "run",
            None,
            format!("pinned-{i}").as_bytes(),
        );
        let ev = graph.put(&env, None).unwrap();
        assert_eq!(ev.trust, Trust::Pinned);
        expected_pinned.push(ev.id);
    }
    expected_pinned.sort();

    for i in 0..3 {
        let env = signed_envelope(
            &unpinned_key,
            &unpinned_hex,
            "run",
            None,
            format!("unpinned-{i}").as_bytes(),
        );
        let ev = graph.put(&env, None).unwrap();
        assert_eq!(ev.trust, Trust::Unpinned);
    }

    let first_page = graph.page(None, false).unwrap();
    assert_eq!(first_page.len(), PAGE);
    let second_page = graph
        .page(first_page.last().map(String::as_str), false)
        .unwrap();
    assert_eq!(second_page.len(), 4);
    let empty_page = graph
        .page(second_page.last().map(String::as_str), false)
        .unwrap();
    assert!(empty_page.is_empty());

    let mut walked = first_page;
    walked.extend(second_page);
    assert_eq!(walked, expected_pinned);

    // Including untrusted exposes all PAGE + 4 + 3 = 39 entries across 2 pages.
    let all_p1 = graph.page(None, true).unwrap();
    let all_p2 = graph.page(all_p1.last().map(String::as_str), true).unwrap();
    assert_eq!(all_p1.len() + all_p2.len(), total_pinned + 3);
}

/// A pinned object linking to an unpinned predecessor preserves its verified
/// `SucceedsEdge` across cold reopen without conferring trust on the unpinned
/// predecessor itself.
#[test]
fn predecessor_chain_of_pinned_objects_persists_across_reopen_and_ignores_target_trust() {
    let dir = TempDir::new().unwrap();
    let (pinned_key, pinned_hex) = key_from_seed(18);
    let (unpinned_key, unpinned_hex) = key_from_seed(19);

    let (root_id, mid_id, tip_id) = {
        let graph = ReplayGraph::open(dir.path(), &[pinned_hex.clone()]).unwrap();
        let root = signed_envelope(&unpinned_key, &unpinned_hex, "run", None, b"root-u");
        let root_ev = graph.put(&root, None).unwrap();
        assert_eq!(root_ev.trust, Trust::Unpinned);

        let mid = signed_envelope(
            &pinned_key,
            &pinned_hex,
            "run",
            Some(root_ev.id.clone()),
            b"mid-p",
        );
        let mid_ev = graph.put(&mid, None).unwrap();

        let tip = signed_envelope(
            &pinned_key,
            &pinned_hex,
            "receipt",
            Some(mid_ev.id.clone()),
            b"tip-p",
        );
        let tip_ev = graph.put(&tip, None).unwrap();
        (root_ev.id, mid_ev.id, tip_ev.id)
    };

    let reopened = ReplayGraph::open(dir.path(), &[pinned_hex]).unwrap();
    assert!(reopened.predecessor(&tip_id).unwrap().is_some());
    assert!(reopened.predecessor(&mid_id).unwrap().is_some());
    // Target root remains untrusted despite being referenced by a pinned child.
    assert!(reopened.get(&root_id, false).is_err());
    assert!(reopened.predecessor(&root_id).is_err());
}

/// Re-putting an identical envelope with `expected: Some(&id)` both in-session
/// and after cold reopen is strictly idempotent and never duplicates inventory.
#[test]
fn duplicate_put_with_matching_expected_id_is_strictly_idempotent_across_reopen() {
    let dir = TempDir::new().unwrap();
    let (key, pub_hex) = key_from_seed(20);
    let env = signed_envelope(&key, &pub_hex, "encrypted", None, b"ciphertext-blob");

    let first_id = {
        let graph = ReplayGraph::open(dir.path(), &[pub_hex.clone()]).unwrap();
        let ev1 = graph.put(&env, None).unwrap();
        let ev2 = graph.put(&env, Some(&ev1.id)).unwrap();
        assert_eq!(ev1.id, ev2.id);
        assert_eq!(ev1.trust, ev2.trust);
        assert_eq!(ev1.size, ev2.size);
        assert_eq!(graph.page(None, false).unwrap().len(), 1);
        ev1.id
    };

    let reopened = ReplayGraph::open(dir.path(), &[pub_hex]).unwrap();
    let ev3 = reopened.put(&env, Some(&first_id)).unwrap();
    assert_eq!(ev3.id, first_id);
    assert_eq!(ev3.trust, Trust::Pinned);
    assert_eq!(reopened.page(None, false).unwrap().len(), 1);
}
