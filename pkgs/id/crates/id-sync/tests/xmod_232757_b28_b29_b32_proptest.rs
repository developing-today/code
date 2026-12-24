//! Cross-module property-based tests for `id-sync` federation slices
//! B28 (`b28_takeover_response`), B29 (`b29_receipt_contradiction`), and
//! B32 (`b32_ingest_gate`).
//!
//! Run `20261222-232757` (Rank 1 seeded slice).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, ContradictionCase, ContradictionCounter, InsufficientReason,
    RecipientSet, Verdict, evaluate_commitments, finding_statement, sign_commitment,
    verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_commitment_body(
    transfer_id: [u8; 32],
    payload_digest: [u8; 32],
    recipients: RecipientSet,
    scope: &str,
    policy_digest: [u8; 32],
    authorization: [u8; 32],
    valid_from: u64,
    valid_until: u64,
    retention_expires: u64,
    signer: &str,
    signer_key: [u8; 32],
) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest,
        recipients,
        scope: scope.to_owned(),
        policy_digest,
        authorization,
        issued_at: valid_from,
        valid_from,
        valid_until,
        retention_policy: [0x11; 32],
        retention_expires,
        signer: signer.to_owned(),
        signer_key,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// B28: `ServerTakeover` and `Undetermined` both disable the server peer,
    /// partition admitted records cleanly into `Prior` (`< suspected_from`) and
    /// `Suspect` (`>= suspected_from`) windows, and refuse subsequent admissions.
    #[test]
    fn prop_b28_takeover_and_undetermined_partition_windows_and_refuse_future(
        key_bytes in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        enroll_at in 1u64..100,
        prior_delta in 0u64..50,
        suspect_gap in 1u64..50,
        detect_gap in 0u64..50,
        undetermined in any::<bool>(),
    ) {
        let prior_at = enroll_at + prior_delta;
        let suspected_from = prior_at + suspect_gap;
        let suspect_at = suspected_from;
        let detected_at = suspect_at + detect_gap;

        let mut responder = TakeoverResponder::new();
        prop_assert!(responder.enroll_server("srv-alpha", key_bytes, enroll_at).is_ok());
        prop_assert!(
            responder
                .admit("rec-prior", obj_prior, key_bytes, "srv-alpha", prior_at, None, b"p".to_vec())
                .is_ok()
        );
        prop_assert!(
            responder
                .admit("rec-suspect", obj_suspect, key_bytes, "srv-alpha", suspect_at, None, b"s".to_vec())
                .is_ok()
        );

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let decl = Declaration {
            incident_id: "inc-1".to_owned(),
            server: "srv-alpha".to_owned(),
            kind,
            suspected_from,
        };
        let blast = match responder.declare(decl, detected_at) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("declare failed: {err:?}"))),
        };

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(!blast.in_window(Window::Prior).contains("rec-suspect"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(!blast.in_window(Window::Suspect).contains("rec-prior"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));

        prop_assert!(responder.decision(&key_bytes, "srv-alpha", detected_at).is_err());
        let after = responder.admit(
            "rec-after",
            obj_suspect,
            key_bytes,
            "srv-alpha",
            detected_at + 1,
            None,
            b"a".to_vec(),
        );
        prop_assert!(matches!(after, Err(TakeoverError::Refused(_))));
    }

    /// B28: `KeyCompromise` revokes only the named leaked key(s), leaves the
    /// peer enabled, and allows a rotated replacement key to continue admitting.
    #[test]
    fn prop_b28_key_compromise_revokes_leaked_key_preserves_rotated_key(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        enroll_at in 1u64..100,
        rotate_gap in 1u64..50,
        detect_gap in 1u64..50,
    ) {
        prop_assume!(key_a != key_b);
        let rotate_at = enroll_at + rotate_gap;
        let detected_at = rotate_at + detect_gap;

        let mut responder = TakeoverResponder::new();
        prop_assert!(responder.enroll_server("srv-beta", key_a, enroll_at).is_ok());
        prop_assert!(responder.rotate("srv-beta", key_b, rotate_at, 10).is_ok());

        let mut leaked = BTreeSet::new();
        leaked.insert(key_a);
        let decl = Declaration {
            incident_id: "inc-kc".to_owned(),
            server: "srv-beta".to_owned(),
            kind: IncidentKind::KeyCompromise { keys: leaked },
            suspected_from: rotate_at,
        };
        let blast = match responder.declare(decl, detected_at) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("declare failed: {err:?}"))),
        };
        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(
            responder.decision(&key_a, "srv-beta", detected_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(responder.decision(&key_b, "srv-beta", detected_at), Ok(()));
    }

    /// B28: `suspected_from > detected_at` and empty `KeyCompromise` key sets
    /// fail closed with `SuspicionAfterDetection` and `NoKeys`.
    #[test]
    fn prop_b28_rejects_future_suspicion_and_empty_key_compromise(
        key_bytes in any::<[u8; 32]>(),
        now in 10u64..1_000,
        ahead in 1u64..500,
    ) {
        let mut responder = TakeoverResponder::new();
        prop_assert!(responder.enroll_server("srv-gamma", key_bytes, 1).is_ok());

        let bad_time = Declaration {
            incident_id: "inc-future".to_owned(),
            server: "srv-gamma".to_owned(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: now + ahead,
        };
        prop_assert_eq!(
            responder.declare(bad_time, now),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        let empty_keys = Declaration {
            incident_id: "inc-empty".to_owned(),
            server: "srv-gamma".to_owned(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::new(),
            },
            suspected_from: now,
        };
        prop_assert_eq!(responder.declare(empty_keys, now), Err(TakeoverError::NoKeys));
    }

    /// B29: `RecipientSet::Exact` canonical bytes and root are invariant under
    /// recipient ordering, and `verify_commitment` enforces validity bounds.
    #[test]
    fn prop_b29_recipient_order_invariance_and_validity_window(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        valid_from in 100u64..1_000,
        span in 1u64..500,
    ) {
        let sk = signing_key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let valid_until = valid_from + span;

        let body_a = make_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![r1, r2]),
            "scope/main",
            [0x22; 32],
            [0x33; 32],
            valid_from,
            valid_until,
            valid_until + 100,
            "peer-a",
            pk,
        );
        let body_b = make_commitment_body(
            transfer_id,
            payload_digest,
            RecipientSet::Exact(vec![r2, r1]),
            "scope/main",
            [0x22; 32],
            [0x33; 32],
            valid_from,
            valid_until,
            valid_until + 100,
            "peer-a",
            pk,
        );
        prop_assert_eq!(body_a.recipients.root(), body_b.recipients.root());
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-a", pk).is_ok());

        let signed = sign_commitment(&body_a, &sk);
        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert!(verify_commitment(&registry, &signed, valid_until).is_ok());
        prop_assert!(matches!(
            verify_commitment(&registry, &signed, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        ));
        prop_assert!(matches!(
            verify_commitment(&registry, &signed, valid_until + 1),
            Err(CommitmentError::Expired)
        ));
    }

    /// B29: Two verified commitments on the same transfer/scope/policy/auth
    /// with divergent payload digests yield `DivergentCommitments`, produce a
    /// bounded `finding_statement`, and are counted until `retention_expires`.
    #[test]
    fn prop_b29_divergent_commitments_and_retention_bounded_counter(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        recip in any::<[u8; 32]>(),
        valid_from in 100u64..1_000,
        span in 10u64..200,
    ) {
        prop_assume!(digest_a != digest_b);
        let sk = signing_key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let valid_until = valid_from + span;
        let retention_expires = valid_until + 50;

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("peer-c", pk).is_ok());

        let body_a = make_commitment_body(
            transfer_id,
            digest_a,
            RecipientSet::Exact(vec![recip]),
            "scope/fed",
            [0x44; 32],
            [0x55; 32],
            valid_from,
            valid_until,
            retention_expires,
            "peer-c",
            pk,
        );
        let body_b = make_commitment_body(
            transfer_id,
            digest_b,
            RecipientSet::Exact(vec![recip]),
            "scope/fed",
            [0x44; 32],
            [0x55; 32],
            valid_from,
            valid_until,
            retention_expires,
            "peer-c",
            pk,
        );

        let v1 = match verify_commitment(&registry, &sign_commitment(&body_a, &sk), valid_from) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("v1 failed: {err:?}"))),
        };
        let v2 = match verify_commitment(&registry, &sign_commitment(&body_b, &sk), valid_from) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("v2 failed: {err:?}"))),
        };

        let (verdict, finding) = evaluate_commitments(&v1, &v2);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        let Some(f) = finding else {
            return Err(TestCaseError::fail("expected Contradiction finding"));
        };
        prop_assert!(finding_statement(&f).is_ok());

        let mut counter = ContradictionCounter::new();
        counter.record(&f);
        prop_assert!(f.is_live(valid_from));
        prop_assert_eq!(counter.count_attributable("peer-c", valid_from), 1);
        prop_assert!(counter.meets_threshold("peer-c", 1, valid_from));
        prop_assert!(!f.is_live(retention_expires + 1));
        prop_assert_eq!(counter.count_attributable("peer-c", retention_expires + 1), 0);

        // Changing scope must yield InsufficientEvidence rather than a contradiction.
        let mut body_other_scope = body_b;
        body_other_scope.scope = "scope/other".to_owned();
        let v3 = match verify_commitment(
            &registry,
            &sign_commitment(&body_other_scope, &sk),
            valid_from,
        ) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("v3 failed: {err:?}"))),
        };
        let (verdict_scope, finding_scope) = evaluate_commitments(&v1, &v3);
        prop_assert!(matches!(
            verdict_scope,
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(_))
        ));
        prop_assert!(finding_scope.is_none());
    }

    /// B32: Every `IngressPath` (including `Local` and `Loopback`) enforces
    /// identical signature, freshness, scope, and cross-path replay rejection.
    #[test]
    fn prop_b32_uniform_gate_and_cross_path_replay_rejection(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1_000u64..10_000,
        path_idx in 0usize..5,
        replay_path_idx in 0usize..5,
    ) {
        let sk = signing_key_from_seed(signer_seed);
        let pk = sk.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("room/alpha".to_owned());

        let auth = SignerAuthorization {
            identity: "node-1".to_owned(),
            verifying_key: pk,
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);

        let env = sign_envelope(&sk, "node-1", "room/alpha", &payload, event_id, issued_at);
        let path = IngressPath::ALL[path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];

        // Unsigned envelope is always rejected on every path (never bypassed on Local/Loopback).
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // Stale and future-skew envelopes are always rejected.
        prop_assert_eq!(gate.admit(path, &env, issued_at + 61), Err(RejectReason::Stale));
        prop_assert_eq!(
            gate.admit(path, &env, issued_at - 11),
            Err(RejectReason::FutureSkew)
        );

        // Unauthorized scope is always rejected.
        let unauth_env = sign_envelope(&sk, "node-1", "room/other", &payload, event_id, issued_at);
        prop_assert!(matches!(
            gate.admit(path, &unauth_env, issued_at),
            Err(RejectReason::NotAuthorized { .. })
        ), "expected Err(NotAuthorized)");

        // First valid admission succeeds; re-submission on any path is rejected as Replay.
        let adm = match gate.admit(path, &env, issued_at) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("admit failed: {err:?}"))),
        };
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert_eq!(adm.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert_eq!(gate.admit(replay_path, &env, issued_at), Err(RejectReason::Replay));
    }
}
