#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};

use ed25519_dalek::SigningKey;
use id_core::freshness::FreshnessVerdict;
use id_core::graph::board_view::{
    AcceptedEntry, BoardListMarks, BoardTokenError, ListMark, board_frontier, board_view_id,
    check_board_token, comments_frontier, project_board_with_tokens, topic_view_id,
};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn board_and_topic_tokens_verify_nothing_new_delta_and_missing_mark_error() {
    let board = cref(1);
    let topic_id = cref(10);
    let key = SigningKey::from_bytes(&[7; 32]);
    let other_key = SigningKey::from_bytes(&[8; 32]);

    let topics = vec![AcceptedEntry {
        seq: 1,
        object: SocialObject {
            object_id: topic_id,
            kind: SocialObjectKind::Topic,
            author: "alice".to_owned(),
            created_claim: 1,
            parent_ref: Some(board),
            content_ref: cref(11),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        },
    }];

    // Missing comments mark for rendered topic fails closed.
    let empty_marks = BoardListMarks {
        topics: ListMark {
            head_seq: 1,
            tombstone_revision: 0,
        },
        comments_by_topic: HashMap::new(),
    };
    assert_eq!(
        project_board_with_tokens(
            &board,
            &topics,
            &HashMap::new(),
            &HashSet::new(),
            &empty_marks,
            1,
            1_000,
            &key
        ),
        Err(BoardTokenError::MissingCommentsMark { topic: topic_id })
    );

    let mark = ListMark {
        head_seq: 5,
        tombstone_revision: 1,
    };
    let marks = BoardListMarks {
        topics: ListMark {
            head_seq: 1,
            tombstone_revision: 0,
        },
        comments_by_topic: HashMap::from([(topic_id, mark)]),
    };
    let view = project_board_with_tokens(
        &board,
        &topics,
        &HashMap::new(),
        &HashSet::new(),
        &marks,
        1,
        1_000,
        &key,
    )
    .unwrap();

    let oldest = board_frontier(&[topic_id], &marks);
    let current = board_frontier(&[topic_id], &marks);
    assert_eq!(
        check_board_token(
            view.token.as_ref(),
            &board_view_id(&board, 1),
            &key.verifying_key(),
            &current,
            &oldest,
        ),
        FreshnessVerdict::NothingNew
    );

    // Wrong verifying key or bumped policy revision yields NoToken.
    assert_eq!(
        check_board_token(
            view.token.as_ref(),
            &board_view_id(&board, 1),
            &other_key.verifying_key(),
            &current,
            &oldest,
        ),
        FreshnessVerdict::NoToken
    );
    assert_eq!(
        check_board_token(
            view.token.as_ref(),
            &board_view_id(&board, 2),
            &key.verifying_key(),
            &current,
            &oldest,
        ),
        FreshnessVerdict::NoToken
    );

    // Advancing topic comments head_seq flips topic token check to Delta.
    let newer_mark = ListMark {
        head_seq: 6,
        tombstone_revision: 1,
    };
    let verdict = check_board_token(
        view.topics[0].token.as_ref(),
        &topic_view_id(&board, &topic_id, 1),
        &key.verifying_key(),
        &comments_frontier(&topic_id, newer_mark),
        &comments_frontier(&topic_id, mark),
    );
    assert!(matches!(verdict, FreshnessVerdict::Delta { .. }));
}
