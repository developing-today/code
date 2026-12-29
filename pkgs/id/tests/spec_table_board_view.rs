#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::board_view`.
//!
//! Covers topic and comment forest projection, accept-sequence sibling
//! ordering, wrong-kind and duplicate filtering, orphaned parent
//! attachment, tombstone promotion preserving sequences, and cycle
//! back-reference handling.

use std::collections::{HashMap, HashSet};

use id_core::graph::board_view::{AcceptedEntry, project_board, project_board_with_tombstones};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::SOCIAL_SCHEMA_VERSION;
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn oid(n: u32) -> ObjectRef {
    let mut digest = [0u8; 32];
    digest[..4].copy_from_slice(&n.to_be_bytes());
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        digest,
    )))
}

fn social_obj(id: u32, kind: SocialObjectKind, parent: Option<u32>) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind,
        author: "alice".to_owned(),
        created_claim: 0,
        parent_ref: parent.map(oid),
        content_ref: oid(10_000 + id),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    }
}

fn accepted(seq: u64, object: SocialObject) -> AcceptedEntry {
    AcceptedEntry { seq, object }
}

#[test]
fn spec_table_topic_and_comment_forest_ordering_and_filtering() {
    let board = oid(1);
    let topics = vec![
        accepted(20, social_obj(200, SocialObjectKind::Topic, Some(1))),
        accepted(10, social_obj(100, SocialObjectKind::Topic, Some(1))),
        accepted(15, social_obj(150, SocialObjectKind::Comment, Some(1))),
    ];

    let comments = HashMap::from([(
        oid(100),
        vec![
            accepted(3, social_obj(103, SocialObjectKind::Comment, Some(101))),
            accepted(1, social_obj(101, SocialObjectKind::Comment, Some(100))),
            accepted(2, social_obj(102, SocialObjectKind::Comment, Some(101))),
            accepted(99, social_obj(101, SocialObjectKind::Comment, Some(100))),
            accepted(4, social_obj(104, SocialObjectKind::Topic, Some(100))),
        ],
    )]);

    let view = project_board(&board, &topics, &comments);
    assert_eq!(view.board, board);
    assert!(view.token.is_none());

    let topic_seqs: Vec<u64> = view.topics.iter().map(|t| t.seq).collect();
    assert_eq!(topic_seqs, vec![10, 20]);

    let t10 = &view.topics[0];
    assert_eq!(t10.children.len(), 1);
    let c1 = &t10.children[0];
    assert_eq!(c1.seq, 1);
    assert!(!c1.orphaned);
    let reply_seqs: Vec<u64> = c1.children.iter().map(|c| c.seq).collect();
    assert_eq!(reply_seqs, vec![2, 3]);
}

#[test]
fn spec_table_tombstones_promote_descendants_and_flag_orphans() {
    let board = oid(1);
    let topics = vec![
        accepted(1, social_obj(10, SocialObjectKind::Topic, Some(1))),
        accepted(2, social_obj(20, SocialObjectKind::Topic, Some(1))),
    ];
    let comments = HashMap::from([(
        oid(10),
        vec![
            accepted(1, social_obj(11, SocialObjectKind::Comment, Some(10))),
            accepted(2, social_obj(12, SocialObjectKind::Comment, Some(11))),
            accepted(3, social_obj(13, SocialObjectKind::Comment, Some(999))),
            accepted(4, social_obj(14, SocialObjectKind::Comment, Some(14))),
        ],
    )]);
    let tombstones = HashSet::from([oid(20), oid(11)]);

    let view = project_board_with_tombstones(&board, &topics, &comments, &tombstones);
    assert_eq!(view.topics.len(), 1);
    assert_eq!(view.topics[0].topic.object_id, oid(10));

    let roots = &view.topics[0].children;
    let root_summary: Vec<(u64, bool)> = roots.iter().map(|c| (c.seq, c.orphaned)).collect();
    assert_eq!(root_summary, vec![(2, true), (3, true), (4, true)]);
}

#[test]
fn spec_table_parent_cycle_renders_back_reference_without_dropping() {
    let board = oid(1);
    let topics = vec![accepted(
        1,
        social_obj(10, SocialObjectKind::Topic, Some(1)),
    )];
    let comments = HashMap::from([(
        oid(10),
        vec![
            accepted(1, social_obj(11, SocialObjectKind::Comment, Some(12))),
            accepted(2, social_obj(12, SocialObjectKind::Comment, Some(11))),
        ],
    )]);

    let view = project_board(&board, &topics, &comments);
    let roots = &view.topics[0].children;
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].seq, 1);
    assert!(roots[0].orphaned);
    assert_eq!(roots[0].children.len(), 1);
    assert_eq!(roots[0].children[0].seq, 2);
    assert_eq!(roots[0].children[0].children.len(), 1);
    assert_eq!(
        roots[0].children[0].children[0].back_reference,
        Some(oid(11))
    );
}
