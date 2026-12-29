//! Property-based audit suite for `id_sync::federation::exchange_net` (Refs #12232).
//!
//! Covers `Envelope <-> WireEnvelope` bijection and boundary signature-length
//! rejection, lossless `IngestOutcome` / `IngestError` / `Offer` / `WireExclusion`
//! round-trips, and strict `deny_unknown_fields` validation across all protocol
//! frames (`Hello`, `HelloReply`, `ClientTransfer`, `ServerTransfer`).

use id_sync::federation::exchange_net::{
    ClientTransfer, EXCHANGE_ALPN, Hello, HelloReply, ServerTransfer, WireEnvelope, WireExclusion,
    WireOffer, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::record_join::JoinRefusal;
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::Exclusion;
use id_sync::federation::slices::b09_anti_entropy::Offer;
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason, payload_digest};
use proptest::prelude::*;

fn arb_sig64() -> impl Strategy<Value = [u8; 64]> {
    (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(lo, hi)| {
        let mut out = [0_u8; 64];
        out[..32].copy_from_slice(&lo);
        out[32..].copy_from_slice(&hi);
        out
    })
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9._-]{0,20}",
        any::<[u8; 32]>(),
        prop::option::of(arb_sig64()),
        "[a-z0-9._/-]{0,20}",
        prop::collection::vec(any::<u8>(), 0..=64),
        any::<[u8; 32]>(),
        prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
    )
        .prop_map(
            |(signer, verifying_key, signature, scope, payload, event_id, issued_at)| {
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

fn arb_reject_reason() -> impl Strategy<Value = RejectReason> {
    prop_oneof![
        Just(RejectReason::Unsigned),
        Just(RejectReason::UnknownSigner),
        ("[a-z0-9-]{1,12}", "[a-z0-9-]{1,12}")
            .prop_map(|(claimed, bound_to)| RejectReason::SignerMismatch { claimed, bound_to }),
        Just(RejectReason::InvalidSignature),
        Just(RejectReason::SemanticInvalid),
        "[a-z0-9/-]{1,12}".prop_map(|scope| RejectReason::NotAuthorized { scope }),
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

fn arb_exclusion() -> impl Strategy<Value = Exclusion> {
    prop_oneof![
        Just(Exclusion::OutsideScope),
        Just(Exclusion::TenantBoundary),
        Just(Exclusion::NotAuthorized),
        Just(Exclusion::DeletedByPolicy),
        Just(Exclusion::ExpiredRetention),
    ]
}

fn with_extra_field(bytes: &[u8], key: &str) -> Result<serde_json::Value, String> {
    let mut val: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("decode json value: {e}"))?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert(key.to_owned(), serde_json::json!(true));
        Ok(val)
    } else {
        Err("expected JSON object".to_owned())
    }
}

proptest! {
    #[test]
    fn wire_envelope_bijection_and_boundary_signature_rejection(
        envelope in arb_envelope(),
        bad_sig in prop_oneof![
            Just(Vec::<u8>::new()),
            prop::collection::vec(any::<u8>(), 63..=63),
            prop::collection::vec(any::<u8>(), 65..=65),
            prop::collection::vec(any::<u8>(), 0..=80).prop_filter("len != 64", |v| v.len() != 64),
        ],
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");

        let wire = WireEnvelope::from(&envelope);
        let encoded = serde_json::to_vec(&wire);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<WireEnvelope, _> = serde_json::from_slice(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(&parsed, &wire);
                let roundtripped: Envelope = parsed.into();
                prop_assert_eq!(roundtripped, envelope);
            }

            let extra = with_extra_field(&bytes, "unknown_audit_field");
            prop_assert!(extra.is_ok());
            if let Ok(val) = extra {
                prop_assert!(serde_json::from_value::<WireEnvelope>(val).is_err());
            }

            let bad_val_res: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
            prop_assert!(bad_val_res.is_ok());
            if let Ok(mut bad_val) = bad_val_res {
                if let Some(obj) = bad_val.as_object_mut() {
                    obj.insert("signature".to_owned(), serde_json::json!(bad_sig));
                    prop_assert!(serde_json::from_value::<WireEnvelope>(bad_val).is_err());
                } else {
                    prop_assert!(false, "WireEnvelope must serialize as JSON object");
                }
            }
        }
    }

    #[test]
    fn wire_outcome_all_variants_and_offer_exclusions_roundtrip(
        outcome in arb_ingest_outcome(),
        error in arb_ingest_error(),
        send in prop::collection::vec(any::<[u8; 32]>(), 0..=5),
        withheld in prop::collection::vec((any::<[u8; 32]>(), arb_exclusion()), 0..=5),
        refused_by_remote in prop::collection::vec(any::<[u8; 32]>(), 0..=5),
    ) {
        let ok_res: Result<IngestOutcome, IngestError> = Ok(outcome);
        let wire_ok = to_wire_outcome(&ok_res);
        let ok_bytes = serde_json::to_vec(&wire_ok);
        prop_assert!(ok_bytes.is_ok());
        if let Ok(bytes) = ok_bytes {
            let parsed = serde_json::from_slice(&bytes);
            prop_assert!(parsed.is_ok());
            if let Ok(w) = parsed {
                prop_assert_eq!(from_wire_outcome(w), ok_res);
            }
        }

        let err_res: Result<IngestOutcome, IngestError> = Err(error);
        let wire_err = to_wire_outcome(&err_res);
        let err_bytes = serde_json::to_vec(&wire_err);
        prop_assert!(err_bytes.is_ok());
        if let Ok(bytes) = err_bytes {
            let parsed = serde_json::from_slice(&bytes);
            prop_assert!(parsed.is_ok());
            if let Ok(w) = parsed {
                prop_assert_eq!(from_wire_outcome(w), err_res);
            }
        }

        let offer = Offer {
            send,
            withheld,
            refused_by_remote,
        };
        let wire_offer = WireOffer::from(&offer);
        let offer_bytes = serde_json::to_vec(&wire_offer);
        prop_assert!(offer_bytes.is_ok());
        if let Ok(bytes) = offer_bytes {
            let parsed: Result<WireOffer, _> = serde_json::from_slice(&bytes);
            prop_assert!(parsed.is_ok());
            if let Ok(w) = parsed {
                prop_assert_eq!(Offer::from(w), offer);
            }
            let extra = with_extra_field(&bytes, "rogue_offer_field");
            prop_assert!(extra.is_ok());
            if let Ok(val) = extra {
                prop_assert!(serde_json::from_value::<WireOffer>(val).is_err());
            }
        }
    }

    #[test]
    fn protocol_frames_boundary_roundtrip_and_strict_deserialization(
        name in "[a-z0-9-]{0,16}",
        scope in "[a-z0-9/-]{0,16}",
        trust_domain in "[a-z0-9.-]{0,16}",
        capacity in prop_oneof![Just(0_usize), 1_usize..=10_000_usize],
        retention in prop_oneof![Just(None), Just(Some(0_u64)), Just(Some(u64::MAX)), any::<u64>().prop_map(Some)],
        now in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
        summary in prop::collection::vec((any::<[u8; 32]>(), any::<[u8; 32]>()), 0..=4),
        refused in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        ids in prop::collection::vec((any::<[u8; 32]>(), prop::collection::vec(any::<[u8; 32]>(), 0..=3)), 0..=3),
        env in arb_envelope(),
        outcome in arb_ingest_outcome(),
        ex in arb_exclusion(),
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
        if let Ok(bytes) = serde_json::to_vec(&hello) {
            let back: Result<Hello, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(hello));
            if let Ok(val) = with_extra_field(&bytes, "extra") {
                prop_assert!(serde_json::from_value::<Hello>(val).is_err());
            }
        } else {
            prop_assert!(false, "Hello serialization failed");
        }

        let reply = HelloReply {
            name,
            summary,
            refused,
            ids: ids.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&reply) {
            let back: Result<HelloReply, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(reply));
            if let Ok(val) = with_extra_field(&bytes, "extra") {
                prop_assert!(serde_json::from_value::<HelloReply>(val).is_err());
            }
        } else {
            prop_assert!(false, "HelloReply serialization failed");
        }

        let wire_env = WireEnvelope::from(&env);
        let client_tx = ClientTransfer {
            ids,
            versions: vec![wire_env.clone()],
        };
        if let Ok(bytes) = serde_json::to_vec(&client_tx) {
            let back: Result<ClientTransfer, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(client_tx));
            if let Ok(val) = with_extra_field(&bytes, "extra") {
                prop_assert!(serde_json::from_value::<ClientTransfer>(val).is_err());
            }
        } else {
            prop_assert!(false, "ClientTransfer serialization failed");
        }

        let server_tx = ServerTransfer {
            outcomes: vec![(env.event_id, to_wire_outcome(&Ok(outcome)))],
            offer: WireOffer {
                send: vec![env.event_id],
                withheld: vec![(env.event_id, WireExclusion::from(&ex))],
                refused_by_remote: Vec::new(),
            },
            versions: vec![wire_env],
        };
        if let Ok(bytes) = serde_json::to_vec(&server_tx) {
            let back: Result<ServerTransfer, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(server_tx));
            if let Ok(val) = with_extra_field(&bytes, "extra") {
                prop_assert!(serde_json::from_value::<ServerTransfer>(val).is_err());
            }
        } else {
            prop_assert!(false, "ServerTransfer serialization failed");
        }
    }
}
