//! Spec-derived table-driven integration tests for `id_core::graph::comment_projection`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::graph::comment_projection::{CarriedComment, CommentFilters, carried_comments};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{SucceedsEdge, Version, VersionDag};
use id_core::id_shape::{ContentId, HashProfile};

fn cref(tag: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn logical(name: &[u8]) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: name.to_vec(),
    }
}

fn mk_social(
    id: u8,
    kind: SocialObjectKind,
    parent: Option<ObjectRef>,
    author: &str,
) -> SocialObject {
    SocialObject {
        object_id: cref(id),
        kind,
        author: author.to_owned(),
        created_claim: 1,
        parent_ref: parent,
        content_ref: cref(250),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn linear_chain_carries_ancestor_comments_with_exact_distance_and_origin() {
    let mut dag = VersionDag::new();
    let doc = logical(b"doc-alpha");
    let v1 = cref(1);
    let v2 = cref(2);
    let v3 = cref(3);

    for v in [v1, v2, v3] {
        dag.add_version(Version {
            id: v,
            logical_object: doc.clone(),
            schema: 1,
        })
        .unwrap();
    }
    dag.admit(SucceedsEdge::new(v1, v2)).unwrap();
    dag.admit(SucceedsEdge::new(v2, v3)).unwrap();

    let comments = vec![
        mk_social(11, SocialObjectKind::Comment, Some(v1), "alice"),
        mk_social(12, SocialObjectKind::Comment, Some(v2), "bob"),
        mk_social(13, SocialObjectKind::Comment, Some(v3), "carol"),
    ];

    let projected = carried_comments(&dag, &comments, &v3, &CommentFilters::default(), |_| true);
    assert_eq!(
        projected,
        vec![
            CarriedComment {
                comment_id: cref(13),
                original_target: v3,
                origin_version: v3,
                old_version: false,
                distance: 0,
            },
            CarriedComment {
                comment_id: cref(12),
                original_target: v2,
                origin_version: v2,
                old_version: true,
                distance: 1,
            },
            CarriedComment {
                comment_id: cref(11),
                original_target: v1,
                origin_version: v1,
                old_version: true,
                distance: 2,
            },
        ]
    );

    // Selecting v1 does not pull descendant comments from v2 or v3.
    let at_v1 = carried_comments(&dag, &comments, &v1, &CommentFilters::default(), |_| true);
    assert_eq!(at_v1.len(), 1);
    assert_eq!(at_v1[0].comment_id, cref(11));
    assert_eq!(at_v1[0].distance, 0);
    assert!(!at_v1[0].old_version);
}

#[test]
fn diamond_dag_uses_shortest_bfs_distance_and_deterministic_ref_order() {
    let mut dag = VersionDag::new();
    let doc = logical(b"doc-diamond");
    let v1 = cref(1);
    let v2 = cref(2);
    let v3 = cref(3);
    let v4 = cref(4);

    for v in [v1, v2, v3, v4] {
        dag.add_version(Version {
            id: v,
            logical_object: doc.clone(),
            schema: 1,
        })
        .unwrap();
    }
    dag.admit(SucceedsEdge::new(v1, v2)).unwrap();
    dag.admit(SucceedsEdge::new(v2, v3)).unwrap();
    dag.admit(SucceedsEdge::new(v3, v4)).unwrap();
    // Direct shortcut from v1 to v4 makes v1 distance 1 instead of 3.
    dag.admit(SucceedsEdge::new(v1, v4)).unwrap();

    // Provide comments in reverse ref order to verify deterministic sorting.
    let comments = vec![
        mk_social(30, SocialObjectKind::Comment, Some(v4), "alice"),
        mk_social(20, SocialObjectKind::Comment, Some(v4), "bob"),
        mk_social(40, SocialObjectKind::Comment, Some(v1), "carol"),
    ];

    let projected = carried_comments(&dag, &comments, &v4, &CommentFilters::default(), |_| true);
    let summary: Vec<(ObjectRef, usize, bool)> = projected
        .iter()
        .map(|c| (c.comment_id, c.distance, c.old_version))
        .collect();
    assert_eq!(
        summary,
        vec![
            (cref(20), 0, false),
            (cref(30), 0, false),
            (cref(40), 1, true),
        ]
    );
}

#[test]
fn filters_authorization_kind_parent_and_dedup_table() {
    let mut dag = VersionDag::new();
    let doc = logical(b"doc-filter");
    let v1 = cref(1);
    let v2 = cref(2);
    let unrelated = cref(99);
    for v in [v1, v2, unrelated] {
        dag.add_version(Version {
            id: v,
            logical_object: doc.clone(),
            schema: 1,
        })
        .unwrap();
    }
    dag.admit(SucceedsEdge::new(v1, v2)).unwrap();

    let comments = vec![
        mk_social(10, SocialObjectKind::Comment, Some(v1), "allowed"),
        mk_social(10, SocialObjectKind::Comment, Some(v1), "allowed"), // duplicate id
        mk_social(11, SocialObjectKind::Topic, Some(v2), "allowed"),
        mk_social(12, SocialObjectKind::Reaction, Some(v2), "allowed"),
        mk_social(13, SocialObjectKind::FeedEntry, Some(v2), "allowed"),
        mk_social(14, SocialObjectKind::Profile, Some(v2), "allowed"),
        mk_social(15, SocialObjectKind::Comment, None, "allowed"),
        mk_social(16, SocialObjectKind::Comment, Some(unrelated), "allowed"),
        mk_social(17, SocialObjectKind::Comment, Some(v2), "allowed"), // hidden
        mk_social(18, SocialObjectKind::Comment, Some(v2), "allowed"), // deleted
        mk_social(19, SocialObjectKind::Comment, Some(v2), "denied"),  // unauthorized
        mk_social(20, SocialObjectKind::Comment, Some(v2), "allowed"),
    ];

    let mut hidden = HashSet::new();
    hidden.insert(cref(17));
    let mut deleted = HashSet::new();
    deleted.insert(cref(18));
    let filters = CommentFilters { hidden, deleted };

    let projected = carried_comments(&dag, &comments, &v2, &filters, |c| c.author == "allowed");
    let ids: Vec<(ObjectRef, usize)> = projected
        .iter()
        .map(|c| (c.comment_id, c.distance))
        .collect();
    assert_eq!(ids, vec![(cref(20), 0), (cref(10), 1)]);
}
