#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{
    SocialObject, SocialObjectKind, TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn comment(id: u8, parent: u8) -> SocialObject {
    SocialObject {
        object_id: obj_ref(id),
        kind: SocialObjectKind::Comment,
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: Some(obj_ref(parent)),
        content_ref: obj_ref(id + 50),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn two_node_cycle_emits_back_reference_and_remains_complete() {
    let objects = vec![comment(1, 2), comment(2, 1)];
    let t = traverse(&objects, &obj_ref(1), &TraversalProfile::default(), |_| {
        true
    });
    assert!(t.complete);
    assert_eq!(t.entries.len(), 3);
    assert_eq!(t.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[2].object_id, obj_ref(1));
    assert_eq!(t.entries[2].depth, 2);
    assert_eq!(t.entries[2].mark, TraversalMark::BackReference);
}

#[test]
fn self_parent_cycle_emits_back_reference_at_depth_one() {
    let objects = vec![comment(7, 7)];
    let t = traverse(&objects, &obj_ref(7), &TraversalProfile::default(), |_| {
        true
    });
    assert!(t.complete);
    assert_eq!(t.entries.len(), 2);
    assert_eq!(t.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(t.entries[1].object_id, obj_ref(7));
    assert_eq!(t.entries[1].depth, 1);
    assert_eq!(t.entries[1].mark, TraversalMark::BackReference);
}
