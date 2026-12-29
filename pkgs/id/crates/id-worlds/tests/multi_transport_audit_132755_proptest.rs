//! Deep property-based invariants for `id_worlds::multi_transport`:
//! carrier tier monotonicity, validate-vs-authorize_write error precedence,
//! store-and-forward receipt revocation precedence, `WorldJoinPolicy`, and
//! `#[serde(deny_unknown_fields)]` enforcement.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/multi_transport.rs`.
//! Refs #20785.

#![allow(missing_docs)]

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn carrier_ordering_is_monotonic_with_security_tier(
        a in carrier_strategy(),
        b in carrier_strategy(),
    ) {
        if a <= b {
            prop_assert!(a.security_tier() <= b.security_tier());
        }
        prop_assert_eq!(a.supports_writes(), a != CarrierKind::Gopher);
    }

    #[test]
    fn asymmetric_route_policy_validate_and_authorize_write_invariants(
        min_carrier in carrier_strategy(),
        read_carrier in carrier_strategy(),
        write_carrier in carrier_strategy(),
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let min_tier = min_carrier.security_tier();
        let read_tier = read_carrier.security_tier();
        let write_tier = write_carrier.security_tier();

        let validated = policy.validate();
        if read_tier < min_tier {
            prop_assert_eq!(
                validated,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: read_carrier,
                    proposed_tier: read_tier,
                })
            );
        } else if write_tier < min_tier {
            prop_assert_eq!(
                validated,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: write_carrier,
                    proposed_tier: write_tier,
                })
            );
        } else if !write_carrier.supports_writes() {
            prop_assert_eq!(validated, Err(TransportError::ReadOnlyCarrier(write_carrier)));
        } else {
            prop_assert!(validated.is_ok());
        }

        // authorize_write checks read-only carrier before security tier.
        let auth = policy.authorize_write(write_carrier);
        if !write_carrier.supports_writes() {
            prop_assert_eq!(auth, Err(TransportError::ReadOnlyCarrier(write_carrier)));
        } else if write_tier < min_tier {
            prop_assert_eq!(
                auth,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: write_carrier,
                    proposed_tier: write_tier,
                })
            );
        } else {
            prop_assert!(auth.is_ok());
        }
    }

    #[test]
    fn store_and_forward_receipt_revocation_takes_strict_precedence(
        min_carrier in carrier_strategy(),
        carrier in carrier_strategy(),
        is_write in any::<bool>(),
        revoked in any::<bool>(),
        envelope_id in "[a-z0-9_-]{1,16}",
        cap_id in "[a-z0-9_-]{1,16}",
        payload in "[a-zA-Z0-9 _.-]{0,32}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: min_carrier,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id,
            capability_id: cap_id.clone(),
            carrier,
            is_write,
            payload,
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert(cap_id.clone());
        }

        let res = verify_store_and_forward_receipt(&env, &policy, &revoked_set);
        if revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
        } else if is_write && !carrier.supports_writes() {
            prop_assert_eq!(res, Err(TransportError::ReadOnlyCarrier(carrier)));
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
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn world_join_policy_and_serde_deny_unknown_fields_roundtrip(
        min_join_carrier in carrier_strategy(),
        proposed in carrier_strategy(),
        allow_read_only_below_min in any::<bool>(),
        network in network_strategy(),
        external_channel in "[a-z0-9/_-]{1,16}",
        id_channel in "[a-z0-9_-]{1,16}",
        author in "[a-zA-Z0-9_-]{1,16}",
        body in "[a-zA-Z0-9 .,!?-]{0,32}",
        thread_id in proptest::option::of("[a-z0-9_-]{1,12}"),
    ) {
        let join_policy = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min,
        };
        let decision = join_policy.authorize_join(proposed);
        if proposed.security_tier() >= min_join_carrier.security_tier() {
            prop_assert_eq!(decision, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(decision, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert_eq!(
                decision,
                Err(TransportError::CarrierDowngrade {
                    required: min_join_carrier,
                    required_tier: min_join_carrier.security_tier(),
                    proposed,
                    proposed_tier: proposed.security_tier(),
                })
            );
        }

        // JSON round-trip and deny_unknown_fields for WorldJoinPolicy.
        let jp_json = serde_json::to_string(&join_policy);
        prop_assert!(jp_json.is_ok());
        if let Ok(s) = jp_json {
            let back: Result<WorldJoinPolicy, _> = serde_json::from_str(&s);
            prop_assert_eq!(back.ok(), Some(join_policy));
        }
        let mut bad_jp = serde_json::to_value(join_policy).unwrap_or_default();
        if let Some(obj) = bad_jp.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<WorldJoinPolicy>(bad_jp).is_err());

        // JSON round-trip and deny_unknown_fields for ExternalChatMessage.
        let msg = ExternalChatMessage {
            network,
            external_channel,
            id_channel,
            author,
            body,
            thread_id,
        };
        let msg_json = serde_json::to_string(&msg);
        prop_assert!(msg_json.is_ok());
        if let Ok(s) = msg_json {
            let back: Result<ExternalChatMessage, _> = serde_json::from_str(&s);
            prop_assert_eq!(back.ok(), Some(msg.clone()));
        }
        let mut bad_msg = serde_json::to_value(&msg).unwrap_or_default();
        if let Some(obj) = bad_msg.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExternalChatMessage>(bad_msg).is_err());
    }
}
