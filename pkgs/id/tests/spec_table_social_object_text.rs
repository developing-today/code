#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::social_object` (profiles, envelope
//! validation, canonical CBOR round-trips, bounded traversal, and paged
//! traversal) and `id_core::text` (`sanitize_chat` and
//! `truncate_on_char_boundary`).
//!
//! Refs #20793, #20785.

use id_core::id_shape::{ContentId, HashProfile};
use id_core::social_object::{
    ALL_PROFILES, DEFAULT_MAX_BYTES, DEFAULT_MAX_DEPTH, DEFAULT_MAX_VISITED, EnvelopeError,
    MAX_AUTHOR_BYTES, MAX_ENVELOPE_BYTES, ObjectRef, PagingError, ProfileRule, Requirement,
    SOCIAL_SCHEMA_VERSION, SocialObject, SocialObjectKind, TraversalMark, TraversalProfile,
    traverse, traverse_page,
};
use id_core::text::{sanitize_chat, truncate_on_char_boundary};

fn obj_ref(seed: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn make_object(
    id_seed: u8,
    kind: SocialObjectKind,
    parent_ref: Option<ObjectRef>,
    target_ref: Option<ObjectRef>,
) -> SocialObject {
    SocialObject {
        object_id: obj_ref(id_seed),
        kind,
        author: "did:example:alice".to_owned(),
        created_claim: 1_700_000_000 + u64::from(id_seed),
        parent_ref,
        content_ref: obj_ref(id_seed.wrapping_add(100)),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref,
    }
}

#[test]
fn social_object_constants_and_profile_rule_table() {
    assert_eq!(SOCIAL_SCHEMA_VERSION, 1);
    assert_eq!(MAX_AUTHOR_BYTES, 256);
    assert_eq!(MAX_ENVELOPE_BYTES, 4096);
    assert_eq!(DEFAULT_MAX_DEPTH, 32);
    assert_eq!(DEFAULT_MAX_VISITED, 2_000);
    assert_eq!(DEFAULT_MAX_BYTES, 8 * 1024 * 1024);

    let table = [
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

    assert_eq!(ALL_PROFILES.len(), table.len());
    for (kind, tag, expected_rule) in table {
        assert_eq!(kind.tag(), tag);
        assert_eq!(SocialObjectKind::from_tag(tag), Some(kind));
        assert_eq!(kind.rule(), expected_rule);
    }
    assert_eq!(SocialObjectKind::from_tag("Topic"), None);
    assert_eq!(SocialObjectKind::from_tag("unknown"), None);
}

#[test]
fn social_object_envelope_validation_and_cbor_round_trip() {
    let valid_objects = [
        make_object(1, SocialObjectKind::Profile, None, None),
        make_object(2, SocialObjectKind::FeedEntry, None, Some(obj_ref(1))),
        make_object(3, SocialObjectKind::Topic, Some(obj_ref(1)), None),
        make_object(4, SocialObjectKind::Comment, Some(obj_ref(3)), None),
        make_object(5, SocialObjectKind::Reaction, Some(obj_ref(4)), None),
    ];

    for obj in &valid_objects {
        assert!(obj.validate().is_ok());
        let bytes = obj.to_bytes().unwrap();
        let decoded = SocialObject::from_bytes(&bytes).unwrap();
        assert_eq!(&decoded, obj);
    }

    let mut bad_schema = valid_objects[0].clone();
    bad_schema.schema_version = 99;
    assert!(matches!(
        bad_schema.validate(),
        Err(EnvelopeError::UnsupportedSchema(99))
    ));

    let mut empty_author = valid_objects[0].clone();
    empty_author.author = String::new();
    assert!(matches!(
        empty_author.validate(),
        Err(EnvelopeError::Field {
            field: "author",
            ..
        })
    ));

    let mut long_author = valid_objects[0].clone();
    long_author.author = "a".repeat(MAX_AUTHOR_BYTES + 1);
    assert!(matches!(
        long_author.validate(),
        Err(EnvelopeError::Field {
            field: "author",
            ..
        })
    ));

    let bad_feed = make_object(10, SocialObjectKind::FeedEntry, None, None);
    assert!(matches!(
        bad_feed.validate(),
        Err(EnvelopeError::Relation {
            profile: "feed-entry",
            ..
        })
    ));

    let bad_profile = make_object(11, SocialObjectKind::Profile, Some(obj_ref(1)), None);
    assert!(matches!(
        bad_profile.validate(),
        Err(EnvelopeError::Relation {
            profile: "profile",
            ..
        })
    ));

    let bad_topic = make_object(12, SocialObjectKind::Topic, None, None);
    assert!(matches!(
        bad_topic.validate(),
        Err(EnvelopeError::Relation {
            profile: "topic",
            ..
        })
    ));
}

#[test]
fn bounded_traversal_depth_budget_authorization_and_cycle_table() {
    let root = make_object(1, SocialObjectKind::Profile, None, None);
    let topic = make_object(2, SocialObjectKind::Topic, Some(root.object_id), None);
    let comment = make_object(3, SocialObjectKind::Comment, Some(topic.object_id), None);
    let secret = SocialObject {
        author: "did:example:secret".to_owned(),
        ..make_object(4, SocialObjectKind::Comment, Some(topic.object_id), None)
    };
    let objects = vec![root.clone(), topic.clone(), comment.clone(), secret];

    let full = traverse(
        &objects,
        &root.object_id,
        &TraversalProfile::default(),
        |o| o.author != "did:example:secret",
    );
    assert!(full.complete);
    assert_eq!(full.entries.len(), 3);
    assert!(
        full.entries
            .iter()
            .all(|e| e.mark == TraversalMark::Expanded)
    );

    let shallow_profile = TraversalProfile {
        max_depth: 1,
        max_visited: 100,
        max_bytes: DEFAULT_MAX_BYTES,
    };
    let shallow = traverse(&objects, &root.object_id, &shallow_profile, |_| true);
    assert!(!shallow.complete);
    assert!(
        shallow
            .entries
            .iter()
            .any(|e| e.mark == TraversalMark::TruncatedDepth)
    );

    let tight_budget = TraversalProfile {
        max_depth: 10,
        max_visited: 2,
        max_bytes: DEFAULT_MAX_BYTES,
    };
    let budgeted = traverse(&objects, &root.object_id, &tight_budget, |_| true);
    assert!(!budgeted.complete);
    assert!(
        budgeted
            .entries
            .iter()
            .any(|e| e.mark == TraversalMark::TruncatedBudget)
    );

    let cyc_a = make_object(20, SocialObjectKind::Topic, Some(obj_ref(21)), None);
    let cyc_b = make_object(21, SocialObjectKind::Topic, Some(obj_ref(20)), None);
    let cyclic = traverse(
        &[cyc_a.clone(), cyc_b],
        &cyc_a.object_id,
        &TraversalProfile::default(),
        |_| true,
    );
    assert!(cyclic.complete);
    assert!(
        cyclic
            .entries
            .iter()
            .any(|e| e.mark == TraversalMark::BackReference)
    );
}

#[test]
fn paged_traversal_cursor_resumption_and_errors() {
    let root = make_object(30, SocialObjectKind::Profile, None, None);
    let c1 = make_object(31, SocialObjectKind::Topic, Some(root.object_id), None);
    let c2 = make_object(32, SocialObjectKind::Topic, Some(root.object_id), None);
    let objects = vec![root.clone(), c1.clone(), c2.clone()];

    assert_eq!(
        traverse_page(
            &objects,
            &obj_ref(99),
            &TraversalProfile::default(),
            |_| true,
            None
        )
        .unwrap_err(),
        PagingError::MissingRoot
    );

    let page_profile = TraversalProfile {
        max_depth: 10,
        max_visited: 2,
        max_bytes: DEFAULT_MAX_BYTES,
    };
    let page1 = traverse_page(&objects, &root.object_id, &page_profile, |_| true, None).unwrap();
    assert_eq!(page1.entries.len(), 2);
    let cursor = page1.cursor.expect("expected continuation cursor");
    assert_eq!(cursor.root(), &root.object_id);
    assert_eq!(cursor.visited_count(), 2);
    assert!(cursor.pending() >= 1);

    let mismatch_profile = TraversalProfile {
        max_visited: 3,
        ..page_profile
    };
    assert_eq!(
        traverse_page(
            &objects,
            &root.object_id,
            &mismatch_profile,
            |_| true,
            Some(cursor.clone())
        )
        .unwrap_err(),
        PagingError::CursorMismatch
    );

    let page2 = traverse_page(
        &objects,
        &root.object_id,
        &page_profile,
        |_| true,
        Some(cursor),
    )
    .unwrap();
    assert_eq!(page2.entries.len(), 1);
    assert!(page2.missing.is_empty());
    assert!(page2.cursor.is_none());
}

#[test]
fn text_sanitize_chat_and_truncate_on_char_boundary_table() {
    let sanitize_cases = [
        ("  hello world  ", "hello world"),
        (
            "\u{0007}hello\n\t\u{200d}world\u{202e} ",
            "hello\n\t\u{200d}world",
        ),
        ("\u{0000}\u{001b}a\u{200c}b\u{feff}", "a\u{200c}b"),
        ("   \n\t  ", ""),
        ("", ""),
    ];
    for (input, expected) in sanitize_cases {
        assert_eq!(sanitize_chat(input), expected);
    }

    let truncate_cases = [
        ("", 0_usize, ""),
        ("", 5_usize, ""),
        ("hello", 5_usize, "hello"),
        ("hello", 10_usize, "hello"),
        ("hello", 3_usize, "hel\u{2026}"),
        ("hello", 0_usize, "\u{2026}"),
        ("caf\u{00e9}", 4_usize, "caf\u{2026}"),
        ("caf\u{00e9}", 5_usize, "caf\u{00e9}"),
        ("a\u{1f680}b", 4_usize, "a\u{2026}"),
        ("a\u{1f680}b", 5_usize, "a\u{1f680}\u{2026}"),
        ("a\u{1f680}b", 6_usize, "a\u{1f680}b"),
    ];
    for (input, max, expected) in truncate_cases {
        assert_eq!(
            truncate_on_char_boundary(input, max),
            expected,
            "input={input:?} max={max}"
        );
    }
}
