//! Defensive offline-replay verification tests for `id_store::replay_graph` (#28956).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust, check_id};
use serde::Serialize;
use tempfile::TempDir;

#[derive(Serialize)]
struct SignedMessage<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: &'a Option<String>,
    issuer: &'a str,
    payload: &'a str,
}

#[derive(Serialize)]
struct CanonicalEnvelope {
    schema: String,
    namespace: String,
    kind: String,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn key_from_seed(seed: u8) -> (SigningKey, String) {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let vk_hex = hex::encode(sk.verifying_key().to_bytes());
    (sk, vk_hex)
}

fn build_signed_envelope(
    sk: &SigningKey,
    kind: &str,
    previous: Option<String>,
    raw_payload: &[u8],
) -> Vec<u8> {
    let issuer = hex::encode(sk.verifying_key().to_bytes());
    let payload = STANDARD.encode(raw_payload);
    let msg = SignedMessage {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: &issuer,
        payload: &payload,
    };
    let msg_bytes = serde_json::to_vec(&msg).expect("serialize signed message");
    let sig = hex::encode(sk.sign(&msg_bytes).to_bytes());
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1".to_owned(),
        namespace: "public/replays".to_owned(),
        kind: kind.to_owned(),
        previous,
        issuer: Some(issuer),
        payload,
        signature: Some(sig),
    };
    serde_json::to_vec(&env).expect("serialize canonical envelope")
}

fn build_unsigned_envelope(kind: &str, previous: Option<String>, raw_payload: &[u8]) -> Vec<u8> {
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1".to_owned(),
        namespace: "public/replays".to_owned(),
        kind: kind.to_owned(),
        previous,
        issuer: None,
        payload: STANDARD.encode(raw_payload),
        signature: None,
    };
    serde_json::to_vec(&env).expect("serialize unsigned envelope")
}

#[test]
fn check_id_and_open_reject_non_canonical_hex_and_cursor_aliasing() {
    let valid = "a".repeat(64);
    assert!(check_id(&valid).is_ok());

    // Uppercase hex, short/long, path traversal, and non-hex characters must fail.
    assert!(check_id(&"A".repeat(64)).is_err());
    assert!(check_id(&"a".repeat(63)).is_err());
    assert!(check_id(&"a".repeat(65)).is_err());
    assert!(check_id("../etc/passwd").is_err());
    assert!(check_id(&format!("{}g", "a".repeat(63))).is_err());

    let dir = TempDir::new().expect("tempdir");
    let (_sk, vk_hex) = key_from_seed(1);
    assert!(ReplayGraph::open(dir.path(), &[vk_hex.to_uppercase()]).is_err());
    assert!(ReplayGraph::open(dir.path(), &["not-a-key".to_owned()]).is_err());
}

#[test]
fn put_rejects_non_canonical_json_duplicate_keys_unknown_fields_and_bad_metadata() {
    let dir = TempDir::new().expect("tempdir");
    let (sk, vk_hex) = key_from_seed(2);
    let graph = ReplayGraph::open(dir.path(), &[vk_hex]).expect("open graph");

    let valid = build_signed_envelope(&sk, "run", None, b"hello");

    // Trailing whitespace breaks canonical JSON equality.
    let mut padded = valid.clone();
    padded.push(b'\n');
    assert!(graph.put(&padded, None).is_err());

    // Duplicate JSON key must be rejected by from_slice_without_duplicate_keys.
    let dup = br#"{"schema":"id.replay.public/v1","schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"aGVsbG8=","signature":null}"#;
    assert!(graph.put(dup, None).is_err());

    // Unknown field rejected via deny_unknown_fields.
    let extra = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"aGVsbG8=","signature":null,"extra":1}"#;
    assert!(graph.put(extra, None).is_err());

    // Wrong namespace, unsupported kind, invalid base64 payload, and wrong expected ID.
    let bad_ns = br#"{"schema":"id.replay.public/v1","namespace":"private/replays","kind":"run","previous":null,"issuer":null,"payload":"aGVsbG8=","signature":null}"#;
    assert!(graph.put(bad_ns, None).is_err());

    let bad_kind = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"exec","previous":null,"issuer":null,"payload":"aGVsbG8=","signature":null}"#;
    assert!(graph.put(bad_kind, None).is_err());

    let bad_b64 = br#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"!!!not-base64!!!","signature":null}"#;
    assert!(graph.put(bad_b64, None).is_err());

    assert!(graph.put(&valid, Some(&"0".repeat(64))).is_err());
}

#[test]
fn trust_classification_and_default_visibility_fail_closed() {
    let dir = TempDir::new().expect("tempdir");
    let (pinned_sk, pinned_vk) = key_from_seed(10);
    let (unpinned_sk, _unpinned_vk) = key_from_seed(11);
    let graph = ReplayGraph::open(dir.path(), &[pinned_vk]).expect("open graph");

    let pinned_bytes = build_signed_envelope(&pinned_sk, "receipt", None, b"pinned");
    let unpinned_bytes = build_signed_envelope(&unpinned_sk, "receipt", None, b"unpinned");
    let unsigned_bytes = build_unsigned_envelope("artifact", None, b"unsigned");

    // Flip signature bit -> Trust::Invalid (quarantined, never visible by default).
    let mut invalid_env: serde_json::Value =
        serde_json::from_slice(&pinned_bytes).expect("parse json");
    let orig_sig = invalid_env["signature"].as_str().expect("sig").to_owned();
    let flipped = if orig_sig.starts_with('0') {
        format!("1{}", &orig_sig[1..])
    } else {
        format!("0{}", &orig_sig[1..])
    };
    invalid_env["signature"] = serde_json::Value::String(flipped);
    let invalid_struct = CanonicalEnvelope {
        schema: invalid_env["schema"].as_str().unwrap().to_owned(),
        namespace: invalid_env["namespace"].as_str().unwrap().to_owned(),
        kind: invalid_env["kind"].as_str().unwrap().to_owned(),
        previous: None,
        issuer: Some(invalid_env["issuer"].as_str().unwrap().to_owned()),
        payload: invalid_env["payload"].as_str().unwrap().to_owned(),
        signature: Some(invalid_env["signature"].as_str().unwrap().to_owned()),
    };
    let invalid_bytes = serde_json::to_vec(&invalid_struct).expect("encode invalid");

    let e_pinned = graph.put(&pinned_bytes, None).expect("put pinned");
    let e_unpinned = graph.put(&unpinned_bytes, None).expect("put unpinned");
    let e_unsigned = graph.put(&unsigned_bytes, None).expect("put unsigned");
    let e_invalid = graph.put(&invalid_bytes, None).expect("put invalid");

    assert_eq!(e_pinned.trust, Trust::Pinned);
    assert_eq!(e_unpinned.trust, Trust::Unpinned);
    assert_eq!(e_unsigned.trust, Trust::Unsigned);
    assert_eq!(e_invalid.trust, Trust::Invalid);

    // Default visibility exposes only Pinned.
    assert!(graph.get(&e_pinned.id, false).is_ok());
    assert!(graph.get(&e_unpinned.id, false).is_err());
    assert!(graph.get(&e_unsigned.id, false).is_err());
    assert!(graph.get(&e_invalid.id, false).is_err());
    assert_eq!(
        graph.page(None, false).expect("page"),
        vec![e_pinned.id.clone()]
    );

    // Explicit opt-in exposes quarantined entries without promoting trust.
    let (got_inv, _) = graph.get(&e_invalid.id, true).expect("get untrusted");
    assert_eq!(got_inv.trust, Trust::Invalid);
    assert_eq!(graph.page(None, true).expect("page all").len(), 4);
}

#[test]
fn predecessor_edge_persists_for_pinned_and_rejects_untrusted_or_invalid_links() {
    let dir = TempDir::new().expect("tempdir");
    let (sk, vk) = key_from_seed(20);
    let graph = ReplayGraph::open(dir.path(), &[vk]).expect("open graph");

    let first_bytes = build_signed_envelope(&sk, "run", None, b"first");
    let first = graph.put(&first_bytes, None).expect("put first");
    assert_eq!(graph.predecessor(&first.id).expect("pred first"), None);

    let second_bytes = build_signed_envelope(&sk, "run", Some(first.id.clone()), b"second");
    let second = graph.put(&second_bytes, None).expect("put second");
    assert!(
        graph
            .predecessor(&second.id)
            .expect("pred second")
            .is_some()
    );

    // Invalid uppercase previous ID must be rejected on put.
    let bad_prev = build_signed_envelope(&sk, "run", Some(first.id.to_uppercase()), b"bad");
    assert!(graph.put(&bad_prev, None).is_err());

    // Unsigned object with a valid previous link cannot be queried via predecessor().
    let unsigned_child = build_unsigned_envelope("run", Some(first.id.clone()), b"u-child");
    let u_ev = graph
        .put(&unsigned_child, None)
        .expect("put unsigned child");
    assert!(graph.predecessor(&u_ev.id).is_err());
}

#[test]
fn idempotent_duplicate_put_and_cold_reopen_pin_rotation() {
    let dir = TempDir::new().expect("tempdir");
    let (sk_a, vk_a) = key_from_seed(30);
    let (sk_b, vk_b) = key_from_seed(31);

    let bytes_a = build_signed_envelope(&sk_a, "encrypted", None, b"payload-a");
    let bytes_b = build_signed_envelope(&sk_b, "encrypted", None, b"payload-b");

    let (id_a, id_b) = {
        let g1 = ReplayGraph::open(dir.path(), &[vk_a]).expect("open with pin A");
        let ev_a1 = g1.put(&bytes_a, None).expect("put A");
        let ev_a2 = g1.put(&bytes_a, Some(&ev_a1.id)).expect("idempotent put A");
        assert_eq!(ev_a1.id, ev_a2.id);
        assert_eq!(ev_a1.trust, Trust::Pinned);
        assert!(g1.contains(&ev_a1.id).expect("contains A"));

        let ev_b = g1.put(&bytes_b, None).expect("put B");
        assert_eq!(ev_b.trust, Trust::Unpinned);
        (ev_a1.id, ev_b.id)
    };

    // Reopen with pin B only: A must demote to Unpinned and B must promote to Pinned.
    let g2 = ReplayGraph::open(dir.path(), &[vk_b]).expect("reopen with pin B");
    assert!(g2.get(&id_a, false).is_err());
    let (re_a, _) = g2.get(&id_a, true).expect("get A untrusted");
    assert_eq!(re_a.trust, Trust::Unpinned);

    let (re_b, _) = g2.get(&id_b, false).expect("get B pinned");
    assert_eq!(re_b.trust, Trust::Pinned);
}

#[test]
fn exclusive_cursor_pagination_is_lexicographic_and_rejects_bad_cursors() {
    let dir = TempDir::new().expect("tempdir");
    let (sk, vk) = key_from_seed(40);
    let graph = ReplayGraph::open(dir.path(), &[vk]).expect("open graph");

    let mut ids = Vec::new();
    for i in 0..5u8 {
        let b = build_signed_envelope(&sk, "run", None, &[i; 8]);
        ids.push(graph.put(&b, None).expect("put").id);
    }
    ids.sort();

    let full = graph.page(None, false).expect("full page");
    assert_eq!(full, ids);
    assert!(full.len() <= PAGE);

    let after_first = graph.page(Some(&ids[0]), false).expect("after first");
    assert_eq!(after_first, ids[1..]);

    let after_last = graph.page(Some(&ids[4]), false).expect("after last");
    assert!(after_last.is_empty());

    assert!(graph.page(Some("NOT_A_VALID_CURSOR"), false).is_err());
}
