//! Spec-derived test table for `id_core::graph::space_binding` (#20793, #20785).
//!
//! Covers space-binding constants, error class taxonomy, signer-bound
//! `SpaceAddress` round-trips and malformed rejections, offline binding
//! verification, and offline redirect verification including self-redirect
//! and wrong-signer rejections.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::space_binding::{
    ED25519_PUBLIC_KEY_TAG, REDIRECT_VERSION, SPACE_BINDING_DOMAIN, SPACE_BINDING_PROFILE,
    SPACE_REDIRECT_DOMAIN, SpaceAddress, SpaceError, SpaceRedirect, sign_binding, sign_redirect,
    verify_binding, verify_redirect,
};
use id_core::graph::term::Term;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ArrayId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn space_binding_constants_and_error_class_table() {
    assert_eq!(SPACE_BINDING_PROFILE, "space-binding/v1");
    assert_eq!(SPACE_BINDING_DOMAIN, "id/space-binding");
    assert_eq!(SPACE_REDIRECT_DOMAIN, "id/space-redirect");
    assert_eq!(ED25519_PUBLIC_KEY_TAG, 237);
    assert_eq!(REDIRECT_VERSION, 1);

    let cases: [(SpaceError, &str); 8] = [
        (SpaceError::Malformed("bad"), "malformed"),
        (SpaceError::WrongPosition, "malformed"),
        (SpaceError::InvalidKey, "malformed"),
        (SpaceError::UnsupportedKeyType(999), "unsupported"),
        (
            SpaceError::UnsupportedProfile("v2".to_owned()),
            "unsupported",
        ),
        (SpaceError::WrongDomain("other".to_owned()), "wrong_domain"),
        (SpaceError::WrongSigner, "wrong_signer"),
        (SpaceError::SelfRedirect, "invalid_redirect"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn space_address_round_trip_and_malformed_rejection_table() {
    let key = signing_key(11);
    let pk = key.verifying_key().to_bytes();
    let addr = SpaceAddress::for_key(pk).unwrap();
    assert_eq!(addr.key(), &pk);
    assert_eq!(SpaceAddress::from_array_id(addr.array_id()).unwrap(), addr);
    assert_eq!(SpaceAddress::from_bytes(&addr.to_bytes()).unwrap(), addr);

    // Weak all-zero public key must be rejected.
    assert_eq!(
        SpaceAddress::for_key([0u8; 32]).unwrap_err(),
        SpaceError::InvalidKey
    );

    // Wrong slot position: [Some(bytes), None] instead of [None, Some(key)].
    let wrong_pos = ArrayId::new(vec![Some(vec![1u8; 4]), None]).unwrap();
    assert_eq!(
        SpaceAddress::from_array_id(&wrong_pos).unwrap_err(),
        SpaceError::WrongPosition
    );

    // Wrong typed-byte tag in slot 1.
    let bad_tag_bytes = Term::typed(999, pk.to_vec()).to_bytes().unwrap();
    let bad_tag_arr = ArrayId::new(vec![None, Some(bad_tag_bytes)]).unwrap();
    assert_eq!(
        SpaceAddress::from_array_id(&bad_tag_arr).unwrap_err(),
        SpaceError::UnsupportedKeyType(999)
    );
}

#[test]
fn space_binding_sign_verify_and_tamper_rejections() {
    let dispatch = ProfileDispatch::default();
    let k1 = signing_key(1);
    let k2 = signing_key(2);

    let env = sign_binding(&k1, "signer-1").unwrap();
    let verified = verify_binding(&env, &dispatch).unwrap();
    assert_eq!(verified.key(), &k1.verifying_key().to_bytes());

    // Wrong domain.
    let mut wrong_domain = env.clone();
    wrong_domain.body.domain = "id/other".to_owned();
    assert_eq!(
        verify_binding(&wrong_domain, &dispatch).unwrap_err(),
        SpaceError::WrongDomain("id/other".to_owned())
    );

    // Wrong profile/context.
    let mut wrong_ctx = env;
    wrong_ctx.body.context = "space-binding/v99".to_owned();
    assert_eq!(
        verify_binding(&wrong_ctx, &dispatch).unwrap_err(),
        SpaceError::UnsupportedProfile("space-binding/v99".to_owned())
    );

    // Binding for k1's address signed by k2 must fail with WrongSigner.
    let payload = verified.to_bytes();
    let body = Body {
        domain: SPACE_BINDING_DOMAIN.to_owned(),
        context: SPACE_BINDING_PROFILE.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "impostor".to_owned(),
        key: k2.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let forged = Envelope::sign(body, payload, &k2).unwrap();
    assert_eq!(
        verify_binding(&forged, &dispatch).unwrap_err(),
        SpaceError::WrongSigner
    );
}

#[test]
fn space_redirect_sign_verify_self_redirect_and_wrong_signer() {
    let dispatch = ProfileDispatch::default();
    let old_key = signing_key(21);
    let new_key = signing_key(22);
    let from = SpaceAddress::for_key(old_key.verifying_key().to_bytes()).unwrap();
    let to = SpaceAddress::for_key(new_key.verifying_key().to_bytes()).unwrap();

    assert_eq!(
        sign_redirect(&old_key, &from, "old").unwrap_err(),
        SpaceError::SelfRedirect
    );

    let env = sign_redirect(&old_key, &to, "old").unwrap();
    let redirect = verify_redirect(&env, &dispatch).unwrap();
    assert_eq!(
        redirect,
        SpaceRedirect {
            from: from.clone(),
            to: to.clone()
        }
    );

    // Redirect from `from` to `to` signed by `new_key` instead of `old_key` must fail.
    let payload = encode_canonical(&Value::Array(vec![
        Value::UInt(REDIRECT_VERSION),
        Value::Bytes(from.to_bytes()),
        Value::Bytes(to.to_bytes()),
    ]))
    .unwrap();
    let body = Body {
        domain: SPACE_REDIRECT_DOMAIN.to_owned(),
        context: SPACE_BINDING_PROFILE.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "new-key".to_owned(),
        key: new_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let wrong_signer = Envelope::sign(body, payload, &new_key).unwrap();
    assert_eq!(
        verify_redirect(&wrong_signer, &dispatch).unwrap_err(),
        SpaceError::WrongSigner
    );
}
