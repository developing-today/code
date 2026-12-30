//! Property-based tests for `id_worlds::multi_transport` carrier security tiers,
//! asymmetric routing validation, store-and-forward revocation precedence,
//! `WorldJoinPolicy`, and strict serde contracts (Refs #20785).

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CarrierKind::security_tier` is monotonic with `Ord`, bounded in `0..=3`,
    /// and `supports_writes` is false exclusively for `CarrierKind::Gopher`.
    #[test]
    fn prop_carrier_tier_monotonicity_and_write_capability(
        a in arb_carrier(),
        b in arb_carrier(),
    ) {
        prop_assert!(a.security_tier() <= 3);
        if a <= b {
            prop_assert!(a.security_tier() <= b.security_tier());
        }
        prop_assert_eq!(a.supports_writes(), !matches!(a, CarrierKind::Gopher));
    }

    /// `AsymmetricRoutePolicy::validate` and `authorize_write` enforce the
    /// exact carrier-tier and read-only refusal hierarchy and reject unknown JSON fields.
    #[test]
    fn prop_asymmetric_route_policy_validate_and_authorize_write(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        probe_carrier in arb_carrier(),
        extra_key in "[a-z]{3,10}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };

        let val_res = policy.validate();
        let min_tier = min_carrier.security_tier();
        if read_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                val_res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: read_carrier,
                    proposed_tier: read_carrier.security_tier(),
                })
            );
        } else if write_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                val_res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: write_carrier,
                    proposed_tier: write_carrier.security_tier(),
                })
            );
        } else if !write_carrier.supports_writes() {
            prop_assert_eq!(val_res, Err(TransportError::ReadOnlyCarrier(write_carrier)));
        } else {
            prop_assert_eq!(val_res, Ok(()));
        }

        let auth_res = policy.authorize_write(probe_carrier);
        if !probe_carrier.supports_writes() {
            prop_assert_eq!(auth_res, Err(TransportError::ReadOnlyCarrier(probe_carrier)));
        } else if probe_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                auth_res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: probe_carrier,
                    proposed_tier: probe_carrier.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(auth_res, Ok(()));
        }

        let encoded = serde_json::to_value(&policy);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            let decoded: Result<AsymmetricRoutePolicy, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(policy));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(true));
                let rejected: Result<AsymmetricRoutePolicy, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `verify_store_and_forward_receipt` checks capability revocation first,
    /// then enforces carrier tier and read-only write rules.
    #[test]
    fn prop_store_and_forward_receipt_revocation_precedence(
        envelope_id in "[a-z0-9_-]{1,12}",
        capability_id in "[a-z0-9_-]{1,12}",
        carrier in arb_carrier(),
        min_carrier in arb_carrier(),
        is_write in any::<bool>(),
        is_revoked in any::<bool>(),
        payload in "[a-zA-Z0-9 _:-]{0,32}",
        extra_key in "[a-z]{3,10}",
    ) {
        let envelope = StoreAndForwardEnvelope {
            envelope_id,
            capability_id: capability_id.clone(),
            carrier,
            is_write,
            payload,
        };
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let mut revoked = BTreeSet::new();
        if is_revoked {
            revoked.insert(capability_id.clone());
        }

        let res = verify_store_and_forward_receipt(&envelope, &policy, &revoked);
        if is_revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(capability_id)));
        } else if is_write {
            prop_assert_eq!(res, policy.authorize_write(carrier));
        } else if carrier.security_tier() < min_carrier.security_tier() {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed: carrier,
                    proposed_tier: carrier.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }

        let encoded = serde_json::to_value(&envelope);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            let decoded: Result<StoreAndForwardEnvelope, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(envelope));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("unknown_{extra_key}"), serde_json::Value::Null);
                let rejected: Result<StoreAndForwardEnvelope, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `WorldJoinPolicy::authorize_join` grants `Full` at or above `min_join_carrier`,
    /// `ReadOnly` below when permitted, and `CarrierDowngrade` otherwise.
    #[test]
    fn prop_world_join_policy_authorize_join_and_serde(
        min_join_carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
        arriving in arb_carrier(),
        extra_key in "[a-z]{3,10}",
    ) {
        let policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let res = policy.authorize_join(arriving);
        let min_tier = min_join_carrier.security_tier();
        let tier = arriving.security_tier();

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
                    proposed: arriving,
                    proposed_tier: tier,
                })
            );
        }

        let encoded = serde_json::to_value(policy);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            let decoded: Result<WorldJoinPolicy, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(policy));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(false));
                let rejected: Result<WorldJoinPolicy, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }

    /// `ExternalChatMessage` omits `thread_id` when `None`, round-trips cleanly
    /// through JSON, and rejects unknown fields.
    #[test]
    fn prop_external_chat_message_serde_and_deny_unknown_fields(
        network in arb_network(),
        external_channel in "[a-z0-9#/_-]{1,16}",
        id_channel in "[a-z0-9#_-]{1,16}",
        author in "[a-z0-9_-]{1,16}",
        body in "[a-zA-Z0-9 .,!?-]{0,40}",
        thread_id in prop::option::of("[a-z0-9_-]{1,16}"),
        extra_key in "[a-z]{3,10}",
    ) {
        let msg = ExternalChatMessage {
            network,
            external_channel,
            id_channel,
            author,
            body,
            thread_id: thread_id.clone(),
        };
        let encoded = serde_json::to_value(&msg);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            if let Some(obj) = val.as_object() {
                prop_assert_eq!(obj.contains_key("thread_id"), thread_id.is_some());
            }
            let decoded: Result<ExternalChatMessage, _> = serde_json::from_value(val.clone());
            prop_assert_eq!(decoded.ok(), Some(msg));
            if let Some(obj) = val.as_object_mut() {
                obj.insert(format!("extra_{extra_key}"), serde_json::Value::Bool(true));
                let rejected: Result<ExternalChatMessage, _> = serde_json::from_value(val);
                prop_assert!(rejected.is_err());
            }
        }
    }
}
