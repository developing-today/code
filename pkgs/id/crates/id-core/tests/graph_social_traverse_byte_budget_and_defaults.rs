#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_DEPTH, DEFAULT_MAX_VISITED, SocialObject, SocialObjectKind,
    TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn default_profile_matches_spec_constants_and_byte_budget_stops_expansion() {
    let def = TraversalProfile::default();
    assert_eq!(def.max_depth, DEFAULT_MAX_DEPTH);
    assert_eq!(def.max_visited, DEFAULT_MAX_VISITED);
    assert_eq!(def.max_bytes, DEFAULT_MAX_BYTES);

    // Each object costs 32 + 32 + author.len() = 70 bytes when author is 6 bytes.
    let objects = vec![
        SocialObject {
            object_id: obj_ref(1),
            kind: SocialObjectKind::Topic,
            author: "author".to_owned(),
            created_claim: 1,
            parent_ref: None,
            content_ref: obj_ref(11),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        },
        SocialObject {
            object_id: obj_ref(2),
            kind: SocialObjectKind::Comment,
            author: "author".to_owned(),
            created_claim: 2,
            parent_ref: Some(obj_ref(1)),
            content_ref: obj_ref(12),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        },
    ];

    // Budget of 70 bytes fits root (70) and truncates child (70 + 70 > 70).
    let tight = TraversalProfile {
        max_depth: 10,
        max_visited: 10,
        max_bytes: 70,
    };
    let t = traverse(&objects, &obj_ref(1), &tight, |_| true);
    assert!(!t.complete);
    assert_eq!(t.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[1].mark, TraversalMark::TruncatedBudget);

    // Budget of 140 bytes fits both completely.
    let exact = TraversalProfile {
        max_bytes: 140,
        ..tight
    };
    let t2 = traverse(&objects, &obj_ref(1), &exact, |_| true);
    assert!(t2.complete);
    assert_eq!(t2.entries[1].mark, TraversalMark::Expanded);
}
