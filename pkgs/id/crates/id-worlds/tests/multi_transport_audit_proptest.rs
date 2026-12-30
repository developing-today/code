//! Property-based audit tests for `id_worlds::multi_transport`.
//!
//! Verifies carrier security-tier monotonicity, asymmetric route validation,
//! write authorization, store-and-forward receipt revocation precedence,
//! world join carrier gating, and strict JSON serde contracts.

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, ExternalChatMessage, ExternalChatNetwork, JoinAccess,
    StoreAndForwardEnvelope, TransportError, WorldJoinPolicy, verify_store_and_forward_receipt,
};
use proptest::prelude::*;

fn arb_carrier() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Gopher),
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

fn arb_network() -> impl Strategy<Value = ExternalChatNetwork> {
    prop_oneof![
        Just(ExternalChatNetwork::Zulip),
        Just(ExternalChatNetwork::Slack),
        Just(ExternalChatNetwork::Discord),
    ]
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

proptest! {
    #[test]
    fn carrier_kind_security_tier_monotonic_and_write_support(
        a in arb_carrier(),
        b in arb_carrier(),
    ) {
        prop_assert!(a.security_tier() <= 3);
        prop_assert!(b.security_tier() <= 3);
        if a <= b {
            prop_assert!(a.security_tier() <= b.security_tier());
        }
        prop_assert_eq!(a.supports_writes(), a != CarrierKind::Gopher);
    }

    #[test]
    fn asymmetric_route_policy_validate_invariants(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let min_tier = min_carrier.security_tier();
        let res = policy.validate();

        if read_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: read_carrier,
                    proposed_tier: read_carrier.security_tier(),
                })
            );
        } else if write_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: write_carrier,
                    proposed_tier: write_carrier.security_tier(),
                })
            );
        } else if !write_carrier.supports_writes() {
            prop_assert_eq!(res, Err(TransportError::ReadOnlyCarrier(write_carrier)));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn asymmetric_route_policy_authorize_write_invariants(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        proposed in arb_carrier(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let res = policy.authorize_write(proposed);

        if !proposed.supports_writes() {
            prop_assert_eq!(res, Err(TransportError::ReadOnlyCarrier(proposed)));
        } else if proposed.security_tier() < min_carrier.security_tier() {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed,
                    proposed_tier: proposed.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn verify_store_and_forward_receipt_revocation_and_carrier_invariants(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        env_carrier in arb_carrier(),
        is_write in any::<bool>(),
        envelope_id in arb_ident(),
        capability_id in arb_ident(),
        payload in "[a-zA-Z0-9 _.-]{0,40}",
        extra_revoked in prop::collection::btree_set(arb_ident(), 0..4),
        revoke_target in any::<bool>(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let envelope = StoreAndForwardEnvelope {
            envelope_id,
            capability_id: capability_id.clone(),
            carrier: env_carrier,
            is_write,
            payload,
        };
        let mut revoked: BTreeSet<String> = extra_revoked;
        if revoke_target {
            revoked.insert(capability_id.clone());
        }

        let res = verify_store_and_forward_receipt(&envelope, &policy, &revoked);
        if revoked.contains(&capability_id) {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(capability_id)));
        } else if is_write {
            prop_assert_eq!(res, policy.authorize_write(env_carrier));
        } else if env_carrier.security_tier() < min_carrier.security_tier() {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed: env_carrier,
                    proposed_tier: env_carrier.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn world_join_policy_authorize_join_invariants(
        min_join_carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
        carrier in arb_carrier(),
    ) {
        let policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let min_tier = min_join_carrier.security_tier();
        let tier = carrier.security_tier();
        let res = policy.authorize_join(carrier);

        if tier >= min_tier {
            prop_assert_eq!(res, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_join_carrier,
                    required_tier: min_tier,
                    proposed: carrier,
                    proposed_tier: tier,
                })
            );
        }
    }

    #[test]
    fn multi_transport_types_serde_roundtrip_and_deny_unknown_fields(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
        network in arb_network(),
        external_channel in arb_ident(),
        id_channel in arb_ident(),
        author in arb_ident(),
        body in "[a-zA-Z0-9 _.-]{0,40}",
        thread_id in prop::option::of(arb_ident()),
    ) {
        let route = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let Ok(route_json) = serde_json::to_string(&route) else {
            return Err(TestCaseError::fail("AsymmetricRoutePolicy failed to serialize"));
        };
        let Ok(route_back) = serde_json::from_str::<AsymmetricRoutePolicy>(&route_json) else {
            return Err(TestCaseError::fail("AsymmetricRoutePolicy failed to deserialize"));
        };
        prop_assert_eq!(route_back, route);

        let join = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min,
        };
        let Ok(join_json) = serde_json::to_string(&join) else {
            return Err(TestCaseError::fail("WorldJoinPolicy failed to serialize"));
        };
        let Ok(join_back) = serde_json::from_str::<WorldJoinPolicy>(&join_json) else {
            return Err(TestCaseError::fail("WorldJoinPolicy failed to deserialize"));
        };
        prop_assert_eq!(join_back, join);

        let msg = ExternalChatMessage {
            network,
            external_channel,
            id_channel,
            author,
            body,
            thread_id: thread_id.clone(),
        };
        let Ok(msg_json) = serde_json::to_string(&msg) else {
            return Err(TestCaseError::fail("ExternalChatMessage failed to serialize"));
        };
        if thread_id.is_none() {
            prop_assert!(!msg_json.contains("\"thread_id\""));
        }
        let Ok(msg_back) = serde_json::from_str::<ExternalChatMessage>(&msg_json) else {
            return Err(TestCaseError::fail("ExternalChatMessage failed to deserialize"));
        };
        prop_assert_eq!(msg_back, msg);

        let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&join_json) else {
            return Err(TestCaseError::fail("failed to parse WorldJoinPolicy JSON value"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<WorldJoinPolicy>(val).is_err());
    }
}
