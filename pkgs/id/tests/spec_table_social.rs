//! Spec-derived test table for `id_core::graph::social` (#20793, #20785).
//!
//! Covers default traversal profile bounds, authorization filtering, cycle
//! back-references, depth and budget truncation, feed error classes, monotonic
//! ledger sequencing with exhaustion, generation rotation, and pinned cursor
//! `since`/`before` queries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_DEPTH, DEFAULT_MAX_VISITED, FeedError, FeedLedger, FeedScope,
    SocialObject, SocialObjectKind, SourcePosition, TraversalMark, TraversalProfile, traverse,
};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

fn obj_ref(seed: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn social_obj(id: u8, kind: SocialObjectKind, author: &str, parent: Option<u8>) -> SocialObject {
    SocialObject {
        object_id: obj_ref(id),
        kind,
        author: author.to_owned(),
        created_claim: u64::from(id),
        parent_ref: parent.map(obj_ref),
        content_ref: obj_ref(id.wrapping_add(100)),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

fn scope(server: &str, tenant: &str, fp: u8) -> FeedScope {
    FeedScope {
        server_id: server.to_owned(),
        tenant_id: tenant.to_owned(),
        query_fingerprint: [fp; 32],
    }
}

fn src_pos(auth: &str, epoch: u64, seq: u64, obj: u8) -> SourcePosition {
    SourcePosition {
        source_authority: auth.to_owned(),
        source_epoch: epoch,
        source_sequence: seq,
        source_object_id: obj_ref(obj),
    }
}

#[test]
fn social_constants_and_default_traversal_profile() {
    assert_eq!(DEFAULT_MAX_DEPTH, 32);
    assert_eq!(DEFAULT_MAX_VISITED, 2_000);
    assert_eq!(DEFAULT_MAX_BYTES, 8 * 1024 * 1024);
    assert_eq!(
        TraversalProfile::default(),
        TraversalProfile {
            max_depth: DEFAULT_MAX_DEPTH,
            max_visited: DEFAULT_MAX_VISITED,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    );
}

#[test]
fn social_traverse_filters_unauthorized_and_marks_cycle_back_reference() {
    let root = social_obj(1, SocialObjectKind::Topic, "alice", Some(2));
    let child_ok = social_obj(2, SocialObjectKind::Comment, "alice", Some(1));
    let child_denied = social_obj(3, SocialObjectKind::Comment, "mallory", Some(1));
    let grandchild_under_denied = social_obj(4, SocialObjectKind::Comment, "alice", Some(3));
    let objects = vec![root, child_ok, child_denied, grandchild_under_denied];

    let result = traverse(&objects, &obj_ref(1), &TraversalProfile::default(), |o| {
        o.author == "alice"
    });
    assert!(result.complete);
    assert_eq!(result.entries.len(), 3);
    assert_eq!(result.entries[0].object_id, obj_ref(1));
    assert_eq!(result.entries[0].depth, 0);
    assert_eq!(result.entries[0].mark, TraversalMark::Expanded);
    assert_eq!(result.entries[1].object_id, obj_ref(2));
    assert_eq!(result.entries[1].depth, 1);
    assert_eq!(result.entries[1].mark, TraversalMark::Expanded);
    assert_eq!(result.entries[2].object_id, obj_ref(1));
    assert_eq!(result.entries[2].depth, 2);
    assert_eq!(result.entries[2].mark, TraversalMark::BackReference);
}

#[test]
fn social_traverse_depth_and_budget_truncation_table() {
    let n0 = social_obj(1, SocialObjectKind::Topic, "a", None);
    let n1 = social_obj(2, SocialObjectKind::Comment, "a", Some(1));
    let n2 = social_obj(3, SocialObjectKind::Comment, "a", Some(2));
    let objects = vec![n0, n1, n2];

    let depth_limited = traverse(
        &objects,
        &obj_ref(1),
        &TraversalProfile {
            max_depth: 1,
            max_visited: 100,
            max_bytes: 100_000,
        },
        |_| true,
    );
    assert!(!depth_limited.complete);
    assert_eq!(
        depth_limited.entries.last().unwrap().mark,
        TraversalMark::TruncatedDepth
    );

    let visited_limited = traverse(
        &objects,
        &obj_ref(1),
        &TraversalProfile {
            max_depth: 10,
            max_visited: 1,
            max_bytes: 100_000,
        },
        |_| true,
    );
    assert!(!visited_limited.complete);
    assert_eq!(
        visited_limited.entries.last().unwrap().mark,
        TraversalMark::TruncatedBudget
    );

    let bytes_limited = traverse(
        &objects,
        &obj_ref(1),
        &TraversalProfile {
            max_depth: 10,
            max_visited: 100,
            max_bytes: 70,
        },
        |_| true,
    );
    assert!(!bytes_limited.complete);
    assert_eq!(
        bytes_limited.entries.last().unwrap().mark,
        TraversalMark::TruncatedBudget
    );
}

#[test]
fn social_feed_error_classes_duplicate_and_sequence_exhaustion() {
    let cases: [(FeedError, &str); 4] = [
        (FeedError::CursorExpired, "cursor_expired"),
        (FeedError::CursorMismatch, "cursor_mismatch"),
        (FeedError::DuplicateEntry, "duplicate_entry"),
        (FeedError::SequenceExhausted, "sequence_exhausted"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }

    let mut ledger = FeedLedger::new(scope("srv-1", "t-1", 7));
    assert_eq!(ledger.generation(), 1);
    let e1 = ledger
        .append("e1".to_owned(), obj_ref(1), src_pos("auth-a", 1, 1, 1))
        .unwrap();
    assert_eq!(e1.last_projection_seq, 1);
    assert_eq!(
        ledger
            .append("e1".to_owned(), obj_ref(2), src_pos("auth-a", 1, 2, 2))
            .unwrap_err(),
        FeedError::DuplicateEntry
    );

    let mut maxed = FeedLedger::restored(scope("srv-1", "t-1", 7), 2, u64::MAX);
    let last = maxed
        .append("e-max".to_owned(), obj_ref(3), src_pos("auth-a", 1, 1, 3))
        .unwrap();
    assert_eq!(last.last_projection_seq, u64::MAX);
    assert_eq!(
        maxed
            .append("e-over".to_owned(), obj_ref(4), src_pos("auth-a", 1, 2, 4))
            .unwrap_err(),
        FeedError::SequenceExhausted
    );
}

#[test]
fn social_feed_cursor_since_before_scope_and_generation_rotation() {
    let s = scope("srv-1", "t-1", 9);
    let mut ledger = FeedLedger::new(s.clone());
    ledger
        .append("e1".to_owned(), obj_ref(1), src_pos("auth-a", 1, 1, 1))
        .unwrap();
    ledger
        .append("e2".to_owned(), obj_ref(2), src_pos("auth-a", 1, 2, 2))
        .unwrap();
    let mid_cursor = ledger.cursor();
    ledger
        .append("e3".to_owned(), obj_ref(3), src_pos("auth-a", 1, 3, 3))
        .unwrap();

    // `e3` lies beyond `mid_cursor`'s pinned snapshot cutoff (seq 2), so `since` is empty.
    assert!(ledger.since(&mid_cursor).unwrap().is_empty());
    let before_mid = ledger.before(&mid_cursor).unwrap();
    assert_eq!(before_mid.len(), 1);
    assert_eq!(before_mid[0].entry_id, "e1");

    // A cursor pinned at head with `last_projection_seq` at e1 sees e2 and e3.
    let mut head_from_e1 = ledger.cursor();
    head_from_e1.last_projection_seq = 1;
    head_from_e1.last_entry_id = "e1".to_owned();
    let since_e1 = ledger.since(&head_from_e1).unwrap();
    let ids: Vec<&str> = since_e1.iter().map(|e| e.entry_id.as_str()).collect();
    assert_eq!(ids, vec!["e2", "e3"]);

    let mut wrong_scope = mid_cursor.clone();
    wrong_scope.tenant_id = "other-tenant".to_owned();
    assert_eq!(
        ledger.since(&wrong_scope).unwrap_err(),
        FeedError::CursorMismatch
    );

    ledger.rotate_generation();
    assert_eq!(ledger.generation(), 2);
    assert_eq!(
        ledger.since(&mid_cursor).unwrap_err(),
        FeedError::CursorExpired
    );
    let e4 = ledger
        .append("e4".to_owned(), obj_ref(4), src_pos("auth-a", 1, 4, 4))
        .unwrap();
    assert_eq!(e4.last_projection_seq, 4);
}
