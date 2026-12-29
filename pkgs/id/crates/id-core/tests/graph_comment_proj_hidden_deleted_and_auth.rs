//! Integration tests pinning hidden, deleted, and access-predicate filters in
//! `id_core::graph::comment_projection::carried_comments`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::graph::comment_projection::{CommentFilters, carried_comments};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{SucceedsEdge, Version, VersionDag};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

const fn oid(n: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [n; 32],
    )))
}

fn comment(id: u8, target: u8, author: &str) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Comment,
        author: author.to_owned(),
        created_claim: u64::from(id),
        parent_ref: Some(oid(target)),
        content_ref: oid(100 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn hidden_deleted_and_unauthorized_comments_are_omitted() {
    let mut dag = VersionDag::new();
    for v in [1u8, 2] {
        dag.add_version(Version {
            id: oid(v),
            logical_object: Term::typed(7, b"doc".to_vec()),
            schema: 1,
        })
        .unwrap();
    }
    dag.admit(SucceedsEdge::new(oid(2), oid(1))).unwrap();

    let comments = vec![
        comment(10, 1, "alice"),
        comment(11, 1, "alice"),
        comment(12, 1, "blocked"),
        comment(13, 2, "alice"),
    ];

    let filters = CommentFilters {
        hidden: HashSet::from([oid(10)]),
        deleted: HashSet::from([oid(11)]),
    };

    let carried = carried_comments(&dag, &comments, &oid(2), &filters, |c| {
        c.author != "blocked"
    });
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].comment_id, oid(13));
    assert!(!carried[0].old_version);
}
