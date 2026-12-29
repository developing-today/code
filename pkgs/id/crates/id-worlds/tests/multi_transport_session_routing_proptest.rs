//! Property-based tests for `id_worlds::multi_transport` carrier security
//! tiers, asymmetric routing policies, store-and-forward revocation precedence,
//! `WorldJoinPolicy`, and strict JSON serialization (Refs #20785).

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, ExternalChatMessage, ExternalChatNetwork, JoinAccess,
    StoreAndForwardEnvelope, TransportError, WorldJoinPolicy, verify_store_and_forward_receipt,
};
use proptest::prelude::*;

fn carrier_strategy() -> impl Strategy<Value = CarrierKind> {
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

fn network_strategy() -> impl Strategy<Value = ExternalChatNetwork> {
    prop_oneof![
        Just(ExternalChatNetwork::Zulip),
        Just(ExternalChatNetwork::Slack),
        Just(ExternalChatNetwork::Discord),
    ]
}

proptest! {
    #[test]
    fn carrier_security_tier_and_write_support_are_consistent(
        a in carrier_strategy(),
        b in carrier_strategy(),
    ) {
        prop_assert!(a.security_tier() <= 3);
        prop_assert_eq!(a.supports_writes(), a != CarrierKind::Gopher);
        if a <= b {
            prop_assert!(a.security_tier() <= b.security_tier());
        }
    }

    #[test]
    fn asymmetric_route_policy_enforces_non_downgrade_and_write_support(
        min_carrier in carrier_strategy(),
        read_carrier in carrier_strategy(),
        write_carrier in carrier_strategy(),
        req_carrier in carrier_strategy(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let min_tier = min_carrier.security_tier();
        let read_ok = read_carrier.security_tier() >= min_tier;
        let write_tier_ok = write_carrier.security_tier() >= min_tier;
        let write_ok = write_carrier.supports_writes();

        match policy.validate() {
            Ok(()) => {
                prop_assert!(read_ok && write_tier_ok && write_ok);
            }
            Err(TransportError::CarrierDowngrade {
                required,
                required_tier,
                proposed,
                proposed_tier,
            }) => {
                prop_assert_eq!(required, min_carrier);
                prop_assert_eq!(required_tier, min_tier);
                prop_assert_eq!(proposed_tier, proposed.security_tier());
                prop_assert!(proposed_tier < required_tier);
            }
            Err(TransportError::ReadOnlyCarrier(c)) => {
                prop_assert_eq!(c, write_carrier);
                prop_assert!(!c.supports_writes());
                prop_assert!(read_ok && write_tier_ok);
            }
            Err(TransportError::CapabilityRevoked(_)) => {
                return Err(TestCaseError::fail("validate must not return CapabilityRevoked"));
            }
        }

        // authorize_write checks ReadOnlyCarrier before CarrierDowngrade.
        let auth = policy.authorize_write(req_carrier);
        if !req_carrier.supports_writes() {
            prop_assert_eq!(auth, Err(TransportError::ReadOnlyCarrier(req_carrier)));
        } else if req_carrier.security_tier() < min_tier {
            prop_assert!(matches!(auth, Err(TransportError::CarrierDowngrade { .. })), "expected TransportError::CarrierDowngrade");
        } else {
            prop_assert_eq!(auth, Ok(()));
        }
    }

    #[test]
    fn store_and_forward_receipt_checks_revocation_before_transport(
        min_carrier in carrier_strategy(),
        env_carrier in carrier_strategy(),
        is_write in any::<bool>(),
        is_revoked in any::<bool>(),
        cap_id in "cap-[a-z0-9]{4,12}",
        env_id in "env-[a-z0-9]{4,12}",
        payload in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id: env_id,
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload,
        };
        let mut revoked = BTreeSet::new();
        if is_revoked {
            revoked.insert(cap_id.clone());
        }

        let res = verify_store_and_forward_receipt(&env, &policy, &revoked);
        if is_revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
        } else if is_write {
            prop_assert_eq!(res, policy.authorize_write(env_carrier));
        } else if env_carrier.security_tier() < min_carrier.security_tier() {
            prop_assert!(matches!(res, Err(TransportError::CarrierDowngrade { .. })), "expected TransportError::CarrierDowngrade");
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn world_join_policy_grants_full_readonly_or_downgrade(
        min_join_carrier in carrier_strategy(),
        allow_read_only_below_min in any::<bool>(),
        carrier in carrier_strategy(),
    ) {
        let policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let res = policy.authorize_join(carrier);
        if carrier.security_tier() >= min_join_carrier.security_tier() {
            prop_assert_eq!(res, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_join_carrier,
                    required_tier: min_join_carrier.security_tier(),
                    proposed: carrier,
                    proposed_tier: carrier.security_tier(),
                })
            );
        }
    }

    #[test]
    fn external_chat_message_json_round_trips_and_denies_unknown_fields(
        network in network_strategy(),
        external_channel in "[a-z0-9#_-]{1,20}",
        id_channel in "[a-z0-9#_-]{1,20}",
        author in "[a-zA-Z0-9_-]{1,16}",
        body in "[a-zA-Z0-9 .,!?-]{0,40}",
        thread_id in proptest::option::of("[a-z0-9_-]{1,16}"),
    ) {
        let msg = ExternalChatMessage {
            network,
            external_channel,
            id_channel,
            author,
            body,
            thread_id: thread_id.clone(),
        };
        let encoded = serde_json::to_string(&msg)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ExternalChatMessage = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, msg);

        let mut val: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("value parse failed: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            prop_assert_eq!(obj.contains_key("thread_id"), thread_id.is_some());
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        let with_extra = serde_json::to_string(&val)
            .map_err(|err| TestCaseError::fail(format!("extra serialize failed: {err}")))?;
        prop_assert!(serde_json::from_str::<ExternalChatMessage>(&with_extra).is_err());
    }
}
