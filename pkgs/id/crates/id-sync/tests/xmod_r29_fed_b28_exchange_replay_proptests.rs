//! Property-based tests for `b28_takeover_response`, `exchange_net`, and `replay` (Run 29).

use std::collections::BTreeSet;

use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, Hello, HelloReply, WireEnvelope, WireError, WireExclusion, WireJoinRefusal,
    WireOffer, WireOutcome, WireRejectReason, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use id_sync::replay::{ALPN as REPLAY_ALPN, MAX_BYTES, PAGE, Progress, check_id};
use proptest::prelude::*;

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z]{1,12}", "[a-z]{1,12}").prop_map(|(claimed, bound_to)| {
            RejectReason::SignerMismatch { claimed, bound_to }
        }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9._-]{1,16}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        Just(JoinRefusal::BodyNotEnvelope),
        Just(JoinRefusal::BodyNotValidRecord),
        Just(JoinRefusal::EventIdMismatch),
        Just(JoinRefusal::ObjectMismatch),
        Just(JoinRefusal::SignerMismatch),
    ]
}

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

fn arb_ingest_outcome() -> impl Strategy<Value = IngestOutcome> {
    prop_oneof![
        Just(IngestOutcome::Applied),
        any::<[u8; 32]>().prop_map(IngestOutcome::Conflict),
        any::<[u8; 32]>().prop_map(IngestOutcome::Resolved),
        Just(IngestOutcome::Held),
    ]
}

fn arb_ingest_error() -> impl Strategy<Value = IngestError> {
    prop_oneof![
        arb_reject_reason().prop_map(IngestError::Rejected),
        arb_join_refusal().prop_map(IngestError::JoinRefused),
        Just(IngestError::MalformedVersion),
        any::<[u8; 32]>().prop_map(IngestError::ForeignParent),
        any::<[u8; 32]>().prop_map(|key| IngestError::ResolutionRequired { key }),
        any::<[u8; 32]>().prop_map(|named| IngestError::NotAResolution { named }),
        Just(IngestError::RedundantParents),
    ]
}

proptest! {
    #[test]
    fn b28_cause_hostility_and_validation_errors(
        server in "[a-z0-9-]{3,16}",
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        enroll_at in 1u64..1000,
        detect_at in 1000u64..2000
    ) {
        prop_assume!(key != other_key);
        prop_assert!(!Cause::KeyCompromise.server_hostile());
        prop_assert!(Cause::ServerTakeover.server_hostile());
        prop_assert!(Cause::Indeterminate.server_hostile());

        let mut responder = TakeoverResponder::new();
        responder.enroll_server(&server, key, enroll_at).expect("enroll");
        prop_assert_eq!(
            responder.enroll_server(&server, other_key, enroll_at + 1),
            Err(TakeoverError::DuplicateServer(server.clone()))
        );

        // Suspicion after detection must fail.
        let future_decl = Declaration {
            incident_id: "inc-future".to_owned(),
            server: server.clone(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: detect_at + 1,
        };
        prop_assert_eq!(
            responder.declare(future_decl, detect_at),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        // Empty KeyCompromise key set must fail.
        let empty_decl = Declaration {
            incident_id: "inc-empty".to_owned(),
            server: server.clone(),
            kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
            suspected_from: enroll_at,
        };
        prop_assert_eq!(responder.declare(empty_decl, detect_at), Err(TakeoverError::NoKeys));

        // Key outside lineage must fail.
        let foreign_decl = Declaration {
            incident_id: "inc-foreign".to_owned(),
            server: server.clone(),
            kind: IncidentKind::KeyCompromise {
                keys: BTreeSet::from([other_key]),
            },
            suspected_from: enroll_at,
        };
        prop_assert_eq!(
            responder.declare(foreign_decl, detect_at),
            Err(TakeoverError::KeyNotInLineage(other_key))
        );
    }

    #[test]
    fn b28_takeover_partitions_prior_and_suspect_windows_and_blocks_future_admissions(
        server in "[a-z0-9-]{3,16}",
        key in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        suspected_from in 100u64..1000,
        delta_before in 1u64..99,
        delta_after in 0u64..500,
        undetermined in any::<bool>()
    ) {
        let mut responder = TakeoverResponder::new();
        responder.enroll_server(&server, key, 1).expect("enroll");

        let t_prior = suspected_from - delta_before;
        let t_suspect = suspected_from + delta_after;
        let detect_at = t_suspect + 10;

        responder
            .admit("rec-prior", obj_prior, key, &server, t_prior, None, b"p".to_vec())
            .expect("admit prior");
        responder
            .admit("rec-suspect", obj_suspect, key, &server, t_suspect, None, b"s".to_vec())
            .expect("admit suspect");

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: server.clone(),
                    kind,
                    suspected_from,
                },
                detect_at,
            )
            .expect("declare takeover");

        prop_assert!(blast.cause.server_hostile());
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));

        // Subsequent admission from the compromised server/key must be refused.
        let later = responder.admit(
            "rec-after",
            obj_suspect,
            key,
            &server,
            detect_at + 1,
            None,
            b"x".to_vec(),
        );
        prop_assert!(matches!(later, Err(TakeoverError::Refused(_))));
    }

    #[test]
    fn exchange_net_wire_outcome_and_error_roundtrip(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error()
    ) {
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome.clone());
        let wire_ok = to_wire_outcome(&ok_res);
        let json_ok = serde_json::to_string(&wire_ok).expect("serialize wire ok");
        let back_ok: Result<WireOutcome, WireError> =
            serde_json::from_str(&json_ok).expect("deserialize wire ok");
        prop_assert_eq!(from_wire_outcome(back_ok), ok_res);

        let err_res: Result<IngestOutcome, IngestError> = Err(error.clone());
        let wire_err = to_wire_outcome(&err_res);
        let json_err = serde_json::to_string(&wire_err).expect("serialize wire err");
        let back_err: Result<WireOutcome, WireError> =
            serde_json::from_str(&json_err).expect("deserialize wire err");
        prop_assert_eq!(from_wire_outcome(back_err), err_res);

        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
    }

    #[test]
    fn exchange_net_wire_offer_envelope_and_hello_roundtrip(
        signer in "[a-z0-9-]{1,16}",
        scope in "[a-z0-9./-]{1,16}",
        verifying_key in any::<[u8; 32]>(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        has_sig in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 0..32),
        payload_digest in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        excl in arb_exclusion()
    ) {
        let mut sig_bytes = [0u8; 64];
        sig_bytes[..32].copy_from_slice(&sig_lo);
        sig_bytes[32..].copy_from_slice(&sig_hi);
        let env = Envelope {
            signer: signer.clone(),
            verifying_key,
            signature: if has_sig { Some(sig_bytes) } else { None },
            scope: scope.clone(),
            payload,
            payload_digest,
            event_id,
            issued_at,
        };
        let wire_env = WireEnvelope::from(&env);
        let env_json = serde_json::to_string(&wire_env).expect("serialize WireEnvelope");
        let wire_env_back: WireEnvelope =
            serde_json::from_str(&env_json).expect("deserialize WireEnvelope");
        prop_assert_eq!(Envelope::from(wire_env_back), env);

        let offer = Offer {
            send: vec![event_id],
            withheld: vec![(payload_digest, excl)],
            refused_by_remote: vec![verifying_key],
        };
        let wire_offer = WireOffer::from(&offer);
        let offer_json = serde_json::to_string(&wire_offer).expect("serialize WireOffer");
        let wire_offer_back: WireOffer =
            serde_json::from_str(&offer_json).expect("deserialize WireOffer");
        prop_assert_eq!(Offer::from(wire_offer_back), offer);

        let hello = Hello {
            name: signer.clone(),
            scope,
            trust_domain: "domain-a".to_owned(),
            capacity: 64,
            retention: Some(3600),
            now: issued_at,
            summary: vec![(event_id, payload_digest)],
            refused: vec![verifying_key],
        };
        let hello_json = serde_json::to_string(&hello).expect("serialize Hello");
        let hello_back: Hello = serde_json::from_str(&hello_json).expect("deserialize Hello");
        prop_assert_eq!(hello_back, hello);

        let reply = HelloReply {
            name: signer,
            summary: vec![(event_id, payload_digest)],
            refused: vec![verifying_key],
            ids: vec![(event_id, vec![payload_digest])],
        };
        let reply_json = serde_json::to_string(&reply).expect("serialize HelloReply");
        let reply_back: HelloReply =
            serde_json::from_str(&reply_json).expect("deserialize HelloReply");
        prop_assert_eq!(reply_back, reply);

        // Sanity-check individual WireRejectReason / WireJoinRefusal / WireExclusion conversions.
        let wire_excl = WireExclusion::from(&excl);
        prop_assert_eq!(Exclusion::from(wire_excl), excl);
        let wire_rr = WireRejectReason::from(&RejectReason::Replay);
        prop_assert_eq!(RejectReason::from(wire_rr), RejectReason::Replay);
        let wire_jr = WireJoinRefusal::from(&JoinRefusal::ObjectMismatch);
        prop_assert_eq!(JoinRefusal::from(wire_jr), JoinRefusal::ObjectMismatch);
    }

    #[test]
    fn replay_check_id_and_progress_invariants(
        raw in any::<[u8; 32]>(),
        copied in 0usize..10_000,
        quarantined in 0usize..10_000
    ) {
        let mut hex_id = String::with_capacity(64);
        for b in raw {
            hex_id.push_str(&format!("{b:02x}"));
        }
        prop_assert!(check_id(&hex_id).is_ok());
        prop_assert!(check_id(&hex_id[..63]).is_err());
        prop_assert!(check_id(&format!("{hex_id}0")).is_err(), "condition must hold");
        prop_assert!(check_id(&hex_id.to_uppercase()).is_err() || hex_id == hex_id.to_uppercase());

        let progress = Progress {
            next: Some(hex_id.clone()),
            copied,
            quarantined,
        };
        let json = serde_json::to_string(&progress).expect("serialize Progress");
        prop_assert!(json.contains(&hex_id));
        prop_assert_eq!(REPLAY_ALPN, b"/id/replay/1");
        prop_assert!(MAX_BYTES > 0);
        prop_assert!(PAGE > 0);
    }
}
