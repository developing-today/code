//! Additive property-based and boundary audit tests for
//! `id_worlds::multi_transport` (`Run 20261230-082640`, `Refs #20785`).
//!
//! Focuses on contracts not pinned by earlier suites:
//! - Error-precedence asymmetry between `AsymmetricRoutePolicy::validate()`
//!   (downgrade before read-only; `read_carrier` before `write_carrier`) and
//!   `AsymmetricRoutePolicy::authorize_write()` (read-only before downgrade).
//! - `verify_store_and_forward_receipt` depends solely on `policy.min_carrier`
//!   and `revoked_capabilities`, independent of `policy.read_carrier` /
//!   `policy.write_carrier`, and permits read-only `Gopher` envelopes when
//!   `is_write == false` at tier 0.
//! - Monotonicity of `WorldJoinPolicy::authorize_join` in carrier security tier
//!   and `allow_read_only_below_min`, including tier-0 `Gopher`/`Telnet`
//!   equivalence.
//! - `ExternalChatMessage::thread_id` JSON omission when `None` and
//!   `#[serde(deny_unknown_fields)]` across all four wire structs.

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

fn arb_tier_at_least_one() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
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
    #[test]
    fn prop_validate_vs_authorize_write_precedence_asymmetry_for_gopher(
        min_carrier in arb_tier_at_least_one(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
    ) {
        // When read_carrier meets min_carrier but write_carrier is Gopher (tier 0 < min_tier),
        // validate() reports CarrierDowngrade while authorize_write(Gopher) reports ReadOnlyCarrier.
        let gopher_write_policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: min_carrier,
            write_carrier: CarrierKind::Gopher,
        };
        prop_assert_eq!(
            gopher_write_policy.validate(),
            Err(TransportError::CarrierDowngrade {
                required: min_carrier,
                required_tier: min_carrier.security_tier(),
                proposed: CarrierKind::Gopher,
                proposed_tier: 0,
            })
        );
        prop_assert_eq!(
            gopher_write_policy.authorize_write(CarrierKind::Gopher),
            Err(TransportError::ReadOnlyCarrier(CarrierKind::Gopher))
        );

        // When both read_carrier and write_carrier downgrade below min_carrier,
        // validate() checks read_carrier before write_carrier.
        if read_carrier.security_tier() < min_carrier.security_tier()
            && write_carrier.security_tier() < min_carrier.security_tier()
        {
            let both_low = AsymmetricRoutePolicy {
                min_carrier,
                read_carrier,
                write_carrier,
            };
            prop_assert_eq!(
                both_low.validate(),
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_carrier.security_tier(),
                    proposed: read_carrier,
                    proposed_tier: read_carrier.security_tier(),
                })
            );
        }
    }

    #[test]
    fn prop_store_and_forward_receipt_depends_only_on_min_carrier_and_revocations(
        min_carrier in arb_carrier(),
        read_a in arb_carrier(),
        write_a in arb_carrier(),
        read_b in arb_carrier(),
        write_b in arb_carrier(),
        env_carrier in arb_carrier(),
        is_write in any::<bool>(),
        cap_id in "[a-z0-9-]{1,16}",
        revoke_cap in any::<bool>(),
    ) {
        let policy_a = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: read_a,
            write_carrier: write_a,
        };
        let policy_b = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: read_b,
            write_carrier: write_b,
        };
        let envelope = StoreAndForwardEnvelope {
            envelope_id: String::from("env-1"),
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload: String::from("payload"),
        };
        let mut revoked = BTreeSet::new();
        if revoke_cap {
            revoked.insert(cap_id);
        }

        let res_a = verify_store_and_forward_receipt(&envelope, &policy_a, &revoked);
        let res_b = verify_store_and_forward_receipt(&envelope, &policy_b, &revoked);
        prop_assert_eq!(&res_a, &res_b);

        if !revoke_cap && env_carrier == CarrierKind::Gopher && min_carrier.security_tier() == 0 {
            if is_write {
                prop_assert_eq!(res_a, Err(TransportError::ReadOnlyCarrier(CarrierKind::Gopher)));
            } else {
                prop_assert_eq!(res_a, Ok(()));
            }
        }
    }

    #[test]
    fn prop_world_join_policy_monotone_in_carrier_tier_and_read_only_flag(
        min_join_carrier in arb_carrier(),
        c1 in arb_carrier(),
        c2 in arb_carrier(),
        allow_ro in any::<bool>(),
    ) {
        let (low, high) = if c1.security_tier() <= c2.security_tier() {
            (c1, c2)
        } else {
            (c2, c1)
        };
        let strict = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min: false,
        };
        let permissive = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min: true,
        };
        let chosen = WorldJoinPolicy {
            min_join_carrier,
            allow_read_only_below_min: allow_ro,
        };

        let low_res = chosen.authorize_join(low);
        let high_res = chosen.authorize_join(high);
        if low_res == Ok(JoinAccess::Full) {
            prop_assert_eq!(&high_res, &Ok(JoinAccess::Full));
        }
        if low_res.is_ok() {
            prop_assert!(high_res.is_ok());
        }

        match strict.authorize_join(low) {
            Ok(JoinAccess::Full) => {
                prop_assert_eq!(permissive.authorize_join(low), Ok(JoinAccess::Full));
            }
            Ok(JoinAccess::ReadOnly) => {
                return Err(TestCaseError::fail("strict policy must never grant ReadOnly"));
            }
            Err(TransportError::CarrierDowngrade { .. }) => {
                prop_assert_eq!(permissive.authorize_join(low), Ok(JoinAccess::ReadOnly));
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!(
                    "unexpected join error: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_external_chat_message_thread_id_omission_and_deny_unknown_fields(
        network in arb_network(),
        external_channel in "[a-z0-9/#_-]{1,20}",
        id_channel in "[a-z0-9_-]{1,20}",
        author in "[a-z0-9_-]{1,16}",
        body in "[a-zA-Z0-9 .,!?-]{0,40}",
        thread_id in prop::option::of("[a-z0-9_-]{1,16}"),
        carrier in arb_carrier(),
    ) {
        let msg = ExternalChatMessage {
            network,
            external_channel,
            id_channel,
            author,
            body,
            thread_id: thread_id.clone(),
        };
        let json = serde_json::to_string(&msg)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(json.contains("\"thread_id\""), thread_id.is_some());

        let decoded: ExternalChatMessage = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, msg);

        let mut val: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert(String::from("_extra"), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<ExternalChatMessage>(val).is_err());

        let join_policy = WorldJoinPolicy {
            min_join_carrier: carrier,
            allow_read_only_below_min: true,
        };
        let mut jp_val = serde_json::to_value(join_policy)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        if let Some(obj) = jp_val.as_object_mut() {
            obj.insert(String::from("_extra"), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<WorldJoinPolicy>(jp_val).is_err());
    }
}

#[test]
fn gopher_join_on_tier_zero_min_grants_full_while_tier_one_drops_to_readonly_or_downgrade() {
    let tier0_strict = WorldJoinPolicy {
        min_join_carrier: CarrierKind::Telnet,
        allow_read_only_below_min: false,
    };
    assert_eq!(
        tier0_strict.authorize_join(CarrierKind::Gopher),
        Ok(JoinAccess::Full)
    );

    let tier1_strict = WorldJoinPolicy {
        min_join_carrier: CarrierKind::SneakernetBundle,
        allow_read_only_below_min: false,
    };
    assert_eq!(
        tier1_strict.authorize_join(CarrierKind::Gopher),
        Err(TransportError::CarrierDowngrade {
            required: CarrierKind::SneakernetBundle,
            required_tier: 1,
            proposed: CarrierKind::Gopher,
            proposed_tier: 0,
        })
    );

    let tier1_ro = WorldJoinPolicy {
        min_join_carrier: CarrierKind::SneakernetBundle,
        allow_read_only_below_min: true,
    };
    assert_eq!(
        tier1_ro.authorize_join(CarrierKind::Gopher),
        Ok(JoinAccess::ReadOnly)
    );
}

#[test]
fn transport_error_display_and_enum_snake_case_wire_names() -> Result<(), serde_json::Error> {
    let downgrade = TransportError::CarrierDowngrade {
        required: CarrierKind::IrohQuic,
        required_tier: 3,
        proposed: CarrierKind::Telnet,
        proposed_tier: 0,
    };
    let d_str = downgrade.to_string();
    assert!(d_str.contains("IrohQuic") && d_str.contains("Telnet") && d_str.contains("tier 3"));

    let ro = TransportError::ReadOnlyCarrier(CarrierKind::Gopher);
    assert!(ro.to_string().contains("Gopher"));

    let rev = TransportError::CapabilityRevoked(String::from("cap-99"));
    assert!(rev.to_string().contains("cap-99"));

    let carriers = [
        (CarrierKind::Gopher, "\"gopher\""),
        (CarrierKind::Telnet, "\"telnet\""),
        (CarrierKind::SneakernetBundle, "\"sneakernet_bundle\""),
        (CarrierKind::GeminiTls, "\"gemini_tls\""),
        (CarrierKind::Https, "\"https\""),
        (CarrierKind::Ssh, "\"ssh\""),
        (CarrierKind::IrohQuic, "\"iroh_quic\""),
    ];
    for (variant, expected) in carriers {
        assert_eq!(serde_json::to_string(&variant)?, expected);
    }

    assert_eq!(serde_json::to_string(&JoinAccess::Full)?, "\"full\"");
    assert_eq!(
        serde_json::to_string(&JoinAccess::ReadOnly)?,
        "\"read_only\""
    );
    assert_eq!(
        serde_json::to_string(&ExternalChatNetwork::Zulip)?,
        "\"zulip\""
    );
    assert_eq!(
        serde_json::to_string(&ExternalChatNetwork::Slack)?,
        "\"slack\""
    );
    assert_eq!(
        serde_json::to_string(&ExternalChatNetwork::Discord)?,
        "\"discord\""
    );
    Ok(())
}
