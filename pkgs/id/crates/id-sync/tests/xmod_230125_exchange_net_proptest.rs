//! Complementary property-based integration tests for
//! `id_sync::federation::exchange_net` (Refs #12232, Refs #12636).
//!
//! Exercises wire-protocol invariants not covered by existing suites:
//! - `Hello` and `HelloReply` JSON serialization round-trips across arbitrary
//!   capacities, retention windows, summaries, refused lists, and diverged IDs,
//!   plus strict `deny_unknown_fields` rejection.
//! - `ClientTransfer` and `ServerTransfer` JSON serialization round-trips
//!   (including `WireEnvelope`, `WireOffer`, and `WireOutcomeResult` lists)
//!   and strict `deny_unknown_fields` rejection.
//! - Complete coverage of all 9 `RejectReason` variants (including
//!   `SignerMismatch` and `NotAuthorized`) and `IngestError::ResolutionRequired`
//!   / `IngestError::NotAResolution` through `to_wire_outcome` -> JSON ->
//!   `from_wire_outcome`.
//! - `SessionAdmissions` clone, equality, order preservation, and `Debug`.
//! - `WireEnvelope` signature boundary enforcement (`None`, exact 64 bytes,
//!   and rejection of every non-64-byte length) and `EXCHANGE_ALPN` stability.

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, SessionAdmissions,
    WireEnvelope, WireError, WireExclusion, WireOffer, WireOutcome, WireOutcomeResult,
    WireRejectReason, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = Option<[u8; 64]>> {
    prop::option::of((any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(a, b)| {
        let mut out = [0u8; 64];
        if let Some(first) = out.get_mut(..32) {
            first.copy_from_slice(&a);
        }
        if let Some(second) = out.get_mut(32..) {
            second.copy_from_slice(&b);
        }
        out
    }))
}

fn arb_wire_exclusion() -> impl Strategy<Value = WireExclusion> {
    prop_oneof![
        Just(WireExclusion::OutsideScope),
        Just(WireExclusion::TenantBoundary),
        Just(WireExclusion::NotAuthorized),
        Just(WireExclusion::DeletedByPolicy),
        Just(WireExclusion::ExpiredRetention),
    ]
}

fn arb_wire_envelope() -> impl Strategy<Value = WireEnvelope> {
    (
        "[a-z0-9_-]{1,20}",
        any::<[u8; 32]>(),
        arb_sig64(),
        "[a-z0-9:/_-]{1,20}",
        prop::collection::vec(any::<u8>(), 0..=48),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                signer,
                verifying_key,
                signature,
                scope,
                payload,
                payload_digest,
                event_id,
                issued_at,
            )| {
                WireEnvelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest,
                    event_id,
                    issued_at,
                }
            },
        )
}

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z0-9_-]{1,16}", "[a-z0-9_-]{1,16}")
            .prop_map(|(claimed, bound_to)| { RejectReason::SignerMismatch { claimed, bound_to } }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9:/_-]{1,20}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
        Just(RejectReason::Stale),
        Just(RejectReason::FutureSkew),
        Just(RejectReason::Replay),
    ]
}

fn arb_wire_outcome_result() -> impl Strategy<Value = WireOutcomeResult> {
    prop_oneof![
        Just(Ok(WireOutcome::Applied)),
        any::<[u8; 32]>().prop_map(|id| Ok(WireOutcome::Conflict(id))),
        any::<[u8; 32]>().prop_map(|id| Ok(WireOutcome::Resolved(id))),
        Just(Ok(WireOutcome::Held)),
        arb_reject_reason().prop_map(|r| Err(WireError::Rejected(WireRejectReason::from(&r)))),
        any::<[u8; 32]>().prop_map(|key| Err(WireError::ResolutionRequired { key })),
        any::<[u8; 32]>().prop_map(|named| Err(WireError::NotAResolution { named })),
        Just(Err(WireError::MalformedVersion)),
        Just(Err(WireError::RedundantParents)),
    ]
}

fn inject_unknown_field(mut value: serde_json::Value) -> Result<serde_json::Value, TestCaseError> {
    let Some(obj) = value.as_object_mut() else {
        return Err(TestCaseError::fail("expected JSON object"));
    };
    obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(1));
    Ok(value)
}

proptest! {
    #[test]
    fn prop_hello_and_hello_reply_json_roundtrip_and_deny_unknown_fields(
        name in "[a-z0-9_-]{1,20}",
        scope in "[a-z0-9:/_-]{1,20}",
        trust_domain in "[a-z0-9.-]{1,20}",
        capacity in prop_oneof![Just(0usize), Just(usize::MAX), 1usize..=10_000usize],
        retention in prop::option::of(any::<u64>()),
        now in any::<u64>(),
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..=4),
        refused in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        ids in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..=3)), 0..=3),
    ) {
        let hello = Hello {
            name: name.clone(),
            scope,
            trust_domain,
            capacity,
            retention,
            now,
            summary: summary.clone(),
            refused: refused.clone(),
        };
        let hello_json = serde_json::to_vec(&hello)
            .map_err(|err| TestCaseError::fail(format!("serialize Hello: {err}")))?;
        let hello_rt: Hello = serde_json::from_slice(&hello_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize Hello: {err}")))?;
        prop_assert_eq!(&hello_rt, &hello);

        let poisoned_hello = inject_unknown_field(
            serde_json::to_value(&hello)
                .map_err(|err| TestCaseError::fail(format!("to_value Hello: {err}")))?,
        )?;
        prop_assert!(serde_json::from_value::<Hello>(poisoned_hello).is_err());

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids,
        };
        let reply_json = serde_json::to_vec(&reply)
            .map_err(|err| TestCaseError::fail(format!("serialize HelloReply: {err}")))?;
        let reply_rt: HelloReply = serde_json::from_slice(&reply_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize HelloReply: {err}")))?;
        prop_assert_eq!(&reply_rt, &reply);

        let poisoned_reply = inject_unknown_field(
            serde_json::to_value(&reply)
                .map_err(|err| TestCaseError::fail(format!("to_value HelloReply: {err}")))?,
        )?;
        prop_assert!(serde_json::from_value::<HelloReply>(poisoned_reply).is_err());
    }

    #[test]
    fn prop_client_and_server_transfer_json_roundtrip_and_deny_unknown_fields(
        ids in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..=3)), 0..=3),
        versions in prop::collection::vec(arb_wire_envelope(), 0..=3),
        outcomes in prop::collection::vec((any::<[u8; 32]>(), arb_wire_outcome_result()), 0..=3),
        send in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_wire_exclusion()), 0..=3),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
    ) {
        let client = ClientTransfer {
            ids,
            versions: versions.clone(),
        };
        let client_json = serde_json::to_vec(&client)
            .map_err(|err| TestCaseError::fail(format!("serialize ClientTransfer: {err}")))?;
        let client_rt: ClientTransfer = serde_json::from_slice(&client_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize ClientTransfer: {err}")))?;
        prop_assert_eq!(&client_rt, &client);

        let poisoned_client = inject_unknown_field(
            serde_json::to_value(&client)
                .map_err(|err| TestCaseError::fail(format!("to_value ClientTransfer: {err}")))?,
        )?;
        prop_assert!(serde_json::from_value::<ClientTransfer>(poisoned_client).is_err());

        let server = ServerTransfer {
            outcomes,
            offer: WireOffer {
                send,
                withheld,
                refused_by_remote,
            },
            versions,
        };
        let server_json = serde_json::to_vec(&server)
            .map_err(|err| TestCaseError::fail(format!("serialize ServerTransfer: {err}")))?;
        let server_rt: ServerTransfer = serde_json::from_slice(&server_json)
            .map_err(|err| TestCaseError::fail(format!("deserialize ServerTransfer: {err}")))?;
        prop_assert_eq!(&server_rt, &server);

        let poisoned_server = inject_unknown_field(
            serde_json::to_value(&server)
                .map_err(|err| TestCaseError::fail(format!("to_value ServerTransfer: {err}")))?,
        )?;
        prop_assert!(serde_json::from_value::<ServerTransfer>(poisoned_server).is_err());
    }

    #[test]
    fn prop_all_wire_reject_reason_and_conflict_key_error_variants_roundtrip(
        reason in arb_reject_reason(),
        conflict_key in any::<[u8; 32]>(),
        named_key in any::<[u8; 32]>(),
    ) {
        let wire_reason = WireRejectReason::from(&reason);
        prop_assert_eq!(RejectReason::from(wire_reason), reason.clone());

        let cases: [Result<IngestOutcome, IngestError>; 3] = [
            Err(IngestError::Rejected(reason)),
            Err(IngestError::ResolutionRequired { key: conflict_key }),
            Err(IngestError::NotAResolution { named: named_key }),
        ];

        for original in cases {
            let wire = to_wire_outcome(&original);
            let json = serde_json::to_string(&wire)
                .map_err(|err| TestCaseError::fail(format!("serialize outcome: {err}")))?;
            let parsed: WireOutcomeResult = serde_json::from_str(&json)
                .map_err(|err| TestCaseError::fail(format!("deserialize outcome: {err}")))?;
            prop_assert_eq!(from_wire_outcome(parsed), original);
        }
    }

    #[test]
    fn prop_session_admissions_clone_eq_and_debug_invariants(
        initiator in "[a-z0-9_-]{1,24}",
        now in any::<u64>(),
        admitted in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
    ) {
        let admissions = SessionAdmissions {
            initiator: initiator.clone(),
            now,
            admitted: admitted.clone(),
        };
        let cloned = admissions.clone();
        prop_assert_eq!(&cloned, &admissions);
        prop_assert_eq!(cloned.admitted.len(), admitted.len());
        prop_assert!(format!("{admissions:?}").contains(&initiator), "expected the asserted condition to hold");

        let shifted = SessionAdmissions {
            initiator,
            now: now.wrapping_add(1),
            admitted,
        };
        prop_assert_ne!(shifted, admissions);
    }

    #[test]
    fn prop_wire_envelope_signature_boundaries_and_alpn_stability(
        env in arb_wire_envelope(),
        bad_len in prop_oneof![Just(0usize), Just(1usize), Just(32usize), Just(63usize), Just(65usize), Just(128usize)],
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        // Round-trip through domain Envelope and JSON preserves None / Some([u8; 64]).
        let domain = Envelope::from(env.clone());
        let wire_back = WireEnvelope::from(&domain);
        prop_assert_eq!(&wire_back, &env);

        let mut val = serde_json::to_value(&env)
            .map_err(|err| TestCaseError::fail(format!("to_value WireEnvelope: {err}")))?;
        let Some(obj) = val.as_object_mut() else {
            return Err(TestCaseError::fail("WireEnvelope must serialize as JSON object"));
        };
        obj.insert("signature".to_owned(), serde_json::json!(vec![0x5Au8; bad_len]));
        let err = serde_json::from_value::<WireEnvelope>(val);
        prop_assert!(err.is_err());
    }
}
