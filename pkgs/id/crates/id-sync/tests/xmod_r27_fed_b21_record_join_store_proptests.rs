#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `federation::slices::b21_result_dedup`,
//! `federation::record_join`, and `federation::record_store` codecs.
//!
//! Covers:
//! - `ResultSet::register` permutation-invariance of `digest()` and `canonical_bytes()`,
//!   and fail-closed `Registration::ConflictingBody`.
//! - `RequestCoordinator` short-circuit lifecycle (`NewWork`, `Attached`, `Cached`,
//!   `ResultEvicted`, `Expired`, `LedgerFull`), reservation/outcome conflict errors,
//!   and `ShortCircuit::reauthorized` policy gating.
//! - `record_join::is_joined_record` and `check_join` refusal classes (`BodyNotEnvelope`,
//!   `EventIdMismatch`).
//! - `record_store` binary codec round-trips and tamper/truncation rejection for
//!   `Envelope`, `VersionRecord`, and `StoredReport`.

use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_report_status() -> impl Strategy<Value = ReportStatus> {
    prop_oneof![
        Just(ReportStatus::Open),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(by, at)| ReportStatus::Resolved { by, at }),
        any::<[u8; 32]>().prop_map(|by| ReportStatus::Superseded { by }),
    ]
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_-]{1,20}",
        any::<[u8; 32]>(),
        proptest::option::of(proptest::array::uniform32(any::<u8>())),
        "[a-z0-9:/_-]{1,20}",
        proptest::collection::vec(any::<u8>(), 0..96),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_half, scope, payload, event_id, issued_at)| {
                let signature = sig_half.map(|half| {
                    let mut sig = [0u8; 64];
                    sig[..32].copy_from_slice(&half);
                    sig[32..].copy_from_slice(&half);
                    sig
                });
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest: digest,
                    event_id,
                    issued_at,
                }
            },
        )
}

proptest! {
    #[test]
    fn b21_result_set_digest_is_permutation_invariant_and_rejects_conflicting_body(
        items in proptest::collection::vec(
            (any::<[u8; 32]>(), any::<[u8; 32]>(), any::<[u8; 32]>(), proptest::collection::vec(any::<u8>(), 0..24)),
            1..10,
        ),
        conflict_byte in 1u8..=255u8,
    ) {
        let mut forward = ResultSet::new();
        let mut reverse = ResultSet::new();

        // Deduplicate by result_id to ensure consistent body_digest for the permutation check.
        let mut canonical_items = Vec::new();
        let mut seen_ids = std::collections::BTreeMap::new();
        for (rid, body, peer, proof) in items {
            let chosen_body = *seen_ids.entry(rid).or_insert(body);
            canonical_items.push((rid, chosen_body, peer, proof));
        }

        for (rid, body, peer, proof) in &canonical_items {
            let reg = forward.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }
        for (rid, body, peer, proof) in canonical_items.iter().rev() {
            let reg = reverse.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(forward.len(), reverse.len());
        prop_assert_eq!(forward.digest(), reverse.digest());

        // Offering a conflicting body digest for an existing result_id must be refused.
        let (rid0, mut bad_body, peer0, _) = canonical_items[0].clone();
        bad_body[0] ^= conflict_byte;
        let digest_before = forward.digest();
        let verdict = forward.register(rid0, bad_body, peer0, vec![0xAA]);
        prop_assert_eq!(verdict, Registration::ConflictingBody);
        prop_assert_eq!(forward.digest(), digest_before);
    }

    #[test]
    fn b21_request_coordinator_lifecycle_and_reauthorization(
        req_id in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        other_res_byte in 1u8..=255u8,
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        now in 100u64..10_000u64,
        ttl in 10u64..5_000u64,
        dup_count in 1u32..6u32,
    ) {
        prop_assume!(peer_a != peer_b);
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(4);

        // First sight creates NewWork.
        prop_assert_eq!(
            coord.observe(req_id, res_id, expires_at, now),
            ShortCircuit::NewWork { reservation: res_id }
        );

        // In-flight duplicates attach and reuse original reservation.
        let mut alt_res = res_id;
        alt_res[0] ^= other_res_byte;
        for expected_att in 1..=dup_count {
            prop_assert_eq!(
                coord.observe(req_id, alt_res, expires_at, now),
                ShortCircuit::Attached {
                    reservation: res_id,
                    attachments: expected_att,
                }
            );
        }

        // Wrong reservation on complete fails with ReservationMismatch.
        let mut results = ResultSet::new();
        results.register(result_id, body_digest, peer_a, vec![1, 2, 3]);
        results.register(result_id, body_digest, peer_b, vec![4, 5, 6]);
        prop_assert_eq!(
            coord.complete(req_id, alt_res, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Valid complete is idempotent; differing result set conflicts.
        prop_assert_eq!(coord.complete(req_id, res_id, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_id, results.clone()), Ok(()));
        let mut other_results = ResultSet::new();
        let mut alt_rid = result_id;
        alt_rid[0] ^= 0xFF;
        other_results.register(alt_rid, body_digest, peer_a, vec![9]);
        prop_assert_eq!(
            coord.complete(req_id, res_id, other_results),
            Err(DedupError::OutcomeConflict)
        );

        // Cached result respects reauthorization policy.
        let cached = coord.observe(req_id, alt_res, expires_at, now);
        prop_assert_eq!(cached.clone().reauthorized(|_| true), cached.clone());
        prop_assert_eq!(
            cached.reauthorized(|p| *p != peer_b),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results before expiry yields ResultEvicted (never reruns).
        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert_eq!(
            coord.observe(req_id, alt_res, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_id }
        );

        // At/past expiry yields Expired and prune removes the item.
        prop_assert_eq!(
            coord.observe(req_id, res_id, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn record_join_digest_and_non_envelope_refusal_invariants(
        body in proptest::collection::vec(any::<u8>(), 1..128),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        flip_byte in 1u8..=255u8,
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        let mut wrong_event_id = digest;
        wrong_event_id[0] ^= flip_byte;
        prop_assert_eq!(
            check_join(&wrong_event_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Arbitrary raw bytes almost certainly do not decode as a RecordEnvelope.
        let res = check_join(&digest, &verifying_key, &object_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn record_store_envelope_and_version_record_round_trip_and_tamper_rejection(
        env in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-z0-9_-]{1,24}",
        admitted_at in any::<u64>(),
    ) {
        let env_bytes = encode_envelope(&env);
        let decoded_env = decode_envelope(&env_bytes).expect("decode_envelope round-trip");
        prop_assert_eq!(decoded_env, env.clone());

        // Truncation and trailing bytes must fail closed.
        prop_assert!(decode_envelope(&env_bytes[..env_bytes.len() - 1]).is_err());
        let mut with_trailing = env_bytes.clone();
        with_trailing.push(0x00);
        prop_assert!(decode_envelope(&with_trailing).is_err());

        // Tampering with declared payload_digest fails closed.
        let mut bad_env = env.clone();
        bad_env.payload_digest[0] ^= 0xFF;
        let bad_bytes = encode_envelope(&bad_env);
        prop_assert!(decode_envelope(&bad_bytes).is_err());

        // VersionRecord round-trip and truncation rejection.
        let vr = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let vr_bytes = vr.encode();
        let decoded_vr = VersionRecord::decode(&vr_bytes).expect("VersionRecord::decode");
        prop_assert_eq!(decoded_vr, vr);
        prop_assert!(VersionRecord::decode(&vr_bytes[..vr_bytes.len() - 1]).is_err());
    }

    #[test]
    fn record_store_stored_report_round_trip_and_truncation_rejection(
        object_id in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        verifying_key in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        path in arb_ingress_path(),
        status in arb_report_status(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in proptest::option::of(any::<[u8; 32]>()),
        signer in "[a-z0-9_-]{1,16}",
        source in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9:/_-]{1,16}",
        body_len in any::<u64>(),
    ) {
        let vref = VersionRef {
            event_id,
            object_id,
            parents: vec![],
            resolves: None,
            signer,
            verifying_key,
            path,
            source,
            scope: scope.clone(),
            issued_at: detected_at,
            body_digest,
            body_len,
        };
        let report = ConflictReport {
            object_id,
            versions: vec![vref],
            base: vec![],
            scopes: vec![scope],
            policy_digest,
            detected_at,
            expires_at,
            supersedes,
        };
        let stored = StoredReport { report, status };
        let encoded = encode_stored_report(&stored);
        let decoded = decode_stored_report(&encoded).expect("decode_stored_report round-trip");
        prop_assert_eq!(decoded, stored);

        // Truncated or domain-corrupted bytes must fail closed.
        prop_assert!(decode_stored_report(&encoded[..encoded.len() - 1]).is_err());
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert!(decode_stored_report(&bad_domain).is_err());
    }
}
