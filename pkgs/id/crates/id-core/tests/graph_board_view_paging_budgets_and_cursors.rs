#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use id_core::graph::board_view::{
    AcceptedEntry, BoardPageBudgets, BoardPageCursor, BoardPageError, project_board_page,
};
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
fn board_page_respects_depth_and_node_budgets_and_rejects_bad_or_stale_cursors() {
    let board = cref(1);
    let other_board = cref(2);
    let topics = vec![entry(1, 10, SocialObjectKind::Topic, Some(1))];
    let comments = HashMap::from([(
        cref(10),
        vec![
            entry(1, 20, SocialObjectKind::Comment, Some(10)),
            entry(2, 21, SocialObjectKind::Comment, Some(20)),
            entry(3, 22, SocialObjectKind::Comment, Some(21)),
            entry(4, 23, SocialObjectKind::Comment, Some(10)),
        ],
    )]);

    // Depth cap = 1 folds comment 20 (hiding 21, 22) and leaves 2 roots (20, 23).
    let budgets = BoardPageBudgets {
        max_depth: 1,
        max_nodes: 1,
        max_bytes: 1024 * 1024,
    };
    let p1 =
        project_board_page(&board, &topics, &comments, &HashSet::new(), budgets, None).unwrap();
    assert_eq!(p1.visited_nodes, 1);
    assert!(p1.view.topics[0].children[0].folded);
    let cursor = p1.next_cursor.clone().unwrap();

    // Resume page 2 -> comment 23, end of stream.
    let p2 = project_board_page(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        budgets,
        Some(&cursor),
    )
    .unwrap();
    assert_eq!(p2.visited_nodes, 1);
    assert!(p2.next_cursor.is_none());
    assert_eq!(p2.view.topics[0].children[0].seq, 4);

    // Foreign board or garbage bytes -> CursorMismatch.
    assert_eq!(
        project_board_page(
            &other_board,
            &topics,
            &comments,
            &HashSet::new(),
            budgets,
            Some(&cursor)
        ),
        Err(BoardPageError::CursorMismatch)
    );
    let garbage = BoardPageCursor::from_bytes(vec![0xFF, 0x00]);
    assert_eq!(
        project_board_page(
            &board,
            &topics,
            &comments,
            &HashSet::new(),
            budgets,
            Some(&garbage)
        ),
        Err(BoardPageError::CursorMismatch)
    );

    // Tombstoning the cursor's comment -> CursorStale.
    let tombstones = HashSet::from([cref(20)]);
    assert_eq!(
        project_board_page(
            &board,
            &topics,
            &comments,
            &tombstones,
            budgets,
            Some(&cursor)
        ),
        Err(BoardPageError::CursorStale)
    );
}
