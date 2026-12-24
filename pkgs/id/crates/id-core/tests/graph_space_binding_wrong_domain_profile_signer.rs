#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::space_binding::{
    SPACE_BINDING_DOMAIN, SPACE_BINDING_PROFILE, SpaceAddress, SpaceError, verify_binding,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn make_env(domain: &str, context: &str, payload: Vec<u8>, key: &SigningKey) -> Envelope {
    let body = Body {
        domain: domain.to_owned(),
        context: context.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "tester".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload, key).unwrap()
}

#[test]
fn verify_binding_rejects_wrong_domain_profile_and_foreign_signer() {
    let owner = SigningKey::from_bytes(&[0x41; 32]);
    let other = SigningKey::from_bytes(&[0x42; 32]);
    let owner_addr = SpaceAddress::for_key(owner.verifying_key().to_bytes()).unwrap();
    let dispatch = ProfileDispatch::default();

    let wrong_domain = make_env(
        "id/other",
        SPACE_BINDING_PROFILE,
        owner_addr.to_bytes(),
        &owner,
    );
    assert_eq!(
        verify_binding(&wrong_domain, &dispatch),
        Err(SpaceError::WrongDomain("id/other".to_owned()))
    );

    let wrong_profile = make_env(
        SPACE_BINDING_DOMAIN,
        "space-binding/v2",
        owner_addr.to_bytes(),
        &owner,
    );
    assert_eq!(
        verify_binding(&wrong_profile, &dispatch),
        Err(SpaceError::UnsupportedProfile(
            "space-binding/v2".to_owned()
        ))
    );

    // Valid signature by `other`, but payload names `owner`'s space address.
    let wrong_signer = make_env(
        SPACE_BINDING_DOMAIN,
        SPACE_BINDING_PROFILE,
        owner_addr.to_bytes(),
        &other,
    );
    assert_eq!(
        verify_binding(&wrong_signer, &dispatch),
        Err(SpaceError::WrongSigner)
    );
}
