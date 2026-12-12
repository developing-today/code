#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::space_binding::{
    SPACE_BINDING_PROFILE, SPACE_REDIRECT_DOMAIN, SpaceAddress, SpaceError, sign_redirect,
    verify_redirect,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn sign_raw_redirect(payload: Vec<u8>, key: &SigningKey) -> Envelope {
    let body = Body {
        domain: SPACE_REDIRECT_DOMAIN.to_owned(),
        context: SPACE_BINDING_PROFILE.to_owned(),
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
fn self_redirect_wrong_signer_and_bad_redirect_version_are_rejected() {
    let old_key = SigningKey::from_bytes(&[0x61; 32]);
    let new_key = SigningKey::from_bytes(&[0x62; 32]);
    let from = SpaceAddress::for_key(old_key.verifying_key().to_bytes()).unwrap();
    let to = SpaceAddress::for_key(new_key.verifying_key().to_bytes()).unwrap();
    let dispatch = ProfileDispatch::default();

    assert_eq!(
        sign_redirect(&old_key, &from, "owner"),
        Err(SpaceError::SelfRedirect)
    );

    // Signed by `new_key` instead of `old_key`
    let payload = encode_canonical(&Value::Array(vec![
        Value::UInt(1),
        Value::Bytes(from.to_bytes()),
        Value::Bytes(to.to_bytes()),
    ]))
    .unwrap();
    let wrong_signer_env = sign_raw_redirect(payload, &new_key);
    assert_eq!(
        verify_redirect(&wrong_signer_env, &dispatch),
        Err(SpaceError::WrongSigner)
    );

    // Redirect payload version 2
    let v2_payload = encode_canonical(&Value::Array(vec![
        Value::UInt(2),
        Value::Bytes(from.to_bytes()),
        Value::Bytes(to.to_bytes()),
    ]))
    .unwrap();
    let v2_env = sign_raw_redirect(v2_payload, &old_key);
    assert_eq!(
        verify_redirect(&v2_env, &dispatch),
        Err(SpaceError::UnsupportedProfile(
            "redirect version 2".to_owned()
        ))
    );
}
