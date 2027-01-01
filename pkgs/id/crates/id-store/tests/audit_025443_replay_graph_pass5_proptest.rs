//! Pass-5 property-based audit tests for `id_store::replay_graph`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-31T02:54:43Z, local=2026-12-30T20:54:43-06:00.
//! Refs #20785.

#![forbid(unsafe_code)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use id_store::replay_graph::{PAGE, ReplayGraph, Trust, check_id};
use proptest::prelude::*;
use serde::Serialize;

#[derive(Serialize)]
struct SignedMessage<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<&'a str>,
    issuer: &'a str,
    payload: &'a str,
}

#[derive(Serialize)]
struct CanonicalEnvelope<'a> {
    schema: &'a str,
    namespace: &'a str,
    kind: &'a str,
    previous: Option<&'a str>,
    issuer: Option<&'a str>,
    payload: &'a str,
    signature: Option<&'a str>,
}

fn build_signed_envelope(
    key: &SigningKey,
    kind: &str,
    previous: Option<&str>,
    raw_payload: &[u8],
) -> Result<(String, Vec<u8>), TestCaseError> {
    let issuer = hex::encode(key.verifying_key().to_bytes());
    let payload_b64 = STANDARD.encode(raw_payload);
    let msg = SignedMessage {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: &issuer,
        payload: &payload_b64,
    };
    let msg_bytes = serde_json::to_vec(&msg)
        .map_err(|err| TestCaseError::fail(format!("serialize msg failed: {err}")))?;
    let sig_hex = hex::encode(key.sign(&msg_bytes).to_bytes());
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous,
        issuer: Some(&issuer),
        payload: &payload_b64,
        signature: Some(&sig_hex),
    };
    let bytes = serde_json::to_vec(&env)
        .map_err(|err| TestCaseError::fail(format!("serialize env failed: {err}")))?;
    Ok((issuer, bytes))
}

fn build_unsigned_envelope(kind: &str, raw_payload: &[u8]) -> Result<Vec<u8>, TestCaseError> {
    let payload_b64 = STANDARD.encode(raw_payload);
    let env = CanonicalEnvelope {
        schema: "id.replay.public/v1",
        namespace: "public/replays",
        kind,
        previous: None,
        issuer: None,
        payload: &payload_b64,
        signature: None,
    };
    serde_json::to_vec(&env)
        .map_err(|err| TestCaseError::fail(format!("serialize unsigned env failed: {err}")))
}

fn arb_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("run"),
        Just("receipt"),
        Just("artifact"),
        Just("encrypted"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_check_id_accepts_lowercase_64_hex_and_rejects_uppercase_or_wrong_len(
        digest in any::<[u8; 32]>(),
        bad_len in prop_oneof![0usize..63usize, 65usize..96usize],
    ) {
        let lower = hex::encode(digest);
        prop_assert!(check_id(&lower).is_ok());

        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(check_id(&upper).is_err());
        }

        let wrong_len = "a".repeat(bad_len);
        prop_assert!(check_id(&wrong_len).is_err());
    }

    #[test]
    fn prop_pinned_envelope_put_get_reopen_and_predecessor_chain(
        seed in any::<[u8; 32]>(),
        kind1 in arb_kind(),
        kind2 in arb_kind(),
        payload1 in proptest::collection::vec(any::<u8>(), 0..=128),
        payload2 in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let key = SigningKey::from_bytes(&seed);
        let (issuer, bytes1) = build_signed_envelope(&key, kind1, None, &payload1)?;

        let graph = ReplayGraph::open(dir.path(), &[issuer.clone()])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        let ev1 = graph
            .put(&bytes1, None)
            .map_err(|err| TestCaseError::fail(format!("put1 failed: {err}")))?;
        prop_assert_eq!(ev1.trust, Trust::Pinned);
        prop_assert_eq!(ev1.size, bytes1.len());
        let contains_ev1 = graph
            .contains(&ev1.id)
            .map_err(|err| TestCaseError::fail(format!("contains failed: {err}")))?;
        prop_assert!(contains_ev1);

        // Idempotent duplicate put with matching expected ID succeeds.
        let ev1_dup = graph
            .put(&bytes1, Some(&ev1.id))
            .map_err(|err| TestCaseError::fail(format!("dup put failed: {err}")))?;
        prop_assert_eq!(ev1_dup.id.as_str(), ev1.id.as_str());

        let (_, bytes2) = build_signed_envelope(&key, kind2, Some(&ev1.id), &payload2)?;
        let ev2 = graph
            .put(&bytes2, None)
            .map_err(|err| TestCaseError::fail(format!("put2 failed: {err}")))?;
        prop_assert_eq!(ev2.trust, Trust::Pinned);

        let pred = graph
            .predecessor(&ev2.id)
            .map_err(|err| TestCaseError::fail(format!("predecessor failed: {err}")))?;
        prop_assert!(pred.is_some());

        let (fetched_ev, fetched_bytes) = graph
            .get(&ev2.id, false)
            .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
        prop_assert_eq!(fetched_ev.trust, Trust::Pinned);
        prop_assert_eq!(fetched_bytes, bytes2);

        drop(graph);

        // Reopening without the pin reclassifies the stored bytes as Unpinned.
        let unpinned_graph = ReplayGraph::open(dir.path(), &[])
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        prop_assert!(unpinned_graph.get(&ev1.id, false).is_err());
        let (re_ev, _) = unpinned_graph
            .get(&ev1.id, true)
            .map_err(|err| TestCaseError::fail(format!("get untrusted failed: {err}")))?;
        prop_assert_eq!(re_ev.trust, Trust::Unpinned);
    }

    #[test]
    fn prop_unsigned_and_non_canonical_envelopes_follow_quarantine_and_rejection_rules(
        kind in arb_kind(),
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let graph = ReplayGraph::open(dir.path(), &[])
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;

        let unsigned_bytes = build_unsigned_envelope(kind, &payload)?;
        let ev = graph
            .put(&unsigned_bytes, None)
            .map_err(|err| TestCaseError::fail(format!("unsigned put failed: {err}")))?;
        prop_assert_eq!(ev.trust, Trust::Unsigned);
        prop_assert!(graph.get(&ev.id, false).is_err());
        prop_assert!(graph.get(&ev.id, true).is_ok());

        let visible_page = graph
            .page(None, false)
            .map_err(|err| TestCaseError::fail(format!("page visible failed: {err}")))?;
        prop_assert!(visible_page.is_empty());

        let all_page = graph
            .page(None, true)
            .map_err(|err| TestCaseError::fail(format!("page all failed: {err}")))?;
        prop_assert_eq!(all_page.len(), 1);
        prop_assert!(all_page.len() <= PAGE);
        prop_assert_eq!(all_page[0].as_str(), ev.id.as_str());

        // Trailing whitespace makes JSON non-canonical and must be rejected.
        let mut padded = unsigned_bytes;
        padded.push(b' ');
        prop_assert!(graph.put(&padded, None).is_err());
    }
}
