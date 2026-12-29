//! Property-based audit suite for `id_store::replay_graph`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime exposes only the generic name `Gemini`)
//! - UTC timestamp: 2026-12-28T21:56:29Z
//! - Local timestamp: 2026-12-28T15:56:29-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-28T21:56:29Z|2026-12-28T15:56:29-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/replay_graph.rs` (Rank #01, `00bd1ddbfe16`)
//!
//! Invariants covered:
//! 1. Reopening `ReplayGraph` with a rotated pin set recomputes local `Trust`
//!    (`Pinned` <-> `Unpinned`) from canonical bytes without mutating storage,
//!    and `open` rejects non-canonical uppercase pin spellings.
//! 2. Supplying a mismatched `expected` ID to `put` fails without persisting,
//!    whereas supplying the exact canonical SHA-256 ID persists and indexes it.
//! 3. Non-canonical JSON whitespace, duplicate JSON keys, and invalid base64
//!    payloads are rejected without mutating the store.
//! 4. Partial signing material (issuer without signature, or signature without
//!    issuer) classifies as `Trust::Invalid` and is quarantined by default.
//! 5. Predecessor links persist across database reopens for `Pinned` objects,
//!    remain inaccessible via `predecessor` for unpinned objects, and reject
//!    malformed predecessor IDs.
//! 6. Lexicographic `page` cursor iteration spans `PAGE` boundaries without
//!    duplicates or omissions, honors `include_untrusted`, and rejects
//!    non-canonical cursors.

use std::collections::BTreeSet;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust};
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

fn issuer_hex(sk: &SigningKey) -> String {
    hex::encode(sk.verifying_key().to_bytes())
}

fn make_signed_envelope(
    sk: &SigningKey,
    kind: &str,
    previous: Option<String>,
    payload: &[u8],
) -> Result<Vec<u8>, TestCaseError> {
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
    let msg_bytes = serde_json::to_vec(&msg)
        .map_err(|err| TestCaseError::fail(format!("serialize signed message failed: {err}")))?;
    let sig_bytes = sk.sign(&msg_bytes).to_bytes();
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: Some(issuer),
        payload: payload_b64,
        signature: Some(hex::encode(sig_bytes)),
    };
    serde_json::to_vec(&env)
        .map_err(|err| TestCaseError::fail(format!("serialize envelope failed: {err}")))
}

fn make_raw_envelope(
    kind: &str,
    previous: Option<String>,
    issuer: Option<String>,
    payload: String,
    signature: Option<String>,
) -> Result<Vec<u8>, TestCaseError> {
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer,
        payload,
        signature,
    };
    serde_json::to_vec(&env)
        .map_err(|err| TestCaseError::fail(format!("serialize raw envelope failed: {err}")))
}

fn flip_first_hex_nibble(id: &str) -> Result<String, TestCaseError> {
    let mut bytes = id.as_bytes().to_vec();
    let Some(first) = bytes.first_mut() else {
        return Err(TestCaseError::fail("empty hex id"));
    };
    *first = if *first == b'0' { b'1' } else { b'0' };
    String::from_utf8(bytes)
        .map_err(|err| TestCaseError::fail(format!("invalid utf8 after hex flip: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_reopen_recomputes_trust_under_pin_rotation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        kind_idx in 0usize..4,
        payload_a in prop::collection::vec(any::<u8>(), 0..=64),
        payload_b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let sk_b = SigningKey::from_bytes(&seed_b);
        let pin_a = issuer_hex(&sk_a);
        let pin_b = issuer_hex(&sk_b);
        let kind = VALID_KINDS[kind_idx];

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;

        let upper_pin = pin_a.to_ascii_uppercase();
        if upper_pin != pin_a {
            prop_assert!(ReplayGraph::open(dir.path(), &[upper_pin]).is_err());
        }

        let bytes_a = make_signed_envelope(&sk_a, kind, None, &payload_a)?;
        let bytes_b = make_signed_envelope(&sk_b, kind, None, &payload_b)?;
        let bytes_u = make_raw_envelope(kind, None, None, STANDARD.encode(&payload_a), None)?;

        let (id_a, id_b, id_u) = {
            let graph = ReplayGraph::open(dir.path(), &[pin_a])
                .map_err(|err| TestCaseError::fail(format!("open(pin_a) failed: {err}")))?;
            let ev_a = graph
                .put(&bytes_a, None)
                .map_err(|err| TestCaseError::fail(format!("put(a) failed: {err}")))?;
            let ev_b = graph
                .put(&bytes_b, None)
                .map_err(|err| TestCaseError::fail(format!("put(b) failed: {err}")))?;
            let ev_u = graph
                .put(&bytes_u, None)
                .map_err(|err| TestCaseError::fail(format!("put(u) failed: {err}")))?;

            prop_assert_eq!(ev_a.trust, Trust::Pinned);
            prop_assert_eq!(ev_b.trust, Trust::Unpinned);
            prop_assert_eq!(ev_u.trust, Trust::Unsigned);
            (ev_a.id, ev_b.id, ev_u.id)
        };

        // Reopen with rotated pin set [pin_b]: trust must flip locally.
        let reopened = ReplayGraph::open(dir.path(), &[pin_b])
            .map_err(|err| TestCaseError::fail(format!("open(pin_b) failed: {err}")))?;

        prop_assert!(reopened.get(&id_a, false).is_err());
        let (ev_a_after, raw_a) = reopened
            .get(&id_a, true)
            .map_err(|err| TestCaseError::fail(format!("get(a, true) failed: {err}")))?;
        prop_assert_eq!(ev_a_after.trust, Trust::Unpinned);
        prop_assert_eq!(raw_a, bytes_a);

        let (ev_b_after, raw_b) = reopened
            .get(&id_b, false)
            .map_err(|err| TestCaseError::fail(format!("get(b, false) failed: {err}")))?;
        prop_assert_eq!(ev_b_after.trust, Trust::Pinned);
        prop_assert_eq!(raw_b, bytes_b);

        prop_assert!(reopened.get(&id_u, false).is_err());
        let (ev_u_after, _) = reopened
            .get(&id_u, true)
            .map_err(|err| TestCaseError::fail(format!("get(u, true) failed: {err}")))?;
        prop_assert_eq!(ev_u_after.trust, Trust::Unsigned);

        let pinned_page = reopened
            .page(None, false)
            .map_err(|err| TestCaseError::fail(format!("page(false) failed: {err}")))?;
        prop_assert_eq!(pinned_page, vec![id_b]);
    }

    #[test]
    fn prop_expected_id_mismatch_is_rejected_without_persisting(
        seed in any::<[u8; 32]>(),
        kind_idx in 0usize..4,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pin = issuer_hex(&sk);
        let kind = VALID_KINDS[kind_idx];
        let bytes = make_signed_envelope(&sk, kind, None, &payload)?;

        let dir_probe = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir probe failed: {err}")))?;
        let probe = ReplayGraph::open(dir_probe.path(), &[pin.clone()])
            .map_err(|err| TestCaseError::fail(format!("open probe failed: {err}")))?;
        let real_id = probe
            .put(&bytes, None)
            .map_err(|err| TestCaseError::fail(format!("probe put failed: {err}")))?
            .id;
        let wrong_id = flip_first_hex_nibble(&real_id)?;

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let graph = ReplayGraph::open(dir.path(), &[pin])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        prop_assert!(graph.put(&bytes, Some(&wrong_id)).is_err());
        prop_assert!(
            !graph
                .contains(&real_id)
                .map_err(|err| TestCaseError::fail(format!("contains failed: {err}")))?
        , "expected the asserted condition to hold");
        let empty = graph
            .page(None, true)
            .map_err(|err| TestCaseError::fail(format!("page failed: {err}")))?;
        prop_assert!(empty.is_empty());

        let stored = graph
            .put(&bytes, Some(&real_id))
            .map_err(|err| TestCaseError::fail(format!("put(expected=real_id) failed: {err}")))?;
        prop_assert_eq!(stored.id, real_id.clone());
        prop_assert_eq!(stored.trust, Trust::Pinned);
        prop_assert_eq!(stored.size, bytes.len());
        prop_assert!(
            graph
                .contains(&real_id)
                .map_err(|err| TestCaseError::fail(format!("contains after put failed: {err}")))?
        , "expected the asserted condition to hold");
    }

    #[test]
    fn prop_non_canonical_json_duplicate_keys_and_invalid_base64_rejected(
        kind_idx in 0usize..4,
        payload in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let kind = VALID_KINDS[kind_idx];
        let payload_b64 = STANDARD.encode(&payload);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let graph = ReplayGraph::open(dir.path(), &[])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        // 1. Non-canonical whitespace in JSON.
        let non_canonical = format!(
            "{{\"schema\": \"id.replay.public/v1\",\"namespace\":\"public/replays\",\"kind\":\"{kind}\",\"previous\":null,\"issuer\":null,\"payload\":\"{payload_b64}\",\"signature\":null}}"
        );
        prop_assert!(graph.put(non_canonical.as_bytes(), None).is_err());

        // 2. Duplicate JSON key.
        let dup_key = format!(
            "{{\"schema\":\"id.replay.public/v1\",\"schema\":\"id.replay.public/v1\",\"namespace\":\"public/replays\",\"kind\":\"{kind}\",\"previous\":null,\"issuer\":null,\"payload\":\"{payload_b64}\",\"signature\":null}}"
        );
        prop_assert!(graph.put(dup_key.as_bytes(), None).is_err());

        // 3. Invalid base64 payload.
        let bad_b64 = make_raw_envelope(kind, None, None, "!!!not-base64!!!".to_owned(), None)?;
        prop_assert!(graph.put(&bad_b64, None).is_err());

        let stored = graph
            .page(None, true)
            .map_err(|err| TestCaseError::fail(format!("page failed: {err}")))?;
        prop_assert!(stored.is_empty());
    }

    #[test]
    fn prop_partial_signing_material_classifies_as_invalid_and_quarantines(
        seed in any::<[u8; 32]>(),
        sig_seed in any::<[u8; 32]>(),
        kind_idx in 0usize..4,
        payload in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pin = issuer_hex(&sk);
        let kind = VALID_KINDS[kind_idx];
        let payload_b64 = STANDARD.encode(&payload);
        let dummy_sig = hex::encode(sk.sign(&sig_seed).to_bytes());

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let graph = ReplayGraph::open(dir.path(), &[pin.clone()])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let issuer_only = make_raw_envelope(kind, None, Some(pin), payload_b64.clone(), None)?;
        let sig_only = make_raw_envelope(kind, None, None, payload_b64, Some(dummy_sig))?;

        let ev_issuer_only = graph
            .put(&issuer_only, None)
            .map_err(|err| TestCaseError::fail(format!("put(issuer_only) failed: {err}")))?;
        let ev_sig_only = graph
            .put(&sig_only, None)
            .map_err(|err| TestCaseError::fail(format!("put(sig_only) failed: {err}")))?;

        prop_assert_eq!(ev_issuer_only.trust, Trust::Invalid);
        prop_assert_eq!(ev_sig_only.trust, Trust::Invalid);

        // Quarantined by default: hidden from default get, predecessor, and pinned page.
        prop_assert!(graph.get(&ev_issuer_only.id, false).is_err());
        prop_assert!(graph.get(&ev_sig_only.id, false).is_err());
        prop_assert!(graph.predecessor(&ev_issuer_only.id).is_err());
        prop_assert!(graph.predecessor(&ev_sig_only.id).is_err());

        let pinned = graph
            .page(None, false)
            .map_err(|err| TestCaseError::fail(format!("page(false) failed: {err}")))?;
        prop_assert!(pinned.is_empty());

        let all = graph
            .page(None, true)
            .map_err(|err| TestCaseError::fail(format!("page(true) failed: {err}")))?;
        prop_assert_eq!(all.len(), 2);
    }

    #[test]
    fn prop_predecessor_chain_roundtrip_and_malformed_previous_rejection(
        pinned_seed in any::<[u8; 32]>(),
        unpinned_seed in any::<[u8; 32]>(),
        payload_0 in prop::collection::vec(any::<u8>(), 0..=32),
        payload_1 in prop::collection::vec(any::<u8>(), 0..=32),
        payload_2 in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(pinned_seed != unpinned_seed);
        let pinned_sk = SigningKey::from_bytes(&pinned_seed);
        let unpinned_sk = SigningKey::from_bytes(&unpinned_seed);
        let pin = issuer_hex(&pinned_sk);

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;

        let (id0, id1, id2, edge_before) = {
            let graph = ReplayGraph::open(dir.path(), &[pin.clone()])
                .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

            let b0 = make_signed_envelope(&pinned_sk, "run", None, &payload_0)?;
            let ev0 = graph
                .put(&b0, None)
                .map_err(|err| TestCaseError::fail(format!("put(0) failed: {err}")))?;
            prop_assert!(
                graph
                    .predecessor(&ev0.id)
                    .map_err(|err| TestCaseError::fail(format!("predecessor(0) failed: {err}")))?
                    .is_none()
            , "expected the asserted condition to hold");

            // Malformed previous IDs must be rejected on put.
            let bad_prev = make_signed_envelope(
                &pinned_sk,
                "receipt",
                Some("not-a-valid-hex-id".to_owned()),
                &payload_1,
            )?;
            prop_assert!(graph.put(&bad_prev, None).is_err());

            let b1 = make_signed_envelope(&pinned_sk, "receipt", Some(ev0.id.clone()), &payload_1)?;
            let ev1 = graph
                .put(&b1, None)
                .map_err(|err| TestCaseError::fail(format!("put(1) failed: {err}")))?;
            let Some(edge) = graph
                .predecessor(&ev1.id)
                .map_err(|err| TestCaseError::fail(format!("predecessor(1) failed: {err}")))?
            else {
                return Err(TestCaseError::fail("expected predecessor edge for pinned child"));
            };

            let b2 = make_signed_envelope(&unpinned_sk, "artifact", Some(ev1.id.clone()), &payload_2)?;
            let ev2 = graph
                .put(&b2, None)
                .map_err(|err| TestCaseError::fail(format!("put(2) failed: {err}")))?;
            prop_assert_eq!(ev2.trust, Trust::Unpinned);
            // predecessor() enforces Pinned visibility.
            prop_assert!(graph.predecessor(&ev2.id).is_err());

            (ev0.id, ev1.id, ev2.id, edge)
        };

        let reopened = ReplayGraph::open(dir.path(), &[pin])
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert!(
            reopened
                .predecessor(&id0)
                .map_err(|err| TestCaseError::fail(format!("reopen pred(0) failed: {err}")))?
                .is_none()
        , "expected the asserted condition to hold");
        let Some(edge_after) = reopened
            .predecessor(&id1)
            .map_err(|err| TestCaseError::fail(format!("reopen pred(1) failed: {err}")))?
        else {
            return Err(TestCaseError::fail("missing predecessor edge after reopen"));
        };
        prop_assert_eq!(edge_after, edge_before);
        prop_assert!(reopened.predecessor(&id2).is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn prop_page_cursor_walks_exact_sorted_set_across_page_boundaries(
        seed in any::<[u8; 32]>(),
        extra_pinned in 1usize..=5usize,
        unsigned_count in 1usize..=3usize,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pin = issuer_hex(&sk);
        let total_pinned = PAGE + extra_pinned;

        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let graph = ReplayGraph::open(dir.path(), &[pin])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let mut expected_pinned = BTreeSet::new();
        let mut expected_all = BTreeSet::new();

        for idx in 0..total_pinned {
            let payload = format!("pinned-entry-{idx}");
            let bytes = make_signed_envelope(&sk, "run", None, payload.as_bytes())?;
            let ev = graph
                .put(&bytes, None)
                .map_err(|err| TestCaseError::fail(format!("put pinned {idx} failed: {err}")))?;
            expected_pinned.insert(ev.id.clone());
            expected_all.insert(ev.id);
        }

        for idx in 0..unsigned_count {
            let payload = STANDARD.encode(format!("unsigned-entry-{idx}").as_bytes());
            let bytes = make_raw_envelope("artifact", None, None, payload, None)?;
            let ev = graph
                .put(&bytes, None)
                .map_err(|err| TestCaseError::fail(format!("put unsigned {idx} failed: {err}")))?;
            expected_all.insert(ev.id);
        }

        // Invalid cursors must be rejected.
        prop_assert!(graph.page(Some("short-cursor"), true).is_err());
        prop_assert!(graph.page(Some(&"A".repeat(64)), false).is_err());

        // Walk pinned-only pages across the PAGE boundary.
        let mut seen_pinned = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let batch = graph
                .page(cursor.as_deref(), false)
                .map_err(|err| TestCaseError::fail(format!("page(false) failed: {err}")))?;
            prop_assert!(batch.len() <= PAGE);
            if batch.is_empty() {
                break;
            }
            cursor = batch.last().cloned();
            seen_pinned.extend(batch);
        }
        prop_assert_eq!(seen_pinned.len(), expected_pinned.len());
        let expected_pinned_vec: Vec<String> = expected_pinned.into_iter().collect();
        prop_assert_eq!(seen_pinned, expected_pinned_vec);

        // Walk all-entries pages across the PAGE boundary.
        let mut seen_all = Vec::new();
        let mut cursor_all: Option<String> = None;
        loop {
            let batch = graph
                .page(cursor_all.as_deref(), true)
                .map_err(|err| TestCaseError::fail(format!("page(true) failed: {err}")))?;
            prop_assert!(batch.len() <= PAGE);
            if batch.is_empty() {
                break;
            }
            cursor_all = batch.last().cloned();
            seen_all.extend(batch);
        }
        prop_assert_eq!(seen_all.len(), expected_all.len());
        let expected_all_vec: Vec<String> = expected_all.into_iter().collect();
        prop_assert_eq!(seen_all, expected_all_vec);
    }
}
