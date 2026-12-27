#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_core::graph::social_envelope`.
//!
//! Covers schema-version fail-closed rejection, profile tag case-sensitivity,
//! author length/empty/control-character rejection, per-profile parent/target rules,
//! self-referential cycle rejection, unknown-field and non-canonical CBOR rejection,
//! size-limit enforcement, and deterministic round-trip encoding.

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{
    ALL_PROFILES, EnvelopeError, MAX_AUTHOR_BYTES, MAX_ENVELOPE_BYTES, Requirement,
    SOCIAL_SCHEMA_VERSION,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn envelope_ref(seed: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [seed; 32],
    )))
}

fn content_ref(seed: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn valid_object(kind: SocialObjectKind) -> SocialObject {
    let rule = kind.rule();
    SocialObject {
        object_id: envelope_ref(0x01),
        kind,
        author: "did:example:alice".to_owned(),
        created_claim: 1_800_000_000,
        parent_ref: (rule.parent == Requirement::Required).then(|| envelope_ref(0x02)),
        content_ref: content_ref(0x03),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: (rule.target == Requirement::Required).then(|| envelope_ref(0x04)),
    }
}

fn edit_cbor_map(object: &SocialObject, edit: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    let Value::Map(mut entries) = object.to_value().unwrap() else {
        unreachable!("validated SocialObject always encodes to a CBOR map");
    };
    edit(&mut entries);
    encode_canonical(&Value::Map(entries)).unwrap()
}

#[test]
fn offline_replay_all_profiles_round_trip_deterministically_and_tags_are_case_sensitive() {
    for kind in ALL_PROFILES {
        let obj = valid_object(kind);
        assert_eq!(SocialObjectKind::from_tag(kind.tag()), Some(kind));
        assert_eq!(SocialObjectKind::from_tag(&kind.tag().to_uppercase()), None);

        let bytes_a = obj.to_bytes().unwrap();
        let bytes_b = obj.to_bytes().unwrap();
        assert_eq!(bytes_a, bytes_b);
        assert_eq!(SocialObject::from_bytes(&bytes_a).unwrap(), obj);
    }
    assert_eq!(SocialObjectKind::from_tag("feed_entry"), None);
    assert_eq!(SocialObjectKind::from_tag(""), None);
}

#[test]
fn offline_replay_unsupported_schema_version_and_unknown_profile_fail_closed() {
    for bad_ver in [0u64, SOCIAL_SCHEMA_VERSION + 1, u64::MAX] {
        let mut obj = valid_object(SocialObjectKind::Profile);
        obj.schema_version = bad_ver;
        let err = obj.validate().unwrap_err();
        assert_eq!(err, EnvelopeError::UnsupportedSchema(bad_ver));
        assert_eq!(err.class(), "unsupported");
        assert_eq!(obj.to_bytes().unwrap_err(), err);
    }

    let base = valid_object(SocialObjectKind::Profile);
    let bad_ver_bytes = edit_cbor_map(&base, |entries| {
        entries.retain(|(k, _)| !matches!(k, Value::Text(s) if s == "schema_version"));
        entries.push((Value::Text("schema_version".to_owned()), Value::UInt(99)));
    });
    assert_eq!(
        SocialObject::from_bytes(&bad_ver_bytes).unwrap_err(),
        EnvelopeError::UnsupportedSchema(99)
    );

    let bad_profile_bytes = edit_cbor_map(&base, |entries| {
        entries.retain(|(k, _)| !matches!(k, Value::Text(s) if s == "profile"));
        entries.push((
            Value::Text("profile".to_owned()),
            Value::Text("custom-profile".to_owned()),
        ));
    });
    let err = SocialObject::from_bytes(&bad_profile_bytes).unwrap_err();
    assert_eq!(err, EnvelopeError::UnknownProfile);
    assert_eq!(err.class(), "unsupported");
}

#[test]
fn offline_replay_author_bounds_and_control_character_rejection() {
    let mut empty = valid_object(SocialObjectKind::Profile);
    empty.author.clear();
    let err = empty.validate().unwrap_err();
    assert_eq!(err.class(), "malformed");

    let mut exact = valid_object(SocialObjectKind::Profile);
    exact.author = "a".repeat(MAX_AUTHOR_BYTES);
    assert!(exact.validate().is_ok());

    let mut too_long = valid_object(SocialObjectKind::Profile);
    too_long.author = "a".repeat(MAX_AUTHOR_BYTES + 1);
    assert_eq!(too_long.validate().unwrap_err().class(), "malformed");

    for ctrl in ["alice\0bob", "alice\nbob", "alice\r\nbob", "alice\x1bbob"] {
        let mut bad = valid_object(SocialObjectKind::Profile);
        bad.author = ctrl.to_owned();
        let err = bad.validate().unwrap_err();
        assert_eq!(err.class(), "malformed");
        // Error display must never echo untrusted author text.
        assert!(!err.to_string().contains("alice"));
    }
}

#[test]
fn offline_replay_profile_relation_matrix_and_self_reference_rejection() {
    // FeedEntry: parent Forbidden, target Required.
    let mut feed_with_parent = valid_object(SocialObjectKind::FeedEntry);
    feed_with_parent.parent_ref = Some(envelope_ref(0x10));
    assert_eq!(feed_with_parent.validate().unwrap_err().class(), "relation");

    let mut feed_no_target = valid_object(SocialObjectKind::FeedEntry);
    feed_no_target.target_ref = None;
    assert_eq!(feed_no_target.validate().unwrap_err().class(), "relation");

    // Profile: parent Forbidden, target Forbidden.
    let mut prof_with_target = valid_object(SocialObjectKind::Profile);
    prof_with_target.target_ref = Some(envelope_ref(0x11));
    assert_eq!(prof_with_target.validate().unwrap_err().class(), "relation");

    // Topic, Comment, Reaction: parent Required, target Forbidden.
    for kind in [
        SocialObjectKind::Topic,
        SocialObjectKind::Comment,
        SocialObjectKind::Reaction,
    ] {
        let mut missing_parent = valid_object(kind);
        missing_parent.parent_ref = None;
        assert_eq!(missing_parent.validate().unwrap_err().class(), "relation");

        let mut with_target = valid_object(kind);
        with_target.target_ref = Some(envelope_ref(0x12));
        assert_eq!(with_target.validate().unwrap_err().class(), "relation");
    }

    // Self-referential parent, target, and succeeds links are always rejected.
    let mut self_parent = valid_object(SocialObjectKind::Comment);
    self_parent.parent_ref = Some(self_parent.object_id);
    assert_eq!(self_parent.validate().unwrap_err().class(), "relation");

    let mut self_target = valid_object(SocialObjectKind::FeedEntry);
    self_target.target_ref = Some(self_target.object_id);
    assert_eq!(self_target.validate().unwrap_err().class(), "relation");

    let mut self_succeeds = valid_object(SocialObjectKind::Profile);
    self_succeeds.succeeds_ref = Some(self_succeeds.object_id);
    assert_eq!(self_succeeds.validate().unwrap_err().class(), "relation");
}

#[test]
fn offline_replay_unknown_fields_oversized_and_non_canonical_cbor_fail_closed() {
    let base = valid_object(SocialObjectKind::Topic);

    // Unknown string key fails closed.
    let extra_field = edit_cbor_map(&base, |entries| {
        entries.push((Value::Text("extra_untrusted".to_owned()), Value::UInt(1)));
    });
    assert_eq!(
        SocialObject::from_bytes(&extra_field).unwrap_err().class(),
        "malformed"
    );

    // Non-text map key fails closed.
    let int_key = edit_cbor_map(&base, |entries| {
        entries.push((Value::UInt(7), Value::UInt(1)));
    });
    assert_eq!(
        SocialObject::from_bytes(&int_key).unwrap_err().class(),
        "malformed"
    );

    // Non-map top-level CBOR value fails closed.
    let array_bytes = encode_canonical(&Value::Array(vec![Value::UInt(1)])).unwrap();
    assert_eq!(
        SocialObject::from_bytes(&array_bytes).unwrap_err().class(),
        "malformed"
    );

    // Oversized buffer (> MAX_ENVELOPE_BYTES) is refused unread.
    let oversized = vec![0xA0u8; MAX_ENVELOPE_BYTES + 1];
    assert_eq!(
        SocialObject::from_bytes(&oversized).unwrap_err().class(),
        "malformed"
    );

    // Truncated / malformed CBOR bytes fail closed.
    let mut valid_bytes = base.to_bytes().unwrap();
    valid_bytes.pop();
    assert_eq!(
        SocialObject::from_bytes(&valid_bytes).unwrap_err().class(),
        "malformed"
    );
}
