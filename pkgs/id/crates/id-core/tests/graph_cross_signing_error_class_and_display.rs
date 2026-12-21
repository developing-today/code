//! Integration tests pinning `id_core::graph::cross_signing::LinkError`
//! class names, Display formatting, and protocol constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::cross_signing::{
    ID_PROFILE, LINK_DOMAIN, LINK_PROFILE, LINK_REVOCATION_DOMAIN, LINK_VERSION, LinkError,
    MAX_NONCE_BYTES, MAX_PURPOSE_BYTES,
};
use id_core::graph::delegation::DELEGATION_PROFILE;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::EnvelopeError;

#[test]
fn link_error_classes_display_and_constants_are_pinned() {
    assert_eq!(LINK_DOMAIN, "id/key-link");
    assert_eq!(LINK_REVOCATION_DOMAIN, "id/key-link-revocation");
    assert_eq!(LINK_PROFILE, DELEGATION_PROFILE);
    assert_eq!(LINK_VERSION, 1);
    assert_eq!(MAX_PURPOSE_BYTES, 64);
    assert_eq!(MAX_NONCE_BYTES, 64);
    assert_eq!(ID_PROFILE, HashProfile::RawBlake3_256);

    let env_err = LinkError::from(EnvelopeError::BadSignature);
    assert_eq!(env_err.class(), "bad_signature");
    assert!(env_err.to_string().contains("key-link record:"));

    let cases = [
        (
            LinkError::Malformed("bad"),
            "malformed",
            "malformed key-link record: bad",
        ),
        (
            LinkError::WrongDomain("other".to_owned()),
            "wrong_domain",
            "record domain \"other\" is not expected here",
        ),
        (LinkError::WrongSigner, "wrong_signer", "wrong_signer"),
        (LinkError::SameKey, "same_key", "same_key"),
        (
            LinkError::UnknownChallenge,
            "unknown_challenge",
            "unknown_challenge",
        ),
    ];
    for (err, class, msg) in cases {
        assert_eq!(err.class(), class);
        assert_eq!(err.to_string(), msg);
    }
}
