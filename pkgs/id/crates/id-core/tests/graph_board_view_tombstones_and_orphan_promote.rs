#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use id_core::graph::board_view::{AcceptedEntry, project_board_with_tombstones};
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
fn tombstoned_comment_promotes_visible_child_as_orphaned_with_stable_seq() {
    let board = cref(1);
    let topics = vec![
        entry(1, 10, SocialObjectKind::Topic, Some(1)),
        entry(2, 11, SocialObjectKind::Topic, Some(1)),
    ];
    let comments = HashMap::from([(
        cref(10),
        vec![
            entry(10, 20, SocialObjectKind::Comment, Some(10)),
            entry(11, 21, SocialObjectKind::Comment, Some(20)),
            entry(12, 22, SocialObjectKind::Comment, Some(21)),
        ],
    )]);
    let tombstones = HashSet::from([cref(11), cref(20)]);

    let view = project_board_with_tombstones(&board, &topics, &comments, &tombstones);
    assert_eq!(view.topics.len(), 1);
    assert_eq!(view.topics[0].topic.object_id, cref(10));

    let roots = &view.topics[0].children;
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].comment.object_id, cref(21));
    assert_eq!(roots[0].seq, 11);
    assert!(roots[0].orphaned);
    assert_eq!(roots[0].children.len(), 1);
    assert_eq!(roots[0].children[0].comment.object_id, cref(22));
    assert!(!roots[0].children[0].orphaned);
}
