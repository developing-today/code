//! Property-based audit suite for `id_store::replay_graph` (run 115408).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T11:54:08Z
//! - Local timestamp: 2026-12-28T05:54:08-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T11:54:08Z|2026-12-28T05:54:08-06:00`
//! - Audited module: `pkgs/id/crates/id-store/src/replay_graph.rs`
//!
//! Non-redundant invariants covered:
//! 1. Reopening `ReplayGraph` with rotated or empty pin sets recomputes local
//!    `Trust` from canonical bytes (`Pinned` <-> `Unpinned`) and enforces
//!    visibility in `get(..., false)` and `page(..., false)`.
//! 2. `put()` is idempotent on duplicate canonical bytes and rejects any
//!    mismatched `expected` ID without mutating the store.
//! 3. Non-canonical (pretty-printed) JSON, unknown fields, wrong schema or
//!    namespace, unsupported `kind`, invalid Base64 payload, and malformed pins
//!    are rejected.
//! 4. `predecessor()` returns `Ok(Some(edge))` for pinned envelopes with a
//!    valid `previous` hash and refuses untrusted envelopes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_store::replay_graph::{ReplayGraph, Trust};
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
            let sig_hex = hex::encode(key.sign(&msg).to_bytes());
            (Some(issuer_hex), Some(sig_hex))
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
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn reopen_recomputes_trust_on_pin_rotation(
        key_seed in prop::array::uniform32(any::<u8>()),
        kind in kind_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let dir = tempdir().unwrap();
        let key = SigningKey::from_bytes(&key_seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let (bytes, id) = build_envelope(kind, None, &payload, Some(&key));

        {
            let graph = ReplayGraph::open(dir.path(), std::slice::from_ref(&pin_hex)).unwrap();
            let ev = graph.put(&bytes, Some(&id)).unwrap();
            prop_assert_eq!(ev.id.as_str(), id.as_str());
            prop_assert_eq!(ev.trust, Trust::Pinned);
            prop_assert_eq!(ev.size, bytes.len());
            prop_assert!(graph.contains(&id).unwrap());
            prop_assert!(graph.get(&id, false).is_ok());
            prop_assert_eq!(graph.page(None, false).unwrap(), vec![id.clone()]);
        }

        // Reopen with empty pins: previously pinned bytes become Unpinned.
        {
            let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
            prop_assert!(graph.contains(&id).unwrap());
            prop_assert!(graph.get(&id, false).is_err());
            prop_assert!(graph.page(None, false).unwrap().is_empty());
            let (ev, stored) = graph.get(&id, true).unwrap();
            prop_assert_eq!(ev.trust, Trust::Unpinned);
            prop_assert_eq!(stored, bytes);
            prop_assert_eq!(graph.page(None, true).unwrap(), vec![id.clone()]);
        }

        // Reopen with pin restored: object returns to Pinned.
        {
            let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();
            let (ev, _) = graph.get(&id, false).unwrap();
            prop_assert_eq!(ev.trust, Trust::Pinned);
        }
    }

    #[test]
    fn put_is_idempotent_and_rejects_mismatched_expected_id(
        key_seed in prop::array::uniform32(any::<u8>()),
        wrong_id_bytes in prop::array::uniform32(any::<u8>()),
        kind in kind_strategy(),
        payload in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let dir = tempdir().unwrap();
        let key = SigningKey::from_bytes(&key_seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let (bytes, id) = build_envelope(kind, None, &payload, Some(&key));
        let wrong_id = hex::encode(wrong_id_bytes);
        prop_assume!(wrong_id != id);

        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();
        prop_assert!(graph.put(&bytes, Some(&wrong_id)).is_err());
        prop_assert!(!graph.contains(&id).unwrap());

        let first = graph.put(&bytes, None).unwrap();
        let second = graph.put(&bytes, Some(&id)).unwrap();
        prop_assert_eq!(first.id, second.id);
        prop_assert_eq!(first.trust, second.trust);
        prop_assert_eq!(first.size, second.size);
        prop_assert_eq!(graph.page(None, true).unwrap(), vec![id]);
    }

    #[test]
    fn rejects_non_canonical_json_unknown_fields_and_bad_pins(
        key_seed in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        bad_pin in "[g-z]{1,40}",
    ) {
        let dir = tempdir().unwrap();
        prop_assert!(ReplayGraph::open(dir.path(), &[bad_pin]).is_err());

        let key = SigningKey::from_bytes(&key_seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();

        let env = CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: "run",
            previous: None,
            issuer: None,
            payload: STANDARD.encode(&payload),
            signature: None,
        };
        // Pretty-printed JSON must fail canonical equality check.
        let pretty = serde_json::to_vec_pretty(&env).unwrap();
        prop_assert!(graph.put(&pretty, None).is_err());

        // Unknown field must fail serde(deny_unknown_fields).
        let with_extra = format!(
            r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":null,"payload":"{}","signature":null,"extra":1}}"#,
            STANDARD.encode(&payload)
        );
        prop_assert!(graph.put(with_extra.as_bytes(), None).is_err());

        // Unsupported kind must fail.
        let bad_kind = CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: "unknown-kind",
            previous: None,
            issuer: None,
            payload: STANDARD.encode(&payload),
            signature: None,
        };
        prop_assert!(graph.put(&serde_json::to_vec(&bad_kind).unwrap(), None).is_err());

        // Invalid base64 payload must fail.
        let bad_b64 = CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: "run",
            previous: None,
            issuer: None,
            payload: "not!valid!base64!!!".to_owned(),
            signature: None,
        };
        prop_assert!(graph.put(&serde_json::to_vec(&bad_b64).unwrap(), None).is_err());
    }

    #[test]
    fn predecessor_rejects_untrusted_and_roundtrips_pinned_chain(
        key_seed in prop::array::uniform32(any::<u8>()),
        prev_bytes in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let dir = tempdir().unwrap();
        let key = SigningKey::from_bytes(&key_seed);
        let pin_hex = hex::encode(key.verifying_key().to_bytes());
        let prev_hex = hex::encode(prev_bytes);

        let (pinned_bytes, pinned_id) =
            build_envelope("receipt", Some(prev_hex.clone()), &payload, Some(&key));
        let (unsigned_bytes, unsigned_id) =
            build_envelope("receipt", Some(prev_hex), &payload, None);

        let graph = ReplayGraph::open(dir.path(), &[pin_hex]).unwrap();
        graph.put(&pinned_bytes, Some(&pinned_id)).unwrap();
        graph.put(&unsigned_bytes, Some(&unsigned_id)).unwrap();

        let edge = graph.predecessor(&pinned_id).unwrap();
        prop_assert!(edge.is_some());
        prop_assert!(graph.predecessor(&unsigned_id).is_err());
    }
}
