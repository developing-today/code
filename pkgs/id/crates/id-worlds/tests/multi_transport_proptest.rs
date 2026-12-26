//! Property-based tests for [`id_worlds::multi_transport`].
//!
//! Covers `CarrierKind` tier monotonicity and write-support invariants,
//! `AsymmetricRoutePolicy` validation and `authorize_write` precedence,
//! receipt-time capability revocation in `verify_store_and_forward_receipt`,
//! `WorldJoinPolicy` access decisions, JSON schema strictness, and the
//! `ExternalChatProxyAdapter` contract.

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, ExternalChatMessage, ExternalChatNetwork,
    ExternalChatProxyAdapter, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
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

#[derive(Debug)]
struct TestChatAdapter {
    net: ExternalChatNetwork,
}

impl ExternalChatProxyAdapter for TestChatAdapter {
    fn network(&self) -> ExternalChatNetwork {
        self.net
    }

    fn normalize_inbound(
        &self,
        external_channel: &str,
        author: &str,
        body: &str,
    ) -> ExternalChatMessage {
        ExternalChatMessage {
            network: self.net,
            external_channel: external_channel.to_owned(),
            id_channel: format!("#{}", external_channel.trim_start_matches('#')),
            author: author.to_owned(),
            body: body.to_owned(),
            thread_id: None,
        }
    }
}

proptest! {
    #[test]
    fn carrier_kind_tier_monotonicity_write_support_and_serde(
        a in arb_carrier(),
        b in arb_carrier(),
    ) {
        prop_assert!(a.security_tier() <= 3);
        prop_assert_eq!(a.supports_writes(), a != CarrierKind::Gopher);
        if a <= b {
            prop_assert!(a.security_tier() <= b.security_tier());
        }

        let json = serde_json::to_string(&a)
            .map_err(|e| TestCaseError::fail(format!("serialize carrier: {e}")))?;
        let decoded: CarrierKind = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize carrier: {e}")))?;
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn asymmetric_route_policy_validate_enforces_tier_floor_and_write_capability(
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
    fn authorize_write_checks_read_only_before_downgrade(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        candidate in arb_carrier(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let res = policy.authorize_write(candidate);
        if !candidate.supports_writes() {
            prop_assert_eq!(res, Err(TransportError::ReadOnlyCarrier(candidate)));
        } else if candidate.security_tier() < min_carrier.security_tier() {
            prop_assert_eq!(
                res,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed: candidate,
                    proposed_tier: candidate.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn store_and_forward_receipt_enforces_revocation_first_then_policy(
        min_carrier in arb_carrier(),
        env_carrier in arb_carrier(),
        is_write in any::<bool>(),
        cap_id in "[a-z0-9_-]{3,12}",
        is_revoked in any::<bool>(),
        extra_revoked in prop::collection::btree_set("[a-z0-9_-]{3,12}", 0..5),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let envelope = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload: "payload".to_owned(),
        };
        let mut revoked = extra_revoked;
        if is_revoked {
            revoked.insert(cap_id.clone());
        } else {
            revoked.remove(&cap_id);
        }

        let res = verify_store_and_forward_receipt(&envelope, &policy, &revoked);
        if is_revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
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
    fn world_join_policy_authorize_join_respects_tier_and_read_only_fallback(
        min_join_carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
        carrier in arb_carrier(),
    ) {
        let policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let res = policy.authorize_join(carrier);
        let min_tier = min_join_carrier.security_tier();
        let tier = carrier.security_tier();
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
    fn serde_json_roundtrip_and_unknown_field_rejection(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        allow_ro in any::<bool>(),
        network in arb_network(),
        thread_id in prop::option::of("[a-z0-9-]{1,10}"),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let p_json = serde_json::to_string(&policy)
            .map_err(|e| TestCaseError::fail(format!("ser policy: {e}")))?;
        let p_dec: AsymmetricRoutePolicy = serde_json::from_str(&p_json)
            .map_err(|e| TestCaseError::fail(format!("de policy: {e}")))?;
        prop_assert_eq!(p_dec, policy);

        let join = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min: allow_ro,
        };
        let j_json = serde_json::to_string(&join)
            .map_err(|e| TestCaseError::fail(format!("ser join: {e}")))?;
        let j_dec: WorldJoinPolicy = serde_json::from_str(&j_json)
            .map_err(|e| TestCaseError::fail(format!("de join: {e}")))?;
        prop_assert_eq!(j_dec, join);

        // Unknown fields must be rejected.
        let mut bad_join: serde_json::Value = serde_json::from_str(&j_json)
            .map_err(|e| TestCaseError::fail(format!("parse val: {e}")))?;
        bad_join["unexpected"] = serde_json::json!(true);
        let bad_join_str = serde_json::to_string(&bad_join)
            .map_err(|e| TestCaseError::fail(format!("ser bad val: {e}")))?;
        prop_assert!(serde_json::from_str::<WorldJoinPolicy>(&bad_join_str).is_err());

        // ExternalChatMessage omits thread_id when None.
        let msg = ExternalChatMessage {
            network,
            external_channel: "general".to_owned(),
            id_channel: "#general".to_owned(),
            author: "alice".to_owned(),
            body: "hello".to_owned(),
            thread_id: thread_id.clone(),
        };
        let m_json = serde_json::to_string(&msg)
            .map_err(|e| TestCaseError::fail(format!("ser msg: {e}")))?;
        prop_assert_eq!(m_json.contains("thread_id"), thread_id.is_some());
        let m_dec: ExternalChatMessage = serde_json::from_str(&m_json)
            .map_err(|e| TestCaseError::fail(format!("de msg: {e}")))?;
        prop_assert_eq!(m_dec, msg);
    }

    #[test]
    fn external_chat_proxy_adapter_preserves_fields(
        net in arb_network(),
        channel in "[a-z0-9_-]{1,16}",
        author in "[a-zA-Z0-9_]{1,16}",
        body in "[a-zA-Z0-9 .,!?]{0,40}",
    ) {
        let adapter = TestChatAdapter { net };
        prop_assert_eq!(adapter.network(), net);
        let msg = adapter.normalize_inbound(&channel, &author, &body);
        prop_assert_eq!(msg.network, net);
        prop_assert_eq!(msg.external_channel, channel);
        prop_assert_eq!(msg.author, author);
        prop_assert_eq!(msg.body, body);
        prop_assert_eq!(msg.thread_id, None);
    }
}
