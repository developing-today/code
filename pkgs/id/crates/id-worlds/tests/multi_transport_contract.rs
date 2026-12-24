#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, WorldJoinPolicy,
    verify_store_and_forward_receipt,
};

#[test]
fn transport_route_join_and_store_and_forward_policies() {
    assert!(CarrierKind::IrohQuic.security_tier() > CarrierKind::Gopher.security_tier());
    assert!(!CarrierKind::Gopher.supports_writes());
    assert!(CarrierKind::IrohQuic.supports_writes());

    let policy = AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::IrohQuic,
    };
    policy.validate().unwrap();
    policy.authorize_write(CarrierKind::IrohQuic).unwrap();
    assert!(policy.authorize_write(CarrierKind::Gopher).is_err());

    let env = StoreAndForwardEnvelope {
        envelope_id: "env-1".to_owned(),
        capability_id: "cap-1".to_owned(),
        carrier: CarrierKind::IrohQuic,
        is_write: true,
        payload: "hello".to_owned(),
    };
    let mut revoked = BTreeSet::new();
    verify_store_and_forward_receipt(&env, &policy, &revoked).unwrap();
    revoked.insert("cap-1".to_owned());
    assert!(verify_store_and_forward_receipt(&env, &policy, &revoked).is_err());

    let join = WorldJoinPolicy {
        min_join_carrier: CarrierKind::Ssh,
        allow_read_only_below_min: true,
    };
    assert_eq!(
        join.authorize_join(CarrierKind::IrohQuic).unwrap(),
        JoinAccess::Full
    );
    assert_eq!(
        join.authorize_join(CarrierKind::Gopher).unwrap(),
        JoinAccess::ReadOnly
    );
}
