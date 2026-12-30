#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{EnvelopeError, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn self_parent_self_target_and_self_succeeds_are_rejected() {
    let own = cref(1);

    let self_parent = SocialObject {
        object_id: own,
        kind: SocialObjectKind::Comment,
        author: "alice".to_owned(),
        created_claim: 1,
        parent_ref: Some(own),
        content_ref: cref(2),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    };
    assert_eq!(
        self_parent.validate(),
        Err(EnvelopeError::Relation {
            profile: "comment",
            rule: "cannot be its own parent",
        })
    );

    let self_target = SocialObject {
        object_id: own,
        kind: SocialObjectKind::FeedEntry,
        author: "alice".to_owned(),
        created_claim: 1,
        parent_ref: None,
        content_ref: cref(2),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: Some(own),
    };
    assert_eq!(
        self_target.validate(),
        Err(EnvelopeError::Relation {
            profile: "feed-entry",
            rule: "cannot target itself",
        })
    );

    let self_succeeds = SocialObject {
        object_id: own,
        kind: SocialObjectKind::Profile,
        author: "alice".to_owned(),
        created_claim: 1,
        parent_ref: None,
        content_ref: cref(2),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: Some(own),
        target_ref: None,
    };
    assert_eq!(
        self_succeeds.validate(),
        Err(EnvelopeError::Relation {
            profile: "profile",
            rule: "cannot succeed itself",
        })
    );
}
