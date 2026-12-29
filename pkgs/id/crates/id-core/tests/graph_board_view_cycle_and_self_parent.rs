#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_core::graph::board_view::{AcceptedEntry, project_board};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn entry(seq: u64, id: u8, kind: SocialObjectKind, parent: Option<u8>) -> AcceptedEntry {
    AcceptedEntry {
        seq,
        object: SocialObject {
            object_id: cref(id),
            kind,
            author: "alice".to_owned(),
            created_claim: seq,
            parent_ref: parent.map(cref),
            content_ref: cref(id + 100),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        },
    }
}

#[test]
fn self_parent_cross_topic_and_cycle_comments_surface_without_recursion() {
    let board = cref(1);
    let topics = vec![entry(1, 10, SocialObjectKind::Topic, Some(1))];
    let comments = HashMap::from([(
        cref(10),
        vec![
            entry(1, 20, SocialObjectKind::Comment, Some(20)), // self-parent
            entry(2, 21, SocialObjectKind::Comment, Some(99)), // foreign parent
            entry(3, 22, SocialObjectKind::Comment, Some(23)), // cycle A
            entry(4, 23, SocialObjectKind::Comment, Some(22)), // cycle B
        ],
    )]);

    let view = project_board(&board, &topics, &comments);
    let roots = &view.topics[0].children;
    assert_eq!(roots.len(), 3);
    assert!(roots[0].orphaned);
    assert_eq!(roots[0].seq, 1);
    assert!(roots[1].orphaned);
    assert_eq!(roots[1].seq, 2);

    // Cycle starts at lowest seq (22), descends to 23, then back-references 22.
    let cyc_root = &roots[2];
    assert!(cyc_root.orphaned);
    assert_eq!(cyc_root.comment.object_id, cref(22));
    assert_eq!(cyc_root.children.len(), 1);
    let cyc_child = &cyc_root.children[0];
    assert_eq!(cyc_child.comment.object_id, cref(23));
    assert_eq!(cyc_child.children.len(), 1);
    assert_eq!(cyc_child.children[0].back_reference, Some(cref(22)));
}
