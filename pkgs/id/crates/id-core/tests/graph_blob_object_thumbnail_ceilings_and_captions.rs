//! ABI.md drift audit (20261228-052309, base `9cb51103d89b`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageGraph, BlobLineageKind, BlobObjectError,
    BlobObjectV1, BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, OpenedBlobObject,
};
use id_core::signed_envelope::LogicalGraphId;

fn sign_blob(
    logical: u8,
    payload: &[u8],
    enc: BlobEncryptionProfile,
    residency: BlobResidencyScope,
    key: &SigningKey,
) -> OpenedBlobObject {
    let blob = BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(payload),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: payload.len() as u64,
        media_type: "image/png".to_owned(),
        encryption: enc,
        residency_scope: residency,
        metadata: None,
    };
    blob.sign(LogicalGraphId::new([5u8; 32]), "ctx", "bob", key)
        .unwrap()
}

#[test]
fn thumbnail_enforces_ceilings_and_non_relaxing_authority() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let eu = BlobResidencyScope::Scoped {
        jurisdictions: std::iter::once("eu-west".to_owned()).collect::<BTreeSet<_>>(),
    };
    let eu_us = BlobResidencyScope::Scoped {
        jurisdictions: ["eu-west".to_owned(), "us-east".to_owned()]
            .into_iter()
            .collect::<BTreeSet<_>>(),
    };

    let source = sign_blob(
        1,
        &vec![0xAAu8; 256],
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        eu.clone(),
        &key,
    );
    let good_thumb = sign_blob(
        2,
        &vec![0xBBu8; 64],
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        eu.clone(),
        &key,
    );
    let oversized_thumb = sign_blob(
        3,
        &vec![0xCCu8; 300],
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        eu.clone(),
        &key,
    );
    let weak_enc_thumb = sign_blob(
        4,
        &vec![0xDDu8; 32],
        BlobEncryptionProfile::Plaintext,
        eu,
        &key,
    );
    let relaxed_res_thumb = sign_blob(
        5,
        &vec![0xEEu8; 32],
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        eu_us,
        &key,
    );

    let mut graph = BlobLineageGraph::new();
    for item in [
        &source,
        &good_thumb,
        &oversized_thumb,
        &weak_enc_thumb,
        &relaxed_res_thumb,
    ] {
        graph.register(item).unwrap();
    }

    assert!(matches!(
        graph.add_edge(BlobLineageEdge {
            from: good_thumb.id,
            to: source.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 32
            },
        }),
        Err(BlobObjectError::ThumbnailCeilingExceeded {
            preview_bytes: 64,
            limit_bytes: 32
        })
    ));

    assert!(matches!(
        graph.add_edge(BlobLineageEdge {
            from: oversized_thumb.id,
            to: source.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 512
            },
        }),
        Err(BlobObjectError::ThumbnailCeilingExceeded {
            preview_bytes: 300,
            limit_bytes: 256
        })
    ));

    assert!(matches!(
        graph.add_edge(BlobLineageEdge {
            from: weak_enc_thumb.id,
            to: source.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 128
            },
        }),
        Err(BlobObjectError::ThumbnailAuthorityRelaxation(_))
    ));

    assert!(matches!(
        graph.add_edge(BlobLineageEdge {
            from: relaxed_res_thumb.id,
            to: source.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 128
            },
        }),
        Err(BlobObjectError::ThumbnailAuthorityRelaxation(_))
    ));

    let ok_edge = BlobLineageEdge {
        from: good_thumb.id,
        to: source.id,
        kind: BlobLineageKind::ThumbnailOf {
            max_decode_bytes: 128,
        },
    };
    graph.add_edge(ok_edge.clone()).unwrap();
    assert_eq!(graph.thumbnails_of(&source.id), vec![ok_edge]);
}

#[test]
fn caption_validation_and_error_classes() {
    let key = SigningKey::from_bytes(&[14u8; 32]);
    let src = sign_blob(
        6,
        b"video bytes",
        BlobEncryptionProfile::Plaintext,
        BlobResidencyScope::Unscoped,
        &key,
    );
    let cap = sign_blob(
        7,
        b"WEBVTT",
        BlobEncryptionProfile::Plaintext,
        BlobResidencyScope::Unscoped,
        &key,
    );

    let mut graph = BlobLineageGraph::new();
    graph.register(&src).unwrap();
    graph.register(&cap).unwrap();

    assert!(matches!(
        graph.add_edge(BlobLineageEdge {
            from: cap.id,
            to: src.id,
            kind: BlobLineageKind::CaptionFor {
                language: "BAD LANG".to_owned()
            },
        }),
        Err(BlobObjectError::InvalidField {
            field: "caption.language",
            ..
        })
    ));

    let edge = BlobLineageEdge {
        from: cap.id,
        to: src.id,
        kind: BlobLineageKind::CaptionFor {
            language: "en".to_owned(),
        },
    };
    graph.add_edge(edge.clone()).unwrap();
    assert_eq!(graph.captions_of(&src.id), vec![edge]);

    assert_eq!(BlobObjectError::SelfEdge.class(), "self_edge");
    assert_eq!(BlobObjectError::LineageCycle.class(), "lineage_cycle");
    assert_eq!(BlobObjectError::DigestMismatch.class(), "digest_mismatch");
    assert_eq!(
        BlobObjectError::ThumbnailAuthorityRelaxation("x".to_owned()).class(),
        "authority_relaxation"
    );
}
