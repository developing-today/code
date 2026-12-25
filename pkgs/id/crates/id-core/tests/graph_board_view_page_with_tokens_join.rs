#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_core::freshness::FreshnessVerdict;
use id_core::graph::board_view::{
    AcceptedEntry, BoardListMarks, BoardPageBudgets, BoardPageError, BoardTokenError, ListMark,
    board_frontier, board_view_id, check_board_token, project_board_page_with_tokens,
};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn paged_projection_with_tokens_covers_only_rendered_topics() {
    let board = cref(1);
    let t1 = cref(10);
    let t2 = cref(11);
    let key = SigningKey::from_bytes(&[9; 32]);

    let topics = vec![
        AcceptedEntry {
            seq: 1,
            object: SocialObject {
                object_id: t1,
                kind: SocialObjectKind::Topic,
                author: "a".to_owned(),
                created_claim: 1,
                parent_ref: Some(board),
                content_ref: cref(101),
                schema_version: 1,
                succeeds_ref: None,
                target_ref: None,
            },
        },
        AcceptedEntry {
            seq: 2,
            object: SocialObject {
                object_id: t2,
                kind: SocialObjectKind::Topic,
                author: "a".to_owned(),
                created_claim: 2,
                parent_ref: Some(board),
                content_ref: cref(102),
                schema_version: 1,
                succeeds_ref: None,
                target_ref: None,
            },
        },
    ];
    let comments = HashMap::from([
        (
            t1,
            vec![AcceptedEntry {
                seq: 1,
                object: SocialObject {
                    object_id: cref(20),
                    kind: SocialObjectKind::Comment,
                    author: "a".to_owned(),
                    created_claim: 3,
                    parent_ref: Some(t1),
                    content_ref: cref(103),
                    schema_version: 1,
                    succeeds_ref: None,
                    target_ref: None,
                },
            }],
        ),
        (
            t2,
            vec![AcceptedEntry {
                seq: 1,
                object: SocialObject {
                    object_id: cref(21),
                    kind: SocialObjectKind::Comment,
                    author: "a".to_owned(),
                    created_claim: 4,
                    parent_ref: Some(t2),
                    content_ref: cref(104),
                    schema_version: 1,
                    succeeds_ref: None,
                    target_ref: None,
                },
            }],
        ),
    ]);

    // Page 1 renders only t1; marks only needs t1 to succeed.
    let marks_t1_only = BoardListMarks {
        topics: ListMark {
            head_seq: 2,
            tombstone_revision: 0,
        },
        comments_by_topic: HashMap::from([(
            t1,
            ListMark {
                head_seq: 1,
                tombstone_revision: 0,
            },
        )]),
    };
    let budgets = BoardPageBudgets {
        max_depth: 4,
        max_nodes: 1,
        max_bytes: 1024 * 1024,
    };
    let p1 = project_board_page_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        budgets,
        None,
        &marks_t1_only,
        1,
        100,
        &key,
    )
    .unwrap();
    assert_eq!(p1.view.topics.len(), 1);
    assert!(p1.view.token.is_some());
    assert!(p1.view.topics[0].token.is_some());
    let f1 = board_frontier(&[t1], &marks_t1_only);
    assert_eq!(
        check_board_token(
            p1.view.token.as_ref(),
            &board_view_id(&board, 1),
            &key.verifying_key(),
            &f1,
            &f1,
        ),
        FreshnessVerdict::NothingNew
    );

    // Page 2 renders t2, which is missing from marks_t1_only -> Token(MissingCommentsMark).
    let err = project_board_page_with_tokens(
        &board,
        &topics,
        &comments,
        &HashSet::new(),
        budgets,
        p1.next_cursor.as_ref(),
        &marks_t1_only,
        1,
        100,
        &key,
    )
    .unwrap_err();
    assert_eq!(
        err,
        BoardPageError::Token(BoardTokenError::MissingCommentsMark { topic: t2 })
    );
}
