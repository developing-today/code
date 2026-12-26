#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use ed25519_dalek::SigningKey;
use id_core::freshness::FreshnessVerdict;
use id_core::graph::board_view::{
    AcceptedEntry, ListMark, check_board_token, comment_view_id, comments_frontier,
    fold_comment_subtree, project_board,
};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn fold_comment_subtree_mints_comment_view_token_and_clears_children() {
    let board = cref(1);
    let topic = cref(10);
    let c1 = cref(20);
    let c2 = cref(21);
    let key = SigningKey::from_bytes(&[3; 32]);

    let topics = vec![AcceptedEntry {
        seq: 1,
        object: SocialObject {
            object_id: topic,
            kind: SocialObjectKind::Topic,
            author: "alice".to_owned(),
            created_claim: 1,
            parent_ref: Some(board),
            content_ref: cref(100),
            schema_version: 1,
            succeeds_ref: None,
            target_ref: None,
        },
    }];
    let comments = HashMap::from([(
        topic,
        vec![
            AcceptedEntry {
                seq: 1,
                object: SocialObject {
                    object_id: c1,
                    kind: SocialObjectKind::Comment,
                    author: "alice".to_owned(),
                    created_claim: 2,
                    parent_ref: Some(topic),
                    content_ref: cref(101),
                    schema_version: 1,
                    succeeds_ref: None,
                    target_ref: None,
                },
            },
            AcceptedEntry {
                seq: 2,
                object: SocialObject {
                    object_id: c2,
                    kind: SocialObjectKind::Comment,
                    author: "bob".to_owned(),
                    created_claim: 3,
                    parent_ref: Some(c1),
                    content_ref: cref(102),
                    schema_version: 1,
                    succeeds_ref: None,
                    target_ref: None,
                },
            },
        ],
    )]);

    let view = project_board(&board, &topics, &comments);
    let root_comment = &view.topics[0].children[0];
    assert_eq!(root_comment.children.len(), 1);

    let mark = ListMark {
        head_seq: 2,
        tombstone_revision: 0,
    };
    let folded = fold_comment_subtree(root_comment, &board, &topic, mark, 1, 500, &key).unwrap();
    assert!(folded.folded);
    assert_eq!(
        folded.children,
        [] as [id_core::graph::board_view::CommentNode; 0]
    );
    assert!(folded.token.is_some());

    let f = comments_frontier(&topic, mark);
    assert_eq!(
        check_board_token(
            folded.token.as_ref(),
            &comment_view_id(&board, &topic, &c1, 1),
            &key.verifying_key(),
            &f,
            &f,
        ),
        FreshnessVerdict::NothingNew
    );
}
