#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::{DEVICE_ADD_KIND, DEVICE_REVOKE_KIND, Delegate, Role};

#[test]
fn device_kind_constants_match_contract() {
    assert_eq!(DEVICE_ADD_KIND, "device.add");
    assert_eq!(DEVICE_REVOKE_KIND, "device.revoke");
}

#[test]
fn role_ordering_is_strictly_ascending_from_pull_to_admin() {
    assert!(Role::Pull < Role::Read);
    assert!(Role::Read < Role::Write);
    assert!(Role::Write < Role::Manage);
    assert!(Role::Manage < Role::Admin);
}

#[test]
fn role_and_delegate_roundtrip_fields_and_serde() {
    for role in [
        Role::Pull,
        Role::Read,
        Role::Write,
        Role::Manage,
        Role::Admin,
    ] {
        let json = serde_json::to_string(&role).unwrap();
        let back: Role = serde_json::from_str(&json).unwrap();
        assert_eq!(back, role);
    }

    let delegate = Delegate {
        grantee: [0x42; 32],
        scope: Role::Write,
        can_redelegate: false,
        expires_at: Some(9_999),
    };
    assert_eq!(delegate.scope, Role::Write);
    assert!(!delegate.can_redelegate);
    assert_eq!(delegate.expires_at, Some(9_999));
}
