#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::space_binding::{
    SPACE_BINDING_DOMAIN, SPACE_BINDING_PROFILE, SpaceAddress, sign_binding, verify_binding,
};
use id_core::hash_profile::ProfileDispatch;

#[test]
fn signed_binding_verifies_offline_and_returns_expected_address() {
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let expected = SpaceAddress::for_key(key.verifying_key().to_bytes()).unwrap();
    let env = sign_binding(&key, "alice").unwrap();

    assert_eq!(env.body.domain, SPACE_BINDING_DOMAIN);
    assert_eq!(env.body.context, SPACE_BINDING_PROFILE);
    assert_eq!(env.body.signer_id, "alice");
    assert_eq!(env.body.key, *expected.key());

    let verified = verify_binding(&env, &ProfileDispatch::default()).unwrap();
    assert_eq!(verified, expected);
}
