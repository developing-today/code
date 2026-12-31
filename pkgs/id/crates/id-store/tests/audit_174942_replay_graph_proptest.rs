#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::replay_graph` covering canonical
//! envelope verification, trust classification, predecessor edges, cursor
//! pagination, and ID validation invariants.
//!
//! ABI drift-audit scope (Run 234, 2026-12-31T23:31:45Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `da792fe06245`.
//! This file is a pure Rust `id-store` replay-graph property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust, check_id};
use proptest::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tempfile::tempdir;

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
struct CanonicalEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn kind_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("run"),
        Just("receipt"),
        Just("artifact"),
        Just("encrypted"),
    ]
}

fn build_envelope(
    kind: &str,
    previous: Option<String>,
    payload_bytes: &[u8],
    signer: Option<&SigningKey>,
    corrupt_sig: bool,
) -> (Vec<u8>, String) {
    let payload = STANDARD.encode(payload_bytes);
    let (issuer, signature) = match signer {
        None => (None, None),
        Some(key) => {
            let issuer_hex = hex::encode(key.verifying_key().to_bytes());
            let body = SignedBody {
                schema: "id.replay.public/v1",
                namespace: "public/replays",
                kind,
                previous: &previous,
                issuer: &issuer_hex,
                payload: &payload,
            };
            let msg = serde_json::to_vec(&body).unwrap();
            let mut sig_bytes = key.sign(&msg).to_bytes();
            if corrupt_sig {
                sig_bytes[0] ^= 0xff;
            }
            (Some(issuer_hex), Some(hex::encode(sig_bytes)))
        }
    };
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer,
        payload,
        signature,
    };
    let bytes = serde_json::to_vec(&env).unwrap();
    let id = hex::encode(Sha256::digest(&bytes));
    (bytes, id)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn check_id_accepts_canonical_lowercase_hex_and_rejects_uppercase_or_wrong_len(
        raw in prop::array::uniform32(any::<u8>()),
        bad_len in prop::collection::vec(b'a'..=b'f', 0..63),
    ) {
        let lower = hex::encode(raw);
        prop_assert!(check_id(&lower).is_ok());

        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(check_id(&upper).is_err());
        }

        let short = String::from_utf8(bad_len).unwrap();
        prop_assert!(check_id(&short).is_err());
    }

    #[test]
    fn pinned_unpinned_unsigned_and_invalid_trust_classification_roundtrips(
        pinned_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        kind in kind_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        prop_assume!(pinned_seed != other_seed);
        let dir = tempdir().unwrap();
        let pinned_key = SigningKey::from_bytes(&pinned_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let pin_hex = hex::encode(pinned_key.verifying_key().to_bytes());

        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();

        let (p_bytes, p_id) = build_envelope(kind, None, &payload, Some(&pinned_key), false);
        let ev_pinned = graph.put(&p_bytes, Some(&p_id)).unwrap();
        prop_assert_eq!(ev_pinned.id.as_str(), p_id.as_str());
        prop_assert_eq!(ev_pinned.trust, Trust::Pinned);
        prop_assert_eq!(ev_pinned.size, p_bytes.len());
        prop_assert!(graph.contains(&p_id).unwrap());

        let (got_ev, got_bytes) = graph.get(&p_id, false).unwrap();
        prop_assert_eq!(got_ev.trust, Trust::Pinned);
        prop_assert_eq!(&got_bytes, &p_bytes);

        let (u_bytes, u_id) = build_envelope(kind, None, &payload, None, false);
        let ev_unsigned = graph.put(&u_bytes, Some(&u_id)).unwrap();
        prop_assert_eq!(ev_unsigned.trust, Trust::Unsigned);
        prop_assert!(graph.get(&u_id, false).is_err());
        prop_assert_eq!(graph.get(&u_id, true).unwrap().1, u_bytes);

        let (un_bytes, un_id) = build_envelope(kind, None, &payload, Some(&other_key), false);
        let ev_unpinned = graph.put(&un_bytes, Some(&un_id)).unwrap();
        prop_assert_eq!(ev_unpinned.trust, Trust::Unpinned);
        prop_assert!(graph.get(&un_id, false).is_err());
        prop_assert_eq!(graph.get(&un_id, true).unwrap().1, un_bytes);

        let (inv_bytes, inv_id) = build_envelope(kind, None, &payload, Some(&pinned_key), true);
        let ev_invalid = graph.put(&inv_bytes, Some(&inv_id)).unwrap();
        prop_assert_eq!(ev_invalid.trust, Trust::Invalid);
        prop_assert!(graph.get(&inv_id, false).is_err());
        prop_assert_eq!(graph.get(&inv_id, true).unwrap().1, inv_bytes);

        // Idempotent duplicate put returns identical metadata.
        let ev_dup = graph.put(&p_bytes, Some(&p_id)).unwrap();
        prop_assert_eq!(ev_dup.id, p_id);
        prop_assert_eq!(ev_dup.trust, Trust::Pinned);
    }

    #[test]
    fn predecessor_edge_and_strict_lexicographic_paging_preserve_order(
        seed in prop::array::uniform32(any::<u8>()),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 2..12),
    ) {
        let dir = tempdir().unwrap();
        let key = SigningKey::from_bytes(&seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();

        let mut prev: Option<String> = None;
        let mut expected_ids = std::collections::BTreeSet::new();

        for payload in &payloads {
            let (bytes, id) = build_envelope("run", prev.clone(), payload, Some(&key), false);
            let ev = graph.put(&bytes, Some(&id)).unwrap();
            prop_assert_eq!(ev.trust, Trust::Pinned);
            if prev.is_some() {
                prop_assert!(graph.predecessor(&id).unwrap().is_some());
            } else {
                prop_assert!(graph.predecessor(&id).unwrap().is_none());
            }
            expected_ids.insert(id.clone());
            prev = Some(id);
        }

        let mut collected = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = graph.page(cursor.as_deref(), false).unwrap();
            prop_assert!(page.len() <= PAGE);
            if page.is_empty() {
                break;
            }
            cursor = page.last().cloned();
            collected.extend(page);
        }

        let expected_vec: Vec<String> = expected_ids.into_iter().collect();
        prop_assert_eq!(collected, expected_vec);
    }

    #[test]
    fn expected_hash_mismatch_is_rejected_without_inserting(
        seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 0..128),
        wrong_hash in prop::array::uniform32(any::<u8>()),
    ) {
        let dir = tempdir().unwrap();
        let key = SigningKey::from_bytes(&seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();

        let (bytes, actual_id) = build_envelope("artifact", None, &payload, Some(&key), false);
        let wrong_hex = hex::encode(wrong_hash);
        prop_assume!(wrong_hex != actual_id);

        prop_assert!(graph.put(&bytes, Some(&wrong_hex)).is_err());
        prop_assert!(!graph.contains(&actual_id).unwrap());
    }
}
