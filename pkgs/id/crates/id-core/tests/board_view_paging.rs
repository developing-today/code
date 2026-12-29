//! Board view bounded paging (slice 4, #13096).
//!
//! Oracle: **fixtures** plus the design record's §5 slice-4
//! acceptance — a 2,001-node fixture pages with a cursor, a 33-deep
//! fixture folds at depth 32, a cyclic fixture renders
//! back-references — and the §7 budget defaults (depth 32, 2,000
//! nodes, 8 MiB per page).
//! Host-side Rust graph paging test suite operating above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use id_core::graph::board_view::{
    AcceptedEntry, BoardPageBudgets, BoardPageCursor, BoardPageError, CommentNode, project_board,
    project_board_page,
};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn oid(n: u32) -> ObjectRef {
    let mut digest = [0u8; 32];
    digest[..4].copy_from_slice(&n.to_le_bytes());
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    )))
}

fn topic(id: u32) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Topic,
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: None,
        content_ref: oid(100_000 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

fn comment(id: u32, parent: Option<u32>) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Comment,
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: parent.map(oid),
        content_ref: oid(100_000 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

const fn entry(seq: u64, object: SocialObject) -> AcceptedEntry {
    AcceptedEntry { seq, object }
}

fn count_nodes(nodes: &[CommentNode]) -> usize {
    nodes.iter().map(|n| 1 + count_nodes(&n.children)).sum()
}

fn collect_seqs(nodes: &[CommentNode], out: &mut Vec<u64>) {
    for node in nodes {
        if node.back_reference.is_none() {
            out.push(node.seq);
        }
        collect_seqs(&node.children, out);
    }
}

#[test]
fn two_thousand_one_nodes_page_with_cursor() {
    // Slice-4 acceptance fixture 1: 2,001 comment nodes under one
    // topic page through the default 2,000-node budget by cursor.
    let board = oid(1);
    let topics = vec![entry(1, topic(2))];
    let comments: Vec<AcceptedEntry> = (1..=2001u64)
        .map(|seq| entry(seq, comment(1000 + u32::try_from(seq).unwrap(), Some(2))))
        .collect();
    let mut by_topic = HashMap::new();
    by_topic.insert(oid(2), comments);

    let page1 = project_board_page(
        &board,
        &topics,
        &by_topic,
        &HashSet::new(),
        BoardPageBudgets::default(),
        None,
    )
    .unwrap();
    assert_eq!(page1.visited_nodes, 2000);
    assert_eq!(count_nodes(&page1.view.topics[0].children), 2000);
    let cursor = page1.next_cursor.expect("page 1 continues");

    // The cursor is opaque bytes; it round-trips through from_bytes.
    let cursor = BoardPageCursor::from_bytes(cursor.as_bytes().to_vec());
    let page2 = project_board_page(
        &board,
        &topics,
        &by_topic,
        &HashSet::new(),
        BoardPageBudgets::default(),
        Some(&cursor),
    )
    .unwrap();
    assert_eq!(page2.visited_nodes, 1);
    assert!(page2.next_cursor.is_none(), "page 2 reaches the end");

    // Union of both pages: every seq exactly once, in order.
    let mut seqs = Vec::new();
    collect_seqs(&page1.view.topics[0].children, &mut seqs);
    collect_seqs(&page2.view.topics[0].children, &mut seqs);
    assert_eq!(seqs, (1..=2001u64).collect::<Vec<_>>());
}

#[test]
fn thirty_three_deep_chain_folds_at_thirty_two() {
    // Slice-4 acceptance fixture 2: a 33-deep chain folds at the
    // §7 depth cap of 32.
    let board = oid(1);
    let topics = vec![entry(1, topic(2))];
    let comments: Vec<AcceptedEntry> = (1..=33u32)
        .map(|i| {
            entry(
                u64::from(i),
                comment(1000 + i, Some(if i == 1 { 2 } else { 1000 + i - 1 })),
            )
        })
        .collect();
    let mut by_topic = HashMap::new();
    by_topic.insert(oid(2), comments);

    let page = project_board_page(
        &board,
        &topics,
        &by_topic,
        &HashSet::new(),
        BoardPageBudgets::default(),
        None,
    )
    .unwrap();
    assert!(page.next_cursor.is_none());
    assert_eq!(page.visited_nodes, 32, "the 33rd level is folded away");

    // Walk to the deepest rendered node: depth 32, folded, childless.
    let mut node = &page.view.topics[0].children[0];
    let mut depth = 1usize;
    while !node.children.is_empty() {
        node = &node.children[0];
        depth += 1;
    }
    assert_eq!(depth, 32);
    assert!(node.folded, "the node at the cap renders folded");
    assert_eq!(node.seq, 32);
}

#[test]
fn cyclic_fixture_renders_back_references() {
    // Slice-4 acceptance fixture 3: A parents B, B parents A. The
    // cycle-closing edge renders as a back-reference to the placed
    // ancestor instead of recursing or dropping.
    let board = oid(1);
    let topics = vec![entry(1, topic(10))];
    let comments = vec![
        entry(1, comment(11, Some(12))),
        entry(2, comment(12, Some(11))),
    ];
    let mut by_topic = HashMap::new();
    by_topic.insert(oid(10), comments);

    let view = project_board(&board, &topics, &by_topic);
    let roots = &view.topics[0].children;
    assert_eq!(roots.len(), 1);
    let a = &roots[0];
    assert_eq!(a.comment.object_id, oid(11));
    assert_eq!(a.children.len(), 1);
    let b = &a.children[0];
    assert_eq!(b.comment.object_id, oid(12));
    assert_eq!(b.children.len(), 1, "the closing edge is rendered");
    let back = &b.children[0];
    assert_eq!(back.back_reference, Some(oid(11)));
    assert_eq!(back.comment.object_id, oid(11));
    assert_eq!(
        back.children,
        [] as [id_core::graph::board_view::CommentNode; 0]
    );
}

#[test]
fn byte_budget_pages_and_cursor_covers_the_rest() {
    let board = oid(1);
    let topics = vec![entry(1, topic(2))];
    let comments: Vec<AcceptedEntry> = (1..=10u64)
        .map(|seq| entry(seq, comment(1000 + u32::try_from(seq).unwrap(), Some(2))))
        .collect();
    let mut by_topic = HashMap::new();
    by_topic.insert(oid(2), comments);

    // Each node charges 64 + 5 (author) + 32 + 32 + 32 (parent) =
    // 165 bytes; a 500-byte budget admits exactly 3 per page.
    let budgets = BoardPageBudgets {
        max_depth: 32,
        max_nodes: 2000,
        max_bytes: 500,
    };
    let mut seen: Vec<u64> = Vec::new();
    let mut cursor: Option<BoardPageCursor> = None;
    let mut pages = 0usize;
    loop {
        let page = project_board_page(
            &board,
            &topics,
            &by_topic,
            &HashSet::new(),
            budgets,
            cursor.as_ref(),
        )
        .unwrap();
        pages += 1;
        assert!(
            page.visited_nodes <= 3,
            "byte budget binds: {}",
            page.visited_nodes
        );
        collect_seqs(&page.view.topics[0].children, &mut seen);
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
        assert!(pages < 10, "paging terminates");
    }
    assert_eq!(pages, 4, "10 nodes at 3 per page");
    assert_eq!(seen, (1..=10u64).collect::<Vec<_>>());
}

#[test]
fn cursor_continues_across_topics() {
    let board = oid(1);
    let topics = vec![entry(1, topic(2)), entry(2, topic(5))];
    let mut by_topic = HashMap::new();
    by_topic.insert(
        oid(2),
        vec![
            entry(1, comment(11, Some(2))),
            entry(2, comment(12, Some(2))),
        ],
    );
    by_topic.insert(oid(5), vec![entry(1, comment(13, Some(5)))]);

    let budgets = BoardPageBudgets {
        max_depth: 32,
        max_nodes: 2,
        max_bytes: BoardPageBudgets::default().max_bytes,
    };
    let page1 =
        project_board_page(&board, &topics, &by_topic, &HashSet::new(), budgets, None).unwrap();
    assert_eq!(page1.view.topics.len(), 1, "page 1 is topic 2 only");
    assert_eq!(page1.visited_nodes, 2);

    let page2 = project_board_page(
        &board,
        &topics,
        &by_topic,
        &HashSet::new(),
        budgets,
        page1.next_cursor.as_ref(),
    )
    .unwrap();
    assert_eq!(page2.view.topics.len(), 1, "page 2 is topic 5 only");
    assert_eq!(page2.view.topics[0].topic.object_id, oid(5));
    assert_eq!(page2.visited_nodes, 1);
    assert!(page2.next_cursor.is_none());
}

#[test]
fn foreign_board_cursor_is_a_mismatch_not_a_restart() {
    let topics = vec![entry(1, topic(2))];
    let mut by_topic = HashMap::new();
    by_topic.insert(
        oid(2),
        vec![
            entry(1, comment(11, Some(2))),
            entry(2, comment(12, Some(2))),
            entry(3, comment(13, Some(2))),
        ],
    );
    let budgets = BoardPageBudgets {
        max_depth: 32,
        max_nodes: 1,
        max_bytes: BoardPageBudgets::default().max_bytes,
    };
    let page1 =
        project_board_page(&oid(1), &topics, &by_topic, &HashSet::new(), budgets, None).unwrap();
    let cursor = page1.next_cursor.unwrap();

    // Same cursor, different board: mismatch.
    let err = project_board_page(
        &oid(9),
        &topics,
        &by_topic,
        &HashSet::new(),
        budgets,
        Some(&cursor),
    )
    .unwrap_err();
    assert_eq!(err, BoardPageError::CursorMismatch);

    // Garbage bytes: mismatch, never a panic or silent restart.
    let garbage = BoardPageCursor::from_bytes(vec![0xde, 0xad]);
    let err = project_board_page(
        &oid(1),
        &topics,
        &by_topic,
        &HashSet::new(),
        budgets,
        Some(&garbage),
    )
    .unwrap_err();
    assert_eq!(err, BoardPageError::CursorMismatch);
}
