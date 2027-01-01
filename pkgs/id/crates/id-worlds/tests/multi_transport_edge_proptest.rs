//! Deep edge-case property-based tests for [`id_worlds::multi_transport`].
//!
//! Exercises the exact precedence contract between
//! `AsymmetricRoutePolicy::validate` and `AsymmetricRoutePolicy::authorize_write`,
//! same-tier carrier substitution equivalence, read-only `WorldJoinPolicy`
//! boundary behavior, `TransportError` display formatting, unrelated revocation
//! isolation, and strict `serde` wire-name / missing-field / unknown-field checks.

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

fn arb_same_tier_pair() -> impl Strategy<Value = (CarrierKind, CarrierKind)> {
    prop_oneof![
        Just((CarrierKind::Gopher, CarrierKind::Telnet)),
        Just((CarrierKind::Telnet, CarrierKind::Gopher)),
        Just((CarrierKind::GeminiTls, CarrierKind::Https)),
        Just((CarrierKind::Https, CarrierKind::GeminiTls)),
        Just((CarrierKind::Ssh, CarrierKind::IrohQuic)),
        Just((CarrierKind::IrohQuic, CarrierKind::Ssh)),
    ]
}

proptest! {
    #[test]
    fn validate_vs_authorize_write_precedence_and_display_contract(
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
        let validate_res = policy.validate();
        let write_res = policy.authorize_write(write_carrier);

        // validate() checks read_carrier tier, then write_carrier tier, then write_carrier writability.
        if read_carrier.security_tier() < min_tier {
            let expected = TransportError::CarrierDowngrade {
                required: min_carrier,
                required_tier: min_tier,
                proposed: read_carrier,
                proposed_tier: read_carrier.security_tier(),
            };
            prop_assert_eq!(validate_res.clone(), Err(expected.clone()));
            let rendered = expected.to_string();
            // Hoisted: format captures cannot expand inside prop_assert!.
            let min_name = format!("{min_carrier:?}");
            let read_name = format!("{read_carrier:?}");
            prop_assert!(rendered.contains(&min_name));
            prop_assert!(rendered.contains(&read_name));
        } else if write_carrier.security_tier() < min_tier {
            let expected = TransportError::CarrierDowngrade {
                required: min_carrier,
                required_tier: min_tier,
                proposed: write_carrier,
                proposed_tier: write_carrier.security_tier(),
            };
            prop_assert_eq!(validate_res.clone(), Err(expected));
        } else if !write_carrier.supports_writes() {
            prop_assert_eq!(
                validate_res.clone(),
                Err(TransportError::ReadOnlyCarrier(write_carrier))
            );
        } else {
            prop_assert_eq!(validate_res.clone(), Ok(()));
        }

        // authorize_write() checks writability before tier downgrade: when min_tier > 0
        // and write_carrier is Gopher (tier 0, read-only), authorize_write returns ReadOnlyCarrier
        // while validate returns CarrierDowngrade (for read_carrier or write_carrier).
        if write_carrier == CarrierKind::Gopher {
            prop_assert_eq!(
                write_res,
                Err(TransportError::ReadOnlyCarrier(CarrierKind::Gopher))
            );
            let msg = TransportError::ReadOnlyCarrier(CarrierKind::Gopher).to_string();
            prop_assert!(msg.contains("Gopher"));
            if min_tier > 0 {
                // Hoisted: struct-pattern braces break prop_assert!'s
                // format-string stringification.
                let downgrade = matches!(
                    validate_res,
                    Err(TransportError::CarrierDowngrade { .. })
                );
                prop_assert!(downgrade);
            }
        }
    }

    #[test]
    fn same_tier_substitution_preserves_join_and_read_receipt_decisions(
        (c1, c2) in arb_same_tier_pair(),
        other in arb_carrier(),
        allow_ro in any::<bool>(),
        route_read in arb_carrier(),
        route_write in arb_carrier(),
    ) {
        prop_assert_eq!(c1.security_tier(), c2.security_tier());

        // Swapping same-tier carriers in WorldJoinPolicy preserves Ok(JoinAccess) vs Err(CarrierDowngrade).
        let p1 = WorldJoinPolicy {
            min_join_carrier: c1,
            allow_read_only_below_min: allow_ro,
        };
        let p2 = WorldJoinPolicy {
            min_join_carrier: c2,
            allow_read_only_below_min: allow_ro,
        };
        let r1 = p1.authorize_join(other);
        let r2 = p2.authorize_join(other);
        prop_assert_eq!(r1.is_ok(), r2.is_ok());
        if let (Ok(a1), Ok(a2)) = (&r1, &r2) {
            prop_assert_eq!(a1, a2);
        }

        // Swapping same-tier arriving carriers preserves outcome.
        let p_other = WorldJoinPolicy {
            min_join_carrier: other,
            allow_read_only_below_min: allow_ro,
        };
        let j1 = p_other.authorize_join(c1);
        let j2 = p_other.authorize_join(c2);
        prop_assert_eq!(j1.is_ok(), j2.is_ok());
        if let (Ok(a1), Ok(a2)) = (&j1, &j2) {
            prop_assert_eq!(a1, a2);
        }

        // Pin current boundary: tier-0 minimum grants JoinAccess::Full even for Gopher.
        if other.security_tier() == 0 {
            prop_assert_eq!(p_other.authorize_join(CarrierKind::Gopher), Ok(JoinAccess::Full));
        }

        // Read-only receipt check depends only on min_carrier tier, independent of read/write_carrier fields.
        let route_a = AsymmetricRoutePolicy {
            min_carrier: c1,
            read_carrier: route_read,
            write_carrier: route_write,
        };
        let route_b = AsymmetricRoutePolicy {
            min_carrier: c2,
            read_carrier: CarrierKind::Gopher,
            write_carrier: CarrierKind::Gopher,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id: "env-ro".to_owned(),
            capability_id: "cap-ro".to_owned(),
            carrier: other,
            is_write: false,
            payload: String::new(),
        };
        let empty = BTreeSet::new();
        prop_assert_eq!(
            verify_store_and_forward_receipt(&env, &route_a, &empty).is_ok(),
            verify_store_and_forward_receipt(&env, &route_b, &empty).is_ok()
        );
    }

    #[test]
    fn receipt_revocation_precedence_display_and_unrelated_isolation(
        min_carrier in arb_carrier(),
        carrier in arb_carrier(),
        is_write in any::<bool>(),
        cap_id in "[a-z0-9_-]{3,16}",
        suffix in "[a-z0-9]{1,4}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        };
        let env = StoreAndForwardEnvelope {
            envelope_id: "env-rev".to_owned(),
            capability_id: cap_id.clone(),
            carrier,
            is_write,
            payload: "payload".to_owned(),
        };

        // Direct revocation always wins over downgrade and read-only checks.
        let mut exact_revoked = BTreeSet::new();
        exact_revoked.insert(cap_id.clone());
        let err_res = verify_store_and_forward_receipt(&env, &policy, &exact_revoked);
        prop_assert_eq!(err_res, Err(TransportError::CapabilityRevoked(cap_id.clone())));
        let rendered = TransportError::CapabilityRevoked(cap_id.clone()).to_string();
        prop_assert!(rendered.contains(&cap_id));

        // Superstring/prefixed unrelated capability IDs never falsely trigger revocation.
        let mut unrelated = BTreeSet::new();
        unrelated.insert(format!("{cap_id}-{suffix}"));
        unrelated.insert(format!("{suffix}-{cap_id}"));
        let res = verify_store_and_forward_receipt(&env, &policy, &unrelated);
        prop_assert!(!matches!(res, Err(TransportError::CapabilityRevoked(_))));
    }

    #[test]
    fn strict_serde_wire_names_missing_fields_and_unknown_field_rejection(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        is_write in any::<bool>(),
        network in arb_network(),
        body in "[\\PC]{0,32}",
        extra_key in "[a-z]{4,10}",
    ) {
        prop_assume!(
            !matches!(
                extra_key.as_str(),
                "min_carrier"
                    | "read_carrier"
                    | "write_carrier"
                    | "envelope_id"
                    | "capability_id"
                    | "carrier"
                    | "is_write"
                    | "payload"
                    | "min_join_carrier"
                    | "allow_read_only_below_min"
                    | "network"
                    | "external_channel"
                    | "id_channel"
                    | "author"
                    | "body"
                    | "thread_id"
            )
        );

        // Enum snake_case wire format check.
        let c_json = serde_json::to_string(&min_carrier)
            .map_err(|e| TestCaseError::fail(format!("ser carrier: {e}")))?;
        prop_assert!(c_json.chars().all(|ch| !ch.is_ascii_uppercase()));
        prop_assert!(serde_json::from_str::<CarrierKind>("\"unknown_carrier\"").is_err());
        prop_assert!(serde_json::from_str::<JoinAccess>("\"admin\"").is_err());
        prop_assert!(serde_json::from_str::<ExternalChatNetwork>("\"irc\"").is_err());

        // AsymmetricRoutePolicy: missing field & unknown field rejected.
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let mut p_val = serde_json::to_value(&policy)
            .map_err(|e| TestCaseError::fail(format!("to_value policy: {e}")))?;
        let mut p_missing = p_val.clone();
        if let Some(obj) = p_missing.as_object_mut() {
            obj.remove("write_carrier");
        }
        prop_assert!(serde_json::from_value::<AsymmetricRoutePolicy>(p_missing).is_err());
        p_val[&extra_key] = serde_json::json!(1);
        prop_assert!(serde_json::from_value::<AsymmetricRoutePolicy>(p_val).is_err());

        // StoreAndForwardEnvelope: missing field & unknown field rejected.
        let env = StoreAndForwardEnvelope {
            envelope_id: "e1".to_owned(),
            capability_id: "c1".to_owned(),
            carrier: read_carrier,
            is_write,
            payload: body.clone(),
        };
        let mut e_val = serde_json::to_value(&env)
            .map_err(|e| TestCaseError::fail(format!("to_value env: {e}")))?;
        let mut e_missing = e_val.clone();
        if let Some(obj) = e_missing.as_object_mut() {
            obj.remove("capability_id");
        }
        prop_assert!(serde_json::from_value::<StoreAndForwardEnvelope>(e_missing).is_err());
        e_val[&extra_key] = serde_json::json!(true);
        prop_assert!(serde_json::from_value::<StoreAndForwardEnvelope>(e_val).is_err());

        // ExternalChatMessage: Some("") retains thread_id key; None omits it; missing body rejected.
        let msg_empty_thread = ExternalChatMessage {
            network,
            external_channel: "ch".to_owned(),
            id_channel: "#ch".to_owned(),
            author: "bob".to_owned(),
            body,
            thread_id: Some(String::new()),
        };
        let m_json = serde_json::to_string(&msg_empty_thread)
            .map_err(|e| TestCaseError::fail(format!("ser msg: {e}")))?;
        prop_assert!(m_json.contains("\"thread_id\":\"\""));
        let m_rt: ExternalChatMessage = serde_json::from_str(&m_json)
            .map_err(|e| TestCaseError::fail(format!("de msg: {e}")))?;
        // By reference: ExternalChatMessage is not Copy and m_rt is
        // borrowed again below.
        prop_assert_eq!(&m_rt, &msg_empty_thread);

        let mut m_val = serde_json::to_value(&m_rt)
            .map_err(|e| TestCaseError::fail(format!("to_value msg: {e}")))?;
        let mut m_missing = m_val.clone();
        if let Some(obj) = m_missing.as_object_mut() {
            obj.remove("body");
        }
        prop_assert!(serde_json::from_value::<ExternalChatMessage>(m_missing).is_err());
        m_val[&extra_key] = serde_json::json!("bad");
        prop_assert!(serde_json::from_value::<ExternalChatMessage>(m_val).is_err());
    }
}
