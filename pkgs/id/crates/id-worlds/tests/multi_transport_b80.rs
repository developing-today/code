#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};

#[test]
fn enforces_carrier_tiers_asymmetric_routes_and_revocations() {
    assert!(CarrierKind::IrohQuic.security_tier() > CarrierKind::Gopher.security_tier());
    assert!(!CarrierKind::Gopher.supports_writes());
    assert!(CarrierKind::IrohQuic.supports_writes());

    let policy = AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::IrohQuic,
    };
    policy.validate().unwrap();
    assert!(policy.authorize_write(CarrierKind::IrohQuic).is_ok());
    assert!(matches!(
        policy.authorize_write(CarrierKind::Gopher),
        Err(TransportError::ReadOnlyCarrier(CarrierKind::Gopher))
    ));

    let env = StoreAndForwardEnvelope {
        envelope_id: "env-1".to_owned(),
        capability_id: "cap-1".to_owned(),
        carrier: CarrierKind::IrohQuic,
        is_write: true,
        payload: "hello".to_owned(),
    };
    let empty = BTreeSet::new();
    verify_store_and_forward_receipt(&env, &policy, &empty).unwrap();

    let revoked = BTreeSet::from(["cap-1".to_owned()]);
    assert!(matches!(
        verify_store_and_forward_receipt(&env, &policy, &revoked),
        Err(TransportError::CapabilityRevoked(_))
    ));
}

#[test]
fn world_join_policy_handles_read_only_fallback_and_downgrade_refusal() {
    let allow_ro = WorldJoinPolicy {
        min_join_carrier: CarrierKind::Https,
        allow_read_only_below_min: true,
    };
    assert_eq!(
        allow_ro.authorize_join(CarrierKind::IrohQuic).unwrap(),
        JoinAccess::Full
    );
    assert_eq!(
        allow_ro.authorize_join(CarrierKind::Telnet).unwrap(),
        JoinAccess::ReadOnly
    );

    let strict = WorldJoinPolicy {
        min_join_carrier: CarrierKind::Ssh,
        allow_read_only_below_min: false,
    };
    assert!(matches!(
        strict.authorize_join(CarrierKind::Telnet),
        Err(TransportError::CarrierDowngrade { .. })
    ));
}
