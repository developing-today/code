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
fn project_board_sorts_by_seq_skips_wrong_kinds_and_dedups_first() {
    let board = cref(1);
    let topics = vec![
        entry(20, 11, SocialObjectKind::Topic, Some(1)),
        entry(10, 10, SocialObjectKind::Topic, Some(1)),
        entry(15, 99, SocialObjectKind::Comment, Some(1)),
    ];
    let comments = HashMap::from([(
        cref(10),
        vec![
            entry(3, 22, SocialObjectKind::Comment, Some(20)),
            entry(1, 20, SocialObjectKind::Comment, Some(10)),
            entry(99, 20, SocialObjectKind::Comment, Some(10)),
            entry(2, 21, SocialObjectKind::Comment, Some(20)),
            entry(4, 23, SocialObjectKind::Reaction, Some(20)),
        ],
    )]);

    let view = project_board(&board, &topics, &comments);
    assert_eq!(view.board, board);
    assert!(view.token.is_none());
    assert_eq!(view.topics.len(), 2);
    assert_eq!(view.topics[0].seq, 10);
    assert_eq!(view.topics[1].seq, 20);

    let roots = &view.topics[0].children;
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].seq, 1);
    assert!(!roots[0].orphaned);
    let child_seqs: Vec<u64> = roots[0].children.iter().map(|c| c.seq).collect();
    assert_eq!(child_seqs, vec![2, 3]);
}
