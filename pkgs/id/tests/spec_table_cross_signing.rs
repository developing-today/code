#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::cross_signing`.
//!
//! Covers cross-signing constants, `LinkChallenge::new` key ordering and
//! symmetry, input-bound refusals (`SameKey`, purpose/nonce bounds),
//! canonical CBOR round-trips via `challenge_bytes` / `from_bytes`, and
//! `LinkError::class` mapping.

use id_core::graph::cross_signing::{
    ID_PROFILE, LINK_DOMAIN, LINK_PROFILE, LINK_REVOCATION_DOMAIN, LINK_VERSION, LinkChallenge,
    LinkError, MAX_NONCE_BYTES, MAX_PURPOSE_BYTES,
};
use id_core::graph::delegation::{DELEGATION_PROFILE, Scope};
use id_core::graph::term::Term;
use id_core::id_shape::HashProfile;

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

#[test]
fn spec_table_constants_and_error_classes() {
    assert_eq!(LINK_DOMAIN, "id/key-link");
    assert_eq!(LINK_REVOCATION_DOMAIN, "id/key-link-revocation");
    assert_eq!(LINK_PROFILE, DELEGATION_PROFILE);
    assert_eq!(LINK_VERSION, 1);
    assert_eq!(MAX_PURPOSE_BYTES, 64);
    assert_eq!(MAX_NONCE_BYTES, 64);
    assert_eq!(ID_PROFILE, HashProfile::RawBlake3_256);

    let classes = [
        (LinkError::Malformed("bad"), "malformed"),
        (LinkError::WrongDomain("other".to_owned()), "wrong_domain"),
        (LinkError::WrongSigner, "wrong_signer"),
        (LinkError::SameKey, "same_key"),
        (LinkError::UnknownChallenge, "unknown_challenge"),
    ];
    for (err, expected) in classes {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn spec_table_challenge_symmetry_roundtrip_and_bounds() {
    let key_low = [0x11; 32];
    let key_high = [0x22; 32];
    let scope = Scope::new(vec![vec![term("org"), term("team")]]).unwrap();

    let c_ab = LinkChallenge::new(
        key_low,
        key_high,
        "same-owner",
        scope.clone(),
        vec![1, 2, 3, 4],
        1_800_000_000,
    )
    .unwrap();
    let c_ba = LinkChallenge::new(
        key_high,
        key_low,
        "same-owner",
        scope.clone(),
        vec![1, 2, 3, 4],
        1_800_000_000,
    )
    .unwrap();

    assert_eq!(c_ab.keys(), (&key_low, &key_high));
    assert_eq!(c_ab, c_ba);
    assert_eq!(c_ab.challenge_bytes().unwrap(), c_ba.challenge_bytes().unwrap());
    assert_eq!(c_ab.id().unwrap(), c_ba.id().unwrap());

    let encoded = c_ab.challenge_bytes().unwrap();
    let decoded = LinkChallenge::from_bytes(&encoded).unwrap();
    assert_eq!(decoded, c_ab);

    assert!(matches!(
        LinkChallenge::from_bytes(&[0xFF]),
        Err(LinkError::Malformed(_))
    ));

    let long_purpose = "p".repeat(MAX_PURPOSE_BYTES + 1);
    let long_nonce = vec![0xAA; MAX_NONCE_BYTES + 1];

    assert_eq!(
        LinkChallenge::new(
            key_low,
            key_low,
            "same-owner",
            scope.clone(),
            vec![1],
            100,
        ),
        Err(LinkError::SameKey)
    );
    assert!(matches!(
        LinkChallenge::new(key_low, key_high, "", scope.clone(), vec![1], 100),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        LinkChallenge::new(
            key_low,
            key_high,
            &long_purpose,
            scope.clone(),
            vec![1],
            100,
        ),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        LinkChallenge::new(key_low, key_high, "ok", scope.clone(), Vec::new(), 100),
        Err(LinkError::Malformed(_))
    ));
    assert!(matches!(
        LinkChallenge::new(key_low, key_high, "ok", scope, long_nonce, 100),
        Err(LinkError::Malformed(_))
    ));
}
