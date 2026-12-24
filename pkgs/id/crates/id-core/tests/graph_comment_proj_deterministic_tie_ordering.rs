//! Integration tests pinning deterministic `ref_order_key` tie-breaking in
//! `id_core::graph::comment_projection::carried_comments`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::comment_projection::{CommentFilters, carried_comments};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{Version, VersionDag, ref_order_key};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

const fn oid(n: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [n; 32],
    )))
}

fn comment(id: u8, target: u8) -> SocialObject {
    SocialObject {
        object_id: oid(id),
        kind: SocialObjectKind::Comment,
        author: "dave".to_owned(),
        created_claim: u64::from(id),
        parent_ref: Some(oid(target)),
        content_ref: oid(100 + id),
        schema_version: 1,
        succeeds_ref: None,
        target_ref: None,
    }
}

#[test]
fn same_distance_comments_sort_by_ref_order_key_independently_of_input_order() {
    let mut dag = VersionDag::new();
    dag.add_version(Version {
        id: oid(1),
        logical_object: Term::typed(7, b"doc".to_vec()),
        schema: 1,
    })
    .unwrap();

    let forward = vec![comment(30, 1), comment(10, 1), comment(20, 1)];
    let reversed = vec![comment(20, 1), comment(10, 1), comment(30, 1)];

    let out_fwd = carried_comments(&dag, &forward, &oid(1), &CommentFilters::default(), |_| {
        true
    });
    let out_rev = carried_comments(&dag, &reversed, &oid(1), &CommentFilters::default(), |_| {
        true
    });

    assert_eq!(out_fwd, out_rev);
    let keys: Vec<_> = out_fwd
        .iter()
        .map(|c| ref_order_key(&c.comment_id))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}
