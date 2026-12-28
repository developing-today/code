#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::replay_graph`.
//!
//! Verifies strict lowercase-hex content IDs (`check_id`), Ed25519 trust
//! classification (`Pinned`, `Unpinned`, `Unsigned`, `Invalid`), default
//! quarantine visibility, predecessor link integrity, lexicographic paging,
//! and canonical JSON / metadata validation.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust, check_id};
use proptest::prelude::*;
use serde::Serialize;

const VALID_KINDS: [&str; 4] = ["run", "receipt", "artifact", "encrypted"];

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
struct CanonicalEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
}

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn issuer_hex(sk: &SigningKey) -> String {
    hex::encode(sk.verifying_key().to_bytes())
}

fn make_signed_envelope(
    sk: &SigningKey,
    kind: &str,
    previous: Option<String>,
    payload: &[u8],
    corrupt_sig_byte: Option<usize>,
) -> Vec<u8> {
    let issuer = issuer_hex(sk);
    let payload_b64 = STANDARD.encode(payload);
    let msg = SignedMessage {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: &previous,
        issuer: &issuer,
        payload: &payload_b64,
    };
    let mut sig_bytes = sk.sign(&serde_json::to_vec(&msg).unwrap()).to_bytes();
    if let Some(idx) = corrupt_sig_byte {
        sig_bytes[idx % sig_bytes.len()] ^= 0x01;
    }
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: Some(issuer),
        payload: payload_b64,
        signature: Some(hex::encode(sig_bytes)),
    };
    serde_json::to_vec(&env).unwrap()
}

fn make_unsigned_envelope(kind: &str, previous: Option<String>, payload: &[u8]) -> Vec<u8> {
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: None,
        payload: STANDARD.encode(payload),
        signature: None,
    };
    serde_json::to_vec(&env).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_check_id_accepts_only_strict_lowercase_64_hex(
        raw in any::<[u8; 32]>(),
        bad_len in (0usize..128).prop_filter("non-64 length", |l| *l != 64),
    ) {
        let lower = hex::encode(raw);
        prop_assert!(check_id(&lower).is_ok());

        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(check_id(&upper).is_err());
        }

        let wrong_len = "a".repeat(bad_len);
        prop_assert!(check_id(&wrong_len).is_err());

        let mut bad_char = lower.into_bytes();
        bad_char[0] = b'g';
        let bad_str = String::from_utf8(bad_char).unwrap();
        prop_assert!(check_id(&bad_str).is_err());
    }

    #[test]
    fn prop_trust_classification_visibility_and_idempotent_put(
        pinned_seed in any::<[u8; 32]>(),
        unpinned_seed in any::<[u8; 32]>(),
        kind_idx in 0usize..4,
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assume!(pinned_seed != unpinned_seed);
        let pinned_sk = signing_key_from_seed(pinned_seed);
        let unpinned_sk = signing_key_from_seed(unpinned_seed);
        let kind = VALID_KINDS[kind_idx];

        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[issuer_hex(&pinned_sk)]).unwrap();

        let pinned_bytes = make_signed_envelope(&pinned_sk, kind, None, &payload, None);
        let ev_pinned = graph.put(&pinned_bytes, None).unwrap();
        prop_assert_eq!(ev_pinned.trust, Trust::Pinned);
        prop_assert_eq!(ev_pinned.size, pinned_bytes.len());
        prop_assert!(graph.contains(&ev_pinned.id).unwrap());

        let ev_repeat = graph.put(&pinned_bytes, Some(&ev_pinned.id)).unwrap();
        prop_assert_eq!(&ev_repeat.id, &ev_pinned.id);
        prop_assert_eq!(ev_repeat.trust, Trust::Pinned);

        let wrong_expected = "0".repeat(64);
        if wrong_expected != ev_pinned.id {
            prop_assert!(graph.put(&pinned_bytes, Some(&wrong_expected)).is_err());
        }

        let (got_ev, got_bytes) = graph.get(&ev_pinned.id, false).unwrap();
        prop_assert_eq!(got_ev.trust, Trust::Pinned);
        prop_assert_eq!(got_bytes, pinned_bytes);

        let unpinned_bytes = make_signed_envelope(&unpinned_sk, kind, None, &payload, None);
        let ev_unpinned = graph.put(&unpinned_bytes, None).unwrap();
        prop_assert_eq!(ev_unpinned.trust, Trust::Unpinned);
        prop_assert!(graph.get(&ev_unpinned.id, false).is_err());
        prop_assert_eq!(graph.get(&ev_unpinned.id, true).unwrap().1, unpinned_bytes);

        let unsigned_bytes = make_unsigned_envelope(kind, None, &payload);
        let ev_unsigned = graph.put(&unsigned_bytes, None).unwrap();
        prop_assert_eq!(ev_unsigned.trust, Trust::Unsigned);
        prop_assert!(graph.get(&ev_unsigned.id, false).is_err());
        prop_assert_eq!(graph.get(&ev_unsigned.id, true).unwrap().1, unsigned_bytes);

        let pinned_page = graph.page(None, false).unwrap();
        prop_assert_eq!(pinned_page, vec![ev_pinned.id.clone()]);

        let all_page = graph.page(None, true).unwrap();
        prop_assert_eq!(all_page.len(), 3);
        prop_assert!(all_page.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn prop_corrupted_signature_quarantined_as_invalid(
        seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let sk = signing_key_from_seed(seed);
        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[issuer_hex(&sk)]).unwrap();

        let bad_sig_bytes = make_signed_envelope(&sk, "receipt", None, &payload, Some(flip_idx));
        let ev = graph.put(&bad_sig_bytes, None).unwrap();
        prop_assert_eq!(ev.trust, Trust::Invalid);
        prop_assert!(graph.get(&ev.id, false).is_err());
        prop_assert!(graph.predecessor(&ev.id).is_err());
        prop_assert_eq!(graph.get(&ev.id, true).unwrap().0.trust, Trust::Invalid);
    }

    #[test]
    fn prop_predecessor_chain_and_cursor_paging(
        seed in any::<[u8; 32]>(),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 2..=6),
    ) {
        let sk = signing_key_from_seed(seed);
        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[issuer_hex(&sk)]).unwrap();

        let mut prev_id: Option<String> = None;
        let mut ids = Vec::with_capacity(payloads.len());
        for (i, payload) in payloads.iter().enumerate() {
            let kind = VALID_KINDS[i % VALID_KINDS.len()];
            let bytes = make_signed_envelope(&sk, kind, prev_id.clone(), payload, None);
            let ev = graph.put(&bytes, None).unwrap();
            let pred = graph.predecessor(&ev.id).unwrap();
            if prev_id.is_some() {
                prop_assert!(pred.is_some());
            } else {
                prop_assert!(pred.is_none());
            }
            prev_id = Some(ev.id.clone());
            ids.push(ev.id);
        }

        let mut expected = ids;
        expected.sort();
        expected.dedup();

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
            if collected.len() >= expected.len() {
                break;
            }
        }
        prop_assert_eq!(collected, expected);
    }

    #[test]
    fn prop_non_canonical_json_or_bad_metadata_rejected(
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        bad_kind in "[a-z]{1,12}".prop_filter("must not be a valid kind", |k| !VALID_KINDS.contains(&k.as_str())),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();

        let pretty = serde_json::to_vec_pretty(&CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: "run",
            previous: None,
            issuer: None,
            payload: STANDARD.encode(&payload),
            signature: None,
        })
        .unwrap();
        prop_assert!(graph.put(&pretty, None).is_err());

        let wrong_kind = serde_json::to_vec(&CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: &bad_kind,
            previous: None,
            issuer: None,
            payload: STANDARD.encode(&payload),
            signature: None,
        })
        .unwrap();
        prop_assert!(graph.put(&wrong_kind, None).is_err());

        let bad_b64 = serde_json::to_vec(&CanonicalEnvelope {
            schema: "id.replay.public/v1",
            namespace: "public/replays",
            kind: "artifact",
            previous: None,
            issuer: None,
            payload: "not valid base64!!!".to_owned(),
            signature: None,
        })
        .unwrap();
        prop_assert!(graph.put(&bad_b64, None).is_err());
    }
}
