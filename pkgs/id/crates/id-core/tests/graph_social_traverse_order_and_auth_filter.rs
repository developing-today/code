#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{
    SocialObject, SocialObjectKind, TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn node(id: u8, parent: Option<u8>, author: &str) -> SocialObject {
    SocialObject {
        object_id: obj_ref(id),
        kind: if parent.is_none() {
            SocialObjectKind::Topic
        } else {
            SocialObjectKind::Comment
        },
        author: author.to_owned(),
        created_claim: u64::from(id),
        parent_ref: parent.map(obj_ref),
        content_ref: obj_ref(id.wrapping_add(100)),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn traverse_orders_children_dedups_and_excludes_unauthorized_subtrees() {
    let objects = vec![
        node(1, None, "alice"),
        node(3, Some(1), "alice"),
        node(2, Some(1), "alice"),
        node(2, Some(1), "duplicate-ignored"),
        node(4, Some(1), "blocked"),
        node(5, Some(4), "alice"),
    ];

    let t = traverse(&objects, &obj_ref(1), &TraversalProfile::default(), |o| {
        o.author != "blocked"
    });
    assert!(t.complete);
    let ids: Vec<(ObjectRef, usize, TraversalMark)> = t
        .entries
        .iter()
        .map(|e| (e.object_id, e.depth, e.mark))
        .collect();
    assert_eq!(
        ids,
        vec![
            (obj_ref(1), 0, TraversalMark::Expanded),
            (obj_ref(2), 1, TraversalMark::Expanded),
            (obj_ref(3), 1, TraversalMark::Expanded),
        ]
    );

    // Unauthorized root returns empty complete traversal.
    let empty = traverse(&objects, &obj_ref(1), &TraversalProfile::default(), |_| {
        false
    });
    assert!(empty.complete);
    assert_eq!(
        empty.entries,
        [] as [id_core::social_object::TraversalEntry; 0]
    );
}
