#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::graph::space_binding::SpaceError;
use id_core::signed_envelope::EnvelopeError;

#[test]
fn space_error_classes_display_and_from_envelope_error_are_stable() {
    let cases = [
        (SpaceError::Malformed("bad"), "malformed", "bad"),
        (SpaceError::WrongPosition, "malformed", "[null, key]"),
        (SpaceError::UnsupportedKeyType(9), "unsupported", "9"),
        (SpaceError::InvalidKey, "malformed", "Ed25519"),
        (
            SpaceError::WrongDomain("d".to_owned()),
            "wrong_domain",
            "\"d\"",
        ),
        (
            SpaceError::UnsupportedProfile("p".to_owned()),
            "unsupported",
            "\"p\"",
        ),
        (
            SpaceError::Envelope(EnvelopeError::BadSignature),
            "bad_signature",
            "space record:",
        ),
        (SpaceError::WrongSigner, "wrong_signer", "own key"),
        (SpaceError::SelfRedirect, "invalid_redirect", "itself"),
    ];

    for (err, expected_class, expected_substr) in cases {
        assert_eq!(err.class(), expected_class);
        let msg = err.to_string();
        assert!(
            msg.contains(expected_substr),
            "msg={msg:?} missing {expected_substr:?}"
        );
        assert!((&err as &dyn Error).source().is_none());
    }

    assert_eq!(
        SpaceError::from(EnvelopeError::BadSignature),
        SpaceError::Envelope(EnvelopeError::BadSignature)
    );
}
