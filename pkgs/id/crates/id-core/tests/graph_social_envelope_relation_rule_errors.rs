// ABI.md drift audit (2027-01-02T12:28:09Z, base 64f4ac2d7a05): pure-Rust integration
// test for id_core::graph::social and social_envelope (SocialObject, SocialObjectKind,
// EnvelopeError, Requirement, SOCIAL_SCHEMA_VERSION). Contains zero C/Roc FFI or ABI
// symbols; no ABI.md drift detected. Refs #20792
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{EnvelopeError, Requirement, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn valid(kind: SocialObjectKind) -> SocialObject {
    let rule = kind.rule();
    SocialObject {
        object_id: cref(1),
        kind,
        author: "bob".to_owned(),
        created_claim: 42,
        parent_ref: (rule.parent == Requirement::Required).then(|| cref(2)),
        content_ref: cref(3),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: (rule.target == Requirement::Required).then(|| cref(4)),
    }
}

#[test]
fn missing_or_forbidden_parent_and_target_fail_with_relation_error() {
    for kind in [
        SocialObjectKind::Topic,
        SocialObjectKind::Comment,
        SocialObjectKind::Reaction,
    ] {
        let mut missing_parent = valid(kind);
        missing_parent.parent_ref = None;
        let err = missing_parent.validate().unwrap_err();
        assert_eq!(err.class(), "relation");
        assert!(matches!(err, EnvelopeError::Relation { .. }));
        assert!(missing_parent.to_bytes().is_err());

        let mut forbidden_target = valid(kind);
        forbidden_target.target_ref = Some(cref(5));
        assert!(matches!(
            forbidden_target.validate(),
            Err(EnvelopeError::Relation { .. })
        ));
    }

    let mut feed_no_target = valid(SocialObjectKind::FeedEntry);
    feed_no_target.target_ref = None;
    assert!(matches!(
        feed_no_target.validate(),
        Err(EnvelopeError::Relation { .. })
    ));

    let mut feed_with_parent = valid(SocialObjectKind::FeedEntry);
    feed_with_parent.parent_ref = Some(cref(2));
    assert!(matches!(
        feed_with_parent.validate(),
        Err(EnvelopeError::Relation { .. })
    ));

    let mut profile_with_target = valid(SocialObjectKind::Profile);
    profile_with_target.target_ref = Some(cref(4));
    assert!(matches!(
        profile_with_target.validate(),
        Err(EnvelopeError::Relation { .. })
    ));
}
