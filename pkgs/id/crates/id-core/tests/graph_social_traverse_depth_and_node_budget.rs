#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{
    SocialObject, SocialObjectKind, TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn chain(len: u8) -> Vec<SocialObject> {
    (1..=len)
        .map(|i| SocialObject {
            object_id: obj_ref(i),
            kind: SocialObjectKind::Comment,
            author: "a".to_owned(),
            created_claim: u64::from(i),
            parent_ref: (i > 1).then(|| obj_ref(i - 1)),
            content_ref: obj_ref(i + 100),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        })
        .collect()
}

#[test]
fn max_depth_marks_deeper_nodes_truncated_depth_and_incomplete() {
    let objects = chain(4);
    let profile = TraversalProfile {
        max_depth: 1,
        max_visited: 100,
        max_bytes: 100_000,
    };
    let t = traverse(&objects, &obj_ref(1), &profile, |_| true);
    assert!(!t.complete);
    assert_eq!(t.entries.len(), 3);
    assert_eq!(t.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[2].object_id, obj_ref(3));
    assert_eq!(t.entries[2].depth, 2);
    assert_eq!(t.entries[2].mark, TraversalMark::TruncatedDepth);
}

#[test]
fn max_visited_marks_remaining_nodes_truncated_budget() {
    let objects = chain(4);
    let profile = TraversalProfile {
        max_depth: 10,
        max_visited: 2,
        max_bytes: 100_000,
    };
    let t = traverse(&objects, &obj_ref(1), &profile, |_| true);
    assert!(!t.complete);
    assert_eq!(t.entries.len(), 3);
    assert_eq!(t.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[2].mark, TraversalMark::TruncatedBudget);
}
