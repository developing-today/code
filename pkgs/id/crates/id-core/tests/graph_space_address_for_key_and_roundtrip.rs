#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::space_binding::{
    ED25519_PUBLIC_KEY_TAG, REDIRECT_VERSION, SPACE_BINDING_DOMAIN, SPACE_BINDING_PROFILE,
    SPACE_REDIRECT_DOMAIN, SpaceAddress,
};

#[test]
fn space_address_constants_and_roundtrip_from_key_array_id_and_bytes() {
    assert_eq!(SPACE_BINDING_PROFILE, "space-binding/v1");
    assert_eq!(SPACE_BINDING_DOMAIN, "id/space-binding");
    assert_eq!(SPACE_REDIRECT_DOMAIN, "id/space-redirect");
    assert_eq!(ED25519_PUBLIC_KEY_TAG, 237);
    assert_eq!(REDIRECT_VERSION, 1);

    let key = SigningKey::from_bytes(&[0x11; 32]);
    let pub_bytes = key.verifying_key().to_bytes();

    let addr = SpaceAddress::for_key(pub_bytes).unwrap();
    assert_eq!(addr.key(), &pub_bytes);
    assert_eq!(addr.array_id().slots().len(), 2);
    assert!(addr.array_id().slots()[0].is_none());
    assert!(addr.array_id().slots()[1].is_some());

    assert_eq!(SpaceAddress::from_array_id(addr.array_id()).unwrap(), addr);
    let raw = addr.to_bytes();
    assert_eq!(SpaceAddress::from_bytes(&raw).unwrap(), addr);
}
