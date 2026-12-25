//! Board view subtree freshness tokens (slice 3, #13096).
//!
//! Oracle: **fixtures** plus the #13094 check semantics. Fixed
//! append-list fixtures pin token issuance (one view token, one per
//! rendered topic), the folded-subtree render (token alone), and the
//! issue's acceptance test 3: a folded subtree's token checks
//! nothing-new against unchanged lists, and delta after a new
//! comment lands. Tombstone-revision advances also flip the verdict
//! (tokens cover the filtered projection, design §2.3 step 4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_core::freshness::{FreshnessVerdict, InputAdvance, InputFrontier};
use id_core::graph::board_view::{
    AcceptedEntry, BoardListMarks, ListMark, board_frontier, board_view_id, check_board_token,
    comments_frontier, fold_comment_subtree, project_board_with_tokens, topic_view_id,
};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

const fn oid(n: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [n; 32],
    )))
}

fn topic(id: u8) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Topic,
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: None,
        content_ref: oid(100 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

fn comment(id: u8, parent: Option<u8>) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Comment,
        author: "alice".to_owned(),
        created_claim: u64::from(id),
        parent_ref: parent.map(oid),
        content_ref: oid(100 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

const fn entry(seq: u64, object: SocialObject) -> AcceptedEntry {
    AcceptedEntry { seq, object }
}

const fn mark(head_seq: u64, tombstone_revision: u64) -> ListMark {
    ListMark {
        head_seq,
        tombstone_revision,
    }
}

fn server_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

/// Board 1, topic 2 (comments 3 <- 4), topic 5 (comment 6).
/// Marks: topics head 2 rev 0; topic-2 comments head 2 rev 0;
/// topic-5 comments head 1 rev 0.
fn fixture() -> (
    ObjectRef,
    Vec<AcceptedEntry>,
    HashMap<ObjectRef, Vec<AcceptedEntry>>,
    BoardListMarks,
) {
    let board = oid(1);
    let topics = vec![entry(1, topic(2)), entry(2, topic(5))];
    let mut comments: HashMap<ObjectRef, Vec<AcceptedEntry>> = HashMap::new();
    comments.insert(
        oid(2),
        vec![entry(1, comment(3, Some(2))), entry(2, comment(4, Some(3)))],
    );
    comments.insert(oid(5), vec![entry(1, comment(6, Some(5)))]);
    let mut marks = BoardListMarks {
        topics: mark(2, 0),
        comments_by_topic: HashMap::new(),
    };
    marks.comments_by_topic.insert(oid(2), mark(2, 0));
    marks.comments_by_topic.insert(oid(5), mark(1, 0));
    (board, topics, comments, marks)
}

const POLICY: u64 = 1;
const ISSUED_AT: u64 = 1_700_000_000_000;

#[test]
fn issuance_attaches_one_view_token_and_one_per_topic() {
    let (board, topics, comments, marks) = fixture();
    let key = server_key();
    let view = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();

    let view_token = view.token.as_ref().expect("view token issued");
    assert_eq!(view_token.view_id, board_view_id(&board, POLICY));
    assert!(view_token.verify_signature());
    // The view frontier covers topics + both comments lists.
    assert_eq!(view_token.frontier.len(), 3);

    assert_eq!(view.topics.len(), 2);
    for topic_node in &view.topics {
        let token = topic_node.token.as_ref().expect("topic token issued");
        assert_eq!(
            token.view_id,
            topic_view_id(&board, &topic_node.topic.object_id, POLICY)
        );
        assert!(token.verify_signature());
        assert_eq!(token.frontier.len(), 1);
    }
    // Unfolded comment nodes carry no token (design §2.2: token only
    // when folded).
    assert!(view.topics[0].children[0].token.is_none());
}

#[test]
fn folded_subtree_token_checks_nothing_new_then_delta_after_new_comment() {
    // Issue acceptance test 3.
    let (board, topics, comments, marks) = fixture();
    let key = server_key();
    let server = key.verifying_key();
    let view = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();

    // Fold topic 2's root comment subtree (comment 3, child 4).
    let root = &view.topics[0].children[0];
    assert_eq!(root.children.len(), 1);
    let folded = fold_comment_subtree(
        root,
        &board,
        &oid(2),
        marks.comments_by_topic[&oid(2)],
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();
    assert!(folded.children.is_empty(), "folded renders token alone");
    let token = folded.token.as_ref().expect("folded token");
    assert!(token.verify_signature());

    let view_id = token.view_id;
    // Unchanged lists: nothing new.
    let current = comments_frontier(&oid(2), mark(2, 0));
    let verdict = check_board_token(
        Some(token),
        &view_id,
        &server,
        &current,
        &comments_frontier(&oid(2), mark(0, 0)),
    );
    assert_eq!(verdict, FreshnessVerdict::NothingNew);

    // A new comment lands (head_seq 2 -> 3): delta naming the
    // comments input, after the token's position.
    let advanced = comments_frontier(&oid(2), mark(3, 0));
    let verdict = check_board_token(
        Some(token),
        &view_id,
        &server,
        &advanced,
        &comments_frontier(&oid(2), mark(0, 0)),
    );
    let FreshnessVerdict::Delta { advanced: inputs } = verdict else {
        panic!("expected Delta, got {verdict:?}");
    };
    assert_eq!(inputs.len(), 1);
    assert_eq!(
        inputs[0],
        InputAdvance {
            input: inputs[0].input.clone(),
            after: InputFrontier::list(2, 0),
        }
    );
    assert!(
        inputs[0].input.as_str().starts_with("comments:"),
        "delta names the comments input: {}",
        inputs[0].input
    );
}

#[test]
fn tombstone_revision_advance_flips_topic_token_to_delta() {
    // Tokens cover the filtered projection: a new tombstone (same
    // head_seq, revision +1) is a delta, not nothing-new.
    let (board, topics, comments, marks) = fixture();
    let key = server_key();
    let server = key.verifying_key();
    let view = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();
    let token = view.topics[0].token.as_ref().unwrap();
    let verdict = check_board_token(
        Some(token),
        &topic_view_id(&board, &oid(2), POLICY),
        &server,
        &comments_frontier(&oid(2), mark(2, 1)),
        &comments_frontier(&oid(2), mark(0, 0)),
    );
    assert!(
        matches!(verdict, FreshnessVerdict::Delta { .. }),
        "{verdict:?}"
    );
}

#[test]
fn view_token_checks_nothing_new_and_delta_on_any_list() {
    let (board, topics, comments, marks) = fixture();
    let key = server_key();
    let server = key.verifying_key();
    let view = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();
    let token = view.token.as_ref().unwrap();
    let view_id = board_view_id(&board, POLICY);
    let rendered: Vec<ObjectRef> = view.topics.iter().map(|t| t.topic.object_id).collect();

    let current = board_frontier(&rendered, &marks);
    assert_eq!(
        check_board_token(
            Some(token),
            &view_id,
            &server,
            &current,
            &board_frontier(&rendered, &marks)
        ),
        FreshnessVerdict::NothingNew
    );

    // Topic 5's comments advance: the view-level check reports delta.
    let mut marks2 = marks.clone();
    marks2.comments_by_topic.insert(oid(5), mark(2, 0));
    let verdict = check_board_token(
        Some(token),
        &view_id,
        &server,
        &board_frontier(&rendered, &marks2),
        &board_frontier(&rendered, &marks),
    );
    assert!(
        matches!(verdict, FreshnessVerdict::Delta { .. }),
        "{verdict:?}"
    );
}

#[test]
fn missing_mark_for_rendered_topic_fails_issuance() {
    let (board, topics, comments, mut marks) = fixture();
    marks.comments_by_topic.remove(&oid(5));
    let err = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &server_key(),
    )
    .unwrap_err();
    assert!(
        matches!(
            err,
            id_core::graph::board_view::BoardTokenError::MissingCommentsMark { .. }
        ),
        "{err:?}"
    );
}

#[test]
fn foreign_or_wrong_view_token_is_no_token() {
    let (board, topics, comments, marks) = fixture();
    let key = server_key();
    let view = project_board_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        &marks,
        POLICY,
        ISSUED_AT,
        &key,
    )
    .unwrap();
    let token = view.topics[0].token.as_ref().unwrap();
    // Checked under the whole-view id (a different view): NoToken.
    let verdict = check_board_token(
        Some(token),
        &board_view_id(&board, POLICY),
        &key.verifying_key(),
        &comments_frontier(&oid(2), mark(2, 0)),
        &comments_frontier(&oid(2), mark(0, 0)),
    );
    assert_eq!(verdict, FreshnessVerdict::NoToken);
    // A policy-revision change mints a new view id: old token is
    // foreign to it.
    let verdict = check_board_token(
        Some(token),
        &topic_view_id(&board, &oid(2), POLICY + 1),
        &key.verifying_key(),
        &comments_frontier(&oid(2), mark(2, 0)),
        &comments_frontier(&oid(2), mark(0, 0)),
    );
    assert_eq!(verdict, FreshnessVerdict::NoToken);
}
