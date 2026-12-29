#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::space_binding::{
    SPACE_BINDING_PROFILE, SPACE_REDIRECT_DOMAIN, SpaceAddress, SpaceRedirect, sign_redirect,
    verify_redirect,
};
use id_core::hash_profile::ProfileDispatch;

#[test]
fn signed_redirect_verifies_offline_and_returns_from_and_to_addresses() {
    let old_key = SigningKey::from_bytes(&[0x51; 32]);
    let new_key = SigningKey::from_bytes(&[0x52; 32]);
    let from = SpaceAddress::for_key(old_key.verifying_key().to_bytes()).unwrap();
    let to = SpaceAddress::for_key(new_key.verifying_key().to_bytes()).unwrap();

    let env = sign_redirect(&old_key, &to, "owner").unwrap();
    assert_eq!(env.body.domain, SPACE_REDIRECT_DOMAIN);
    assert_eq!(env.body.context, SPACE_BINDING_PROFILE);

    let verified = verify_redirect(&env, &ProfileDispatch::default()).unwrap();
    assert_eq!(verified, SpaceRedirect { from, to });
}
