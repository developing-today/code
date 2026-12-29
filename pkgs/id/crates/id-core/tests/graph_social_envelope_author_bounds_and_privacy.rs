#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{EnvelopeError, MAX_AUTHOR_BYTES, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

const fn profile_with_author(author: String) -> SocialObject {
    SocialObject {
        object_id: cref(1),
        kind: SocialObjectKind::Profile,
        author,
        created_claim: 10,
        parent_ref: None,
        content_ref: cref(2),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn author_bounds_and_control_characters_never_echo_untrusted_text() {
    let empty_err = profile_with_author(String::new()).validate().unwrap_err();
    assert_eq!(
        empty_err,
        EnvelopeError::Field {
            field: "author",
            problem: "is empty",
        }
    );
    assert_eq!(empty_err.class(), "malformed");

    assert!(
        profile_with_author("a".repeat(MAX_AUTHOR_BYTES))
            .validate()
            .is_ok()
    );

    let too_long = profile_with_author("z".repeat(MAX_AUTHOR_BYTES + 1))
        .validate()
        .unwrap_err();
    assert_eq!(
        too_long,
        EnvelopeError::Field {
            field: "author",
            problem: "is too long",
        }
    );

    let ctrl_err = profile_with_author("private-token-xyz\u{0007}".to_owned())
        .validate()
        .unwrap_err();
    assert_eq!(
        ctrl_err,
        EnvelopeError::Field {
            field: "author",
            problem: "contains a control character",
        }
    );
    assert!(!ctrl_err.to_string().contains("private-token-xyz"));
}
