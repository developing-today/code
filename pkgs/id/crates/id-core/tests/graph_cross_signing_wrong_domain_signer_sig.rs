//! Integration tests pinning `WrongSigner`, `WrongDomain`, and tampered
//! signature rejections in `id_core::graph::cross_signing`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::cross_signing::{
    ID_PROFILE, KeyLinks, LINK_DOMAIN, LINK_PROFILE, LinkChallenge, LinkError,
};
use id_core::graph::delegation::Scope;
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn wrong_signer_wrong_domain_wrong_context_and_tampered_sig_are_rejected() {
    let k1 = key(31);
    let k2 = key(32);
    let outsider = key(33);
    let scope = Scope::new(vec![vec![]]).unwrap();
    let dispatch = ProfileDispatch::default();

    let c = LinkChallenge::new(
        k1.verifying_key().to_bytes(),
        k2.verifying_key().to_bytes(),
        "same-owner",
        scope,
        b"sig".to_vec(),
        2_000,
    )
    .unwrap();
    assert_eq!(c.sign("outsider", &outsider), Err(LinkError::WrongSigner));

    let payload = c.challenge_bytes().unwrap();
    let payload_id = PayloadId::of(ID_PROFILE, &payload).unwrap();

    // Wrong domain.
    let bad_domain_env = Envelope::sign(
        Body {
            domain: "wrong/domain".to_owned(),
            context: LINK_PROFILE.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "a".to_owned(),
            key: k1.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: payload_id.clone(),
            payload_length: payload.len() as u64,
        },
        payload.clone(),
        &k1,
    )
    .unwrap();

    let mut links = KeyLinks::new();
    assert_eq!(
        links.admit_statement(&bad_domain_env, &dispatch),
        Err(LinkError::WrongDomain("wrong/domain".to_owned()))
    );

    // Wrong context.
    let bad_ctx_env = Envelope::sign(
        Body {
            domain: LINK_DOMAIN.to_owned(),
            context: "wrong/profile".to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "a".to_owned(),
            key: k1.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        },
        payload,
        &k1,
    )
    .unwrap();
    assert_eq!(
        links.admit_statement(&bad_ctx_env, &dispatch),
        Err(LinkError::WrongDomain("wrong/profile".to_owned()))
    );

    // Tampered signature.
    let mut tampered = c.sign("a", &k1).unwrap();
    tampered.signature[0] ^= 0xff;
    assert!(matches!(
        links.admit_statement(&tampered, &dispatch),
        Err(LinkError::Envelope(_))
    ));
}
