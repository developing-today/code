#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::{
    DEVICE_ADD_KIND, DEVICE_REVOKE_KIND, Delegate, Pair, Role, friendship_id,
};

#[test]
fn pair_of_canonicalizes_member_order_and_rejects_self_pair() {
    let a = [1u8; 32];
    let b = [2u8; 32];

    assert!(Pair::of(a, a).is_none());

    let ab = Pair::of(a, b).expect("distinct pair");
    let ba = Pair::of(b, a).expect("reversed pair");
    assert_eq!(ab, ba);
    assert_eq!(ab.members(), [a, b]);
}

#[test]
fn friendship_id_is_order_independent_and_counter_sensitive() {
    let a = [3u8; 32];
    let b = [9u8; 32];
    let ab = Pair::of(a, b).unwrap();
    let ba = Pair::of(b, a).unwrap();

    assert_eq!(friendship_id(&ab, 0), friendship_id(&ba, 0));
    assert_ne!(friendship_id(&ab, 0), friendship_id(&ab, 1));
}

#[test]
fn delegate_and_device_kind_constants_are_well_defined() {
    assert_eq!(DEVICE_ADD_KIND, "device.add");
    assert_eq!(DEVICE_REVOKE_KIND, "device.revoke");

    let del = Delegate {
        grantee: [4u8; 32],
        scope: Role::Member,
        can_redelegate: false,
        expires_at: Some(1_800_000_000),
    };
    assert_eq!(del.grantee, [4u8; 32]);
    assert_eq!(del.scope, Role::Member);
    assert!(!del.can_redelegate);
    assert_eq!(del.expires_at, Some(1_800_000_000));
}
