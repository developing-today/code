//! Property-based tests for `id_worlds::multi_transport` join policy authorization,
//! asymmetric route validation, receipt-time revocation precedence, and strict
//! JSON schema contracts (#20785).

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

fn chat_network_strategy() -> impl Strategy<Value = ExternalChatNetwork> {
    prop_oneof![
        Just(ExternalChatNetwork::Zulip),
        Just(ExternalChatNetwork::Slack),
        Just(ExternalChatNetwork::Discord),
    ]
}

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,24}"
}

proptest! {
    #[test]
    fn world_join_policy_authorizes_full_readonly_or_downgrade_exact(
        min_join_carrier in carrier_strategy(),
        carrier in carrier_strategy(),
        allow_read_only_below_min in any::<bool>(),
    ) {
        let policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let min_tier = min_join_carrier.security_tier();
        let tier = carrier.security_tier();
        let outcome = policy.authorize_join(carrier);

        if tier >= min_tier {
            prop_assert_eq!(outcome, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(outcome, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert_eq!(
                outcome,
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
    fn asymmetric_route_policy_validate_and_authorize_write_match_oracle(
        min_carrier in carrier_strategy(),
        read_carrier in carrier_strategy(),
        write_carrier in carrier_strategy(),
        candidate in carrier_strategy(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let min_tier = min_carrier.security_tier();

        let val = policy.validate();
        if read_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                val,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: read_carrier,
                    proposed_tier: read_carrier.security_tier(),
                })
            );
        } else if write_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                val,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: write_carrier,
                    proposed_tier: write_carrier.security_tier(),
                })
            );
        } else if !write_carrier.supports_writes() {
            prop_assert_eq!(val, Err(TransportError::ReadOnlyCarrier(write_carrier)));
        } else {
            prop_assert_eq!(val, Ok(()));
        }

        let auth = policy.authorize_write(candidate);
        if !candidate.supports_writes() {
            prop_assert_eq!(auth, Err(TransportError::ReadOnlyCarrier(candidate)));
        } else if candidate.security_tier() < min_tier {
            prop_assert_eq!(
                auth,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: candidate,
                    proposed_tier: candidate.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(auth, Ok(()));
        }
    }

    #[test]
    fn store_and_forward_receipt_enforces_revocation_precedence_and_carrier_rules(
        min_carrier in carrier_strategy(),
        carrier in carrier_strategy(),
        is_write in any::<bool>(),
        revoked in any::<bool>(),
        envelope_id in label_strategy(),
        capability_id in label_strategy(),
        payload in "[a-zA-Z0-9 _-]{0,40}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id,
            capability_id: capability_id.clone(),
            carrier,
            is_write,
            payload,
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert(capability_id.clone());
        }

        let res = verify_store_and_forward_receipt(&env, &policy, &revoked_set);
        if revoked {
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
    }

    #[test]
    fn transport_contract_types_roundtrip_and_reject_unknown_json_fields(
        min_carrier in carrier_strategy(),
        read_carrier in carrier_strategy(),
        write_carrier in carrier_strategy(),
        allow_ro in any::<bool>(),
        network in chat_network_strategy(),
        ext_ch in label_strategy(),
        id_ch in label_strategy(),
        author in label_strategy(),
        body in "[a-zA-Z0-9 _-]{1,32}",
        thread_id in proptest::option::of(label_strategy()),
    ) {
        let route = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let route_json = serde_json::to_string(&route)
            .map_err(|err| TestCaseError::fail(format!("route serialize failed: {err}")))?;
        let route_back: AsymmetricRoutePolicy = serde_json::from_str(&route_json)
            .map_err(|err| TestCaseError::fail(format!("route deserialize failed: {err}")))?;
        prop_assert_eq!(route_back, route);

        let join_policy = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min: allow_ro,
        };
        let join_json = serde_json::to_string(&join_policy)
            .map_err(|err| TestCaseError::fail(format!("join serialize failed: {err}")))?;
        let join_back: WorldJoinPolicy = serde_json::from_str(&join_json)
            .map_err(|err| TestCaseError::fail(format!("join deserialize failed: {err}")))?;
        prop_assert_eq!(join_back, join_policy);

        let msg = ExternalChatMessage {
            network,
            external_channel: ext_ch,
            id_channel: id_ch,
            author,
            body,
            thread_id,
        };
        let msg_json = serde_json::to_string(&msg)
            .map_err(|err| TestCaseError::fail(format!("msg serialize failed: {err}")))?;
        let msg_back: ExternalChatMessage = serde_json::from_str(&msg_json)
            .map_err(|err| TestCaseError::fail(format!("msg deserialize failed: {err}")))?;
        prop_assert_eq!(msg_back, msg);

        // Unknown fields must be rejected by #[serde(deny_unknown_fields)]
        let mut join_val: serde_json::Value = serde_json::from_str(&join_json)
            .map_err(|err| TestCaseError::fail(format!("value parse failed: {err}")))?;
        if let Some(obj) = join_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<WorldJoinPolicy>(join_val).is_err());

        let mut msg_val: serde_json::Value = serde_json::from_str(&msg_json)
            .map_err(|err| TestCaseError::fail(format!("msg value parse failed: {err}")))?;
        if let Some(obj) = msg_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ExternalChatMessage>(msg_val).is_err());
    }
}
