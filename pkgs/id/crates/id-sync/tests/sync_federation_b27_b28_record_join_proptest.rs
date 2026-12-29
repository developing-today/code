//! Cross-module property-based tests for federation slices B27, B28,
//! `record_join`, and `record_store` canonical codecs.
//!
//! Covers:
//! - B27 `SignedEvent` wire round-trip, `ClaimLog` append/reply/subject-mismatch/
//!   statement-size checks, and zero-reputation-delta evidence invariants.
//! - B28 `TakeoverResponder` blast-radius `Prior`/`Suspect` window partitioning,
//!   immediate admission refusal, and hostile-lineage re-attestation blocking.
//! - `record_join` (`is_joined_record` / `check_join`) acceptance of valid signed
//!   `GraphRecord`s and deterministic refusal of event-id, object, signer, and
//!   non-envelope mismatches.
//! - `record_store` canonical codecs (`encode_envelope`/`decode_envelope`,
//!   `VersionRecord::encode`/`decode`, `encode_stored_report`/`decode_stored_report`)
//!   round-trip and truncation/trailing-byte rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b02_key_revocation::{HistoricalValidity, RevalidationEvidence};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, ReportStatus, StoredReport, VersionRef,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b32_ingest_gate::{IngressPath, sign_envelope};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b27_claim_log_roundtrip_reply_rules_and_zero_reputation_delta(
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 100u64..100_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let author_key = SigningKey::from_bytes(&[0x19; 32]);
        let subject_key = SigningKey::from_bytes(&[0x2A; 32]);

        let mut registry = BindingRegistry::new();
        registry
            .bind("server-x", author_key.verifying_key().to_bytes())
            .expect("bind author");
        registry
            .bind("server-y", subject_key.verifying_key().to_bytes())
            .expect("bind subject");

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "server-x".to_owned(),
            author_key: author_key.verifying_key().to_bytes(),
            subject: "server-y".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + 3600,
        };
        let signed_claim = sign_event(&claim_body, &author_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire), Ok(signed_claim.clone()));

        let mut trailing = claim_wire.clone();
        trailing.push(0xAA);
        prop_assert_eq!(SignedEvent::decode(&trailing), Err(ClaimError::Malformed));

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &claim_wire), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &claim_wire), Err(ClaimError::DuplicateId(claim_id)));

        let bad_subject_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-y".to_owned(),
            author_key: subject_key.verifying_key().to_bytes(),
            subject: "server-z".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: issued_at + 1,
            policy_digest,
            expires_at: issued_at + 3600,
        };
        let bad_reply_wire = sign_event(&bad_subject_reply, &subject_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &bad_reply_wire),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        let oversize_body = EventBody {
            statement: vec![0x42; MAX_STATEMENT_BYTES + 1],
            ..claim_body
        };
        let oversize_wire = sign_event(&oversize_body, &author_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &oversize_wire),
            Err(ClaimError::StatementTooLarge { .. })
        ), "expected Err(StatementTooLarge)");

        let good_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-y".to_owned(),
            author_key: subject_key.verifying_key().to_bytes(),
            subject: "server-y".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: issued_at + 2,
            policy_digest,
            expires_at: issued_at + 3600,
        };
        let good_reply_wire = sign_event(&good_reply, &subject_key).encode();
        prop_assert_eq!(log.append(&registry, &good_reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b28_takeover_and_undetermined_partition_blast_radius_and_block_attestation(
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        undetermined in any::<bool>(),
        suspected_from in 200u64..10_000,
        prior_delta in 1u64..100,
        suspect_delta in 0u64..100,
    ) {
        let key1 = SigningKey::from_bytes(&[0x31; 32]);
        let key2 = SigningKey::from_bytes(&[0x32; 32]);
        let vk1 = key1.verifying_key().to_bytes();
        let vk2 = key2.verifying_key().to_bytes();

        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-1", vk1, 10).expect("enroll");
        responder.rotate("srv-1", vk2, 50, 20).expect("rotate");

        let prior_at = suspected_from - prior_delta;
        let suspect_at = suspected_from + suspect_delta;
        let detected_at = suspect_at + 10;

        responder
            .admit("rec-prior", obj_prior, vk1, "srv-1", prior_at, Some(1), b"prior-bytes".to_vec())
            .expect("admit prior");
        responder
            .admit("rec-suspect", obj_suspect, vk2, "srv-1", suspect_at, Some(1), b"suspect-bytes".to_vec())
            .expect("admit suspect");

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };

        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .expect("declare succeeds");

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));
        prop_assert_eq!(
            responder.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert!(responder.decision(&vk2, "srv-1", detected_at).is_err());

        let sig = key2.sign(b"suspect-bytes").to_bytes();
        let reval = responder.revalidate(
            "rec-suspect",
            &RevalidationEvidence::Reattested {
                key: vk2,
                signature: sig,
            },
            detected_at + 1,
        );
        prop_assert_eq!(reval, Err(TakeoverError::AttestingKeyInHostileLineage));
    }

    #[test]
    fn record_join_accepts_signed_record_and_rejects_mismatches(
        graph_bytes in any::<[u8; 32]>(),
        key_seed in any::<[u8; 32]>(),
        alt_seed in any::<[u8; 32]>(),
        payload_text in "[a-z0-9_-]{1,32}",
    ) {
        prop_assume!(key_seed != alt_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let alt_key = SigningKey::from_bytes(&alt_seed);
        let vk = key.verifying_key().to_bytes();
        let alt_vk = alt_key.verifying_key().to_bytes();

        let record = GraphRecord::new(
            LogicalGraphId::new(graph_bytes),
            vec![Triple::new(
                Term::typed(1, b"urn:item:1".to_vec()),
                Term::typed(2, b"label".to_vec()),
                Term::typed(3, payload_text.into_bytes()),
            )],
        );
        let signed = record
            .sign("namespace/sync", "alice", &key)
            .expect("sign graph record");
        let bytes = signed
            .envelope
            .canonical_bytes()
            .expect("canonical envelope bytes");
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));

        let mut wrong_event = event_id;
        wrong_event[0] ^= 0xFF;
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph_bytes, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );

        let mut wrong_graph = graph_bytes;
        wrong_graph[0] ^= 0xFF;
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );

        prop_assert_eq!(
            check_join(&event_id, &alt_vk, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );

        let non_env = b"plain-not-an-envelope";
        let non_env_id = *blake3::hash(non_env).as_bytes();
        prop_assert!(is_joined_record(&non_env_id, non_env));
        prop_assert_eq!(
            check_join(&non_env_id, &vk, &graph_bytes, non_env),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }

    #[test]
    fn record_store_codecs_roundtrip_and_reject_corruption(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        issued_at in 1u64..100_000,
        admitted_at in 1u64..100_000,
        path_idx in 0usize..5,
        status_kind in 0u8..3,
    ) {
        let key = SigningKey::from_bytes(&[0x77; 32]);
        let path = IngressPath::ALL[path_idx];
        let env = sign_envelope(&key, "node-a", "scope-1", &payload, event_id, issued_at);

        let env_bytes = encode_envelope(&env);
        prop_assert_eq!(decode_envelope(&env_bytes).expect("envelope decodes"), env.clone());
        let mut trunc_env = env_bytes.clone();
        trunc_env.pop();
        prop_assert!(decode_envelope(&trunc_env).is_err());

        let version_rec = VersionRecord {
            envelope: env,
            path,
            source: "peer-remote".to_owned(),
            admitted_at,
        };
        let vr_bytes = version_rec.encode();
        prop_assert_eq!(VersionRecord::decode(&vr_bytes).expect("version decodes"), version_rec);
        let mut extra_vr = vr_bytes.clone();
        extra_vr.push(0x01);
        prop_assert!(VersionRecord::decode(&extra_vr).is_err());

        let status = match status_kind {
            0 => ReportStatus::Open,
            1 => ReportStatus::Resolved { by: event_id, at: admitted_at },
            _ => ReportStatus::Superseded { by: policy_digest },
        };
        let report = ConflictReport {
            object_id,
            versions: vec![VersionRef {
                event_id,
                object_id,
                parents: Vec::new(),
                resolves: None,
                signer: "node-a".to_owned(),
                verifying_key: key.verifying_key().to_bytes(),
                path,
                source: "peer-remote".to_owned(),
                scope: "scope-1".to_owned(),
                issued_at,
                body_digest: *blake3::hash(&payload).as_bytes(),
                body_len: payload.len() as u64,
            }],
            base: Vec::new(),
            scopes: vec!["scope-1".to_owned()],
            policy_digest,
            detected_at: admitted_at,
            expires_at: admitted_at.saturating_add(3600),
            supersedes: None,
        };
        let stored = StoredReport { report, status };
        let rep_bytes = encode_stored_report(&stored);
        prop_assert_eq!(
            decode_stored_report(&rep_bytes).expect("stored report decodes"),
            stored
        );
        let mut trunc_rep = rep_bytes.clone();
        trunc_rep.pop();
        prop_assert!(decode_stored_report(&trunc_rep).is_err());
    }
}
