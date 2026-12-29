//! Property-based integration tests for `id_worlds::multi_transport`
//! covering `CarrierKind` tier invariants and serde round-trips,
//! `AsymmetricRoutePolicy` validation and write authorization,
//! `verify_store_and_forward_receipt` revocation precedence, and
//! `WorldJoinPolicy::authorize_join` floor/read-only semantics.

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};
use proptest::prelude::*;

fn carrier_strategy() -> impl Strategy<Value = CarrierKind> {
    prop::sample::select(vec![
        CarrierKind::Gopher,
        CarrierKind::Telnet,
        CarrierKind::SneakernetBundle,
        CarrierKind::GeminiTls,
        CarrierKind::Https,
        CarrierKind::Ssh,
        CarrierKind::IrohQuic,
    ])
}

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

proptest! {
    #[test]
    fn prop_carrier_kind_tier_bounds_write_flag_and_serde_roundtrip(
        carrier in carrier_strategy(),
    ) {
        prop_assert!(carrier.security_tier() <= 3);
        prop_assert_eq!(carrier.supports_writes(), !matches!(carrier, CarrierKind::Gopher));

        let encoded = serde_json::to_string(&carrier);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<CarrierKind, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, carrier);
            }
        }
    }

    #[test]
    fn prop_asymmetric_route_policy_validate_and_authorize_write(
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
        let expected_valid = read_carrier.security_tier() >= min_tier
            && write_carrier.security_tier() >= min_tier
            && write_carrier.supports_writes();
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let auth = policy.authorize_write(req_carrier);
        if !req_carrier.supports_writes() {
            prop_assert_eq!(auth, Err(TransportError::ReadOnlyCarrier(req_carrier)));
        } else if req_carrier.security_tier() < min_tier {
            prop_assert_eq!(
                auth,
                Err(TransportError::CarrierDowngrade {
                    required: min_carrier,
                    required_tier: min_tier,
                    proposed: req_carrier,
                    proposed_tier: req_carrier.security_tier(),
                })
            );
        } else {
            prop_assert_eq!(auth, Ok(()));
        }
    }

    #[test]
    fn prop_store_and_forward_receipt_enforces_revocation_before_tier_and_write(
        min_carrier in carrier_strategy(),
        env_carrier in carrier_strategy(),
        is_write in any::<bool>(),
        revoked in any::<bool>(),
        env_id in id_strategy(),
        cap_id in id_strategy(),
        payload in "[a-zA-Z0-9 _.-]{0,64}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: min_carrier,
            write_carrier: CarrierKind::IrohQuic,
        };
        let envelope = StoreAndForwardEnvelope {
            envelope_id: env_id,
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload,
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert(cap_id.clone());
        }

        let res = verify_store_and_forward_receipt(&envelope, &policy, &revoked_set);
        if revoked {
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
    fn prop_world_join_policy_authorize_join_floor_and_read_only_fallback(
        min_join_carrier in carrier_strategy(),
        allow_read_only_below_min in any::<bool>(),
        carrier in carrier_strategy(),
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
}
