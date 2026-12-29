//! Spec-derived test table for `id_core::graph::social_envelope` (#20793, #20785).
//!
//! Covers schema/size constants, profile tags and relation rules across all
//! five social object kinds, error class taxonomy, validator rejections,
//! canonical CBOR round-trips, and fail-closed decoding of malformed inputs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{
    ALL_PROFILES, EnvelopeError, MAX_AUTHOR_BYTES, MAX_ENVELOPE_BYTES, ProfileRule, Requirement,
    SOCIAL_SCHEMA_VERSION,
};
use id_core::graph::term::{ObjectRef, Term};
use id_core::id_shape::{ContentId, HashProfile};

fn obj_ref(seed: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn valid_object(kind: SocialObjectKind) -> SocialObject {
    let rule = kind.rule();
    SocialObject {
        object_id: obj_ref(1),
        kind,
        author: "did:example:alice".to_owned(),
        created_claim: 1_700_000_000,
        parent_ref: match rule.parent {
            Requirement::Required => Some(obj_ref(2)),
            Requirement::Forbidden => None,
        },
        content_ref: obj_ref(3),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: Some(obj_ref(4)),
        target_ref: match rule.target {
            Requirement::Required => Some(obj_ref(5)),
            Requirement::Forbidden => None,
        },
    }
}

#[test]
fn social_envelope_constants_tags_and_rules_table() {
    assert_eq!(SOCIAL_SCHEMA_VERSION, 1);
    assert_eq!(MAX_AUTHOR_BYTES, 256);
    assert_eq!(MAX_ENVELOPE_BYTES, 4096);
    assert_eq!(ALL_PROFILES.len(), 5);

    let cases: [(SocialObjectKind, &str, ProfileRule); 5] = [
        (
            SocialObjectKind::FeedEntry,
            "feed-entry",
            ProfileRule {
                parent: Requirement::Forbidden,
                target: Requirement::Required,
            },
        ),
        (
            SocialObjectKind::Profile,
            "profile",
            ProfileRule {
                parent: Requirement::Forbidden,
                target: Requirement::Forbidden,
            },
        ),
        (
            SocialObjectKind::Topic,
            "topic",
            ProfileRule {
                parent: Requirement::Required,
                target: Requirement::Forbidden,
            },
        ),
        (
            SocialObjectKind::Comment,
            "comment",
            ProfileRule {
                parent: Requirement::Required,
                target: Requirement::Forbidden,
            },
        ),
        (
            SocialObjectKind::Reaction,
            "reaction",
            ProfileRule {
                parent: Requirement::Required,
                target: Requirement::Forbidden,
            },
        ),
    ];

    for (kind, tag, expected_rule) in cases {
        assert_eq!(kind.tag(), tag);
        assert_eq!(SocialObjectKind::from_tag(tag), Some(kind));
        assert_eq!(kind.rule(), expected_rule);
    }
    assert_eq!(SocialObjectKind::from_tag("Topic"), None);
    assert_eq!(SocialObjectKind::from_tag("unknown"), None);
}

#[test]
fn social_envelope_error_classes_and_validation_rejection_table() {
    let err_cases: [(EnvelopeError, &str); 4] = [
        (EnvelopeError::UnsupportedSchema(2), "unsupported"),
        (EnvelopeError::UnknownProfile, "unsupported"),
        (
            EnvelopeError::Field {
                field: "author",
                problem: "is empty",
            },
            "malformed",
        ),
        (
            EnvelopeError::Relation {
                profile: "topic",
                rule: "requires a parent_ref",
            },
            "relation",
        ),
    ];
    for (err, class) in err_cases {
        assert_eq!(err.class(), class);
        assert!(!err.to_string().is_empty());
    }

    let mut bad_ver = valid_object(SocialObjectKind::Profile);
    bad_ver.schema_version = 99;
    assert_eq!(
        bad_ver.validate().unwrap_err(),
        EnvelopeError::UnsupportedSchema(99)
    );

    let mut empty_author = valid_object(SocialObjectKind::Profile);
    empty_author.author.clear();
    assert!(matches!(
        empty_author.validate(),
        Err(EnvelopeError::Field {
            field: "author",
            ..
        })
    ));

    let mut long_author = valid_object(SocialObjectKind::Profile);
    long_author.author = "a".repeat(MAX_AUTHOR_BYTES + 1);
    assert!(matches!(
        long_author.validate(),
        Err(EnvelopeError::Field {
            field: "author",
            ..
        })
    ));

    let mut ctrl_author = valid_object(SocialObjectKind::Profile);
    ctrl_author.author = "alice\nbob".to_owned();
    assert!(matches!(
        ctrl_author.validate(),
        Err(EnvelopeError::Field {
            field: "author",
            ..
        })
    ));

    let mut topic_no_parent = valid_object(SocialObjectKind::Topic);
    topic_no_parent.parent_ref = None;
    assert!(matches!(
        topic_no_parent.validate(),
        Err(EnvelopeError::Relation {
            profile: "topic",
            ..
        })
    ));

    let mut feed_no_target = valid_object(SocialObjectKind::FeedEntry);
    feed_no_target.target_ref = None;
    assert!(matches!(
        feed_no_target.validate(),
        Err(EnvelopeError::Relation {
            profile: "feed-entry",
            ..
        })
    ));

    let mut self_parent = valid_object(SocialObjectKind::Comment);
    self_parent.parent_ref = Some(self_parent.object_id);
    assert!(matches!(
        self_parent.validate(),
        Err(EnvelopeError::Relation {
            profile: "comment",
            ..
        })
    ));

    let mut self_target = valid_object(SocialObjectKind::FeedEntry);
    self_target.target_ref = Some(self_target.object_id);
    assert!(matches!(
        self_target.validate(),
        Err(EnvelopeError::Relation {
            profile: "feed-entry",
            ..
        })
    ));

    let mut self_succeeds = valid_object(SocialObjectKind::Profile);
    self_succeeds.succeeds_ref = Some(self_succeeds.object_id);
    assert!(matches!(
        self_succeeds.validate(),
        Err(EnvelopeError::Relation {
            profile: "profile",
            ..
        })
    ));
}

#[test]
fn social_envelope_canonical_cbor_round_trip_all_profiles() {
    for kind in ALL_PROFILES {
        let obj = valid_object(kind);
        let bytes_a = obj.to_bytes().unwrap();
        let bytes_b = obj.to_bytes().unwrap();
        assert_eq!(bytes_a, bytes_b);
        let decoded = SocialObject::from_bytes(&bytes_a).unwrap();
        assert_eq!(decoded, obj);
    }
}

#[test]
fn social_envelope_from_bytes_rejects_unknown_fields_and_unknown_profile() {
    let ref_val = |seed: u8| Term::Object(obj_ref(seed)).to_value().unwrap();

    let unknown_field = encode_canonical(&Value::Map(vec![
        (Value::Text("object_id".to_owned()), ref_val(1)),
        (
            Value::Text("profile".to_owned()),
            Value::Text("profile".to_owned()),
        ),
        (
            Value::Text("author".to_owned()),
            Value::Text("alice".to_owned()),
        ),
        (Value::Text("created_claim".to_owned()), Value::UInt(1)),
        (Value::Text("content_ref".to_owned()), ref_val(2)),
        (
            Value::Text("schema_version".to_owned()),
            Value::UInt(SOCIAL_SCHEMA_VERSION),
        ),
        (Value::Text("unexpected".to_owned()), Value::UInt(0)),
    ]))
    .unwrap();
    assert!(matches!(
        SocialObject::from_bytes(&unknown_field),
        Err(EnvelopeError::Field { .. })
    ));

    let unknown_profile = encode_canonical(&Value::Map(vec![
        (Value::Text("object_id".to_owned()), ref_val(1)),
        (
            Value::Text("profile".to_owned()),
            Value::Text("mystery".to_owned()),
        ),
        (
            Value::Text("author".to_owned()),
            Value::Text("alice".to_owned()),
        ),
        (Value::Text("created_claim".to_owned()), Value::UInt(1)),
        (Value::Text("content_ref".to_owned()), ref_val(2)),
        (
            Value::Text("schema_version".to_owned()),
            Value::UInt(SOCIAL_SCHEMA_VERSION),
        ),
    ]))
    .unwrap();
    assert_eq!(
        SocialObject::from_bytes(&unknown_profile).unwrap_err(),
        EnvelopeError::UnknownProfile
    );

    let oversized = vec![0u8; MAX_ENVELOPE_BYTES + 1];
    assert!(matches!(
        SocialObject::from_bytes(&oversized),
        Err(EnvelopeError::Field { .. })
    ));
}
