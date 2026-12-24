#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobLineageEdge, BlobLineageKind, caption_for_predicate, derives_from_predicate,
    thumbnail_of_predicate,
};
use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::succeeds_predicate;
use id_core::signed_envelope::EnvelopeId;

fn env_id(tag: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_content_id(tag))
}

#[test]
fn lineage_edge_cbor_and_triple_projection_cover_all_kinds() {
    let from = env_id(b"from-blob");
    let to = env_id(b"to-blob");

    let cases = [
        (BlobLineageKind::Succeeds, succeeds_predicate()),
        (
            BlobLineageKind::DerivesFrom {
                transform_recipe_id: "resize-webp".to_owned(),
                transform_version: 2,
                producer_revision: "rev-abc123".to_owned(),
            },
            derives_from_predicate(),
        ),
        (
            BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 65_536,
            },
            thumbnail_of_predicate(),
        ),
        (
            BlobLineageKind::CaptionFor {
                language: "en-us".to_owned(),
            },
            caption_for_predicate(),
        ),
    ];

    for (kind, expected_pred) in cases {
        let edge = BlobLineageEdge { from, to, kind };
        let triple = edge.to_triple();
        assert_eq!(triple.subject, Term::Object(ObjectRef::Envelope(from)));
        assert_eq!(triple.predicate, expected_pred);
        assert_eq!(triple.object, Term::Object(ObjectRef::Envelope(to)));

        let bytes = edge.to_cbor_bytes().unwrap();
        let decoded = BlobLineageEdge::from_cbor_bytes(&bytes).unwrap();
        assert_eq!(decoded, edge);
    }
}

#[test]
fn lineage_edge_ord_is_total_and_deterministic() {
    let a = env_id(b"a");
    let b = env_id(b"b");
    let e1 = BlobLineageEdge {
        from: a,
        to: b,
        kind: BlobLineageKind::Succeeds,
    };
    let e2 = BlobLineageEdge {
        from: a,
        to: b,
        kind: BlobLineageKind::CaptionFor {
            language: "en".to_owned(),
        },
    };
    let mut list = vec![e2.clone(), e1.clone()];
    list.sort();
    assert_eq!(list[0], e1);
    assert_eq!(list[1], e2);
}
