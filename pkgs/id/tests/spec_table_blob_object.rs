//! Spec-derived test table: Zero-Payload Blob Objects & Lineage (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/blob_object.rs`.
//!
//! - `BlobEncryptionProfile::confidentiality_rank` is strictly monotonic
//!   (`Plaintext = 0 < KeyedTenantAead = 1 < GroupE2ee = 2`), and
//!   `respects_source` forbids downgrading rank or regressing epochs.
//! - `BlobResidencyScope::respects_source` forbids relaxing a scoped fence to
//!   `Unscoped` or expanding its jurisdiction set.
//! - `BlobObjectV1::validate`, `payload_bytes`/`from_payload`, `sign`,
//!   `open_blob_object`, and `verify_bytes` enforce `RawBlake3_256`,
//!   `MAX_BAO_CHUNK_LOG`, `MAX_BLOB_BYTE_LEN`, RFC 6838 MIME syntax, and
//!   exact length + BLAKE3 digest verification (including 0-byte payloads).
//! - `BlobDeduplicationTier::validate_for_blob` and `dedup_partition_key`
//!   isolate multi-tenant AEAD partitions by `(tenant_id, jurisdiction)` and
//!   refuse mismatched encryption or residency profiles.
//! - `BlobLineageGraph` enforces known blobs, acyclic lineage, no self-edges,
//!   top-level media-type compatibility across `Succeeds`, and thumbnail
//!   decode-ceiling + non-relaxing authority rules.
//!
//! Coverage statement: covers `BlobEncryptionProfile`, `BlobResidencyScope`,
//! `SpriteGrid`, `BlobMetadata`, `BlobObjectV1`, `open_blob_object`,
//! `BlobDeduplicationTier`, `BlobLineageKind`, `BlobLineageEdge`,
//! `BlobLineageGraph`, and `BlobObjectError::class`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::blob_object::{
    BLOB_OBJECT_DOMAIN, BlobDeduplicationTier, BlobEncryptionProfile, BlobLineageEdge,
    BlobLineageGraph, BlobLineageKind, BlobMetadata, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, DEFAULT_BAO_CHUNK_LOG, LogicalBlobId, MAX_BAO_CHUNK_LOG, MAX_BLOB_BYTE_LEN,
    SpriteGrid, open_blob_object,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::LogicalGraphId;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn scoped(items: &[&str]) -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: items
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn make_blob(logical: u8, bytes: &[u8], media_type: &str) -> BlobObjectV1 {
    BlobObjectV1 {
        logical_id: LogicalBlobId::new([logical; 32]),
        content_id: raw_content_id(bytes),
        bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
        byte_len: bytes.len() as u64,
        media_type: media_type.to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    }
}

#[test]
fn encryption_and_residency_monotonicity_table() {
    let p = BlobEncryptionProfile::Plaintext;
    let a1 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    let a2 = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    let g1 = BlobEncryptionProfile::GroupE2ee { group_epoch: 1 };
    let g2 = BlobEncryptionProfile::GroupE2ee { group_epoch: 2 };

    assert_eq!(p.confidentiality_rank(), 0);
    assert_eq!(a1.confidentiality_rank(), 1);
    assert_eq!(g1.confidentiality_rank(), 2);
    assert!(p.is_plaintext());
    assert!(!a1.is_plaintext());
    assert!(!g1.is_plaintext());

    let enc_cases = [
        (p, p, true),
        (a1, p, true),
        (g1, a2, true),
        (a2, a1, true),
        (a1, a2, false),
        (p, a1, false),
        (a2, g1, false),
        (g2, g1, true),
        (g1, g2, false),
    ];
    for (derived, source, expected) in enc_cases {
        assert_eq!(derived.respects_source(source), expected);
    }

    let unscoped = BlobResidencyScope::Unscoped;
    let eu = scoped(&["eu-west"]);
    let eu_us = scoped(&["eu-west", "us-east"]);
    let us = scoped(&["us-east"]);

    assert!(unscoped.respects_source(&unscoped));
    assert!(eu.respects_source(&unscoped));
    assert!(!unscoped.respects_source(&eu));
    assert!(eu.respects_source(&eu_us));
    assert!(!eu_us.respects_source(&eu));
    assert!(!us.respects_source(&eu));

    let empty_scoped = scoped(&[]);
    assert!(matches!(
        empty_scoped.validate(),
        Err(BlobObjectError::InvalidField {
            field: "residency_scope.jurisdictions",
            ..
        })
    ));
}

#[test]
fn validate_sign_open_and_verify_bytes_table() {
    let k = key(3);
    let graph = LogicalGraphId::new([0x44; 32]);
    let dispatch = ProfileDispatch::default();

    let payload = b"deterministic blob payload";
    let mut blob = make_blob(1, payload, "image/png");
    blob.metadata = Some(BlobMetadata {
        width: Some(640),
        height: Some(480),
        duration_ms: None,
        codec: Some("png".to_owned()),
        sprite_grid: Some(SpriteGrid {
            columns: 4,
            rows: 2,
            tile_width: 160,
            tile_height: 240,
        }),
        sha256_export: Some([0xAB; 32]),
    });

    let cbor = blob.payload_bytes().unwrap();
    assert_eq!(BlobObjectV1::from_payload(&cbor).unwrap(), blob);

    let opened = blob.sign(graph, "ctx", "alice", &k).unwrap();
    assert_eq!(opened.envelope.body.domain, BLOB_OBJECT_DOMAIN);
    assert_eq!(
        open_blob_object(opened.envelope.clone(), &dispatch)
            .unwrap()
            .id,
        opened.id
    );

    opened.blob.verify_bytes(payload).unwrap();
    assert!(matches!(
        opened.blob.verify_bytes(&payload[..5]),
        Err(BlobObjectError::PayloadLengthMismatch {
            declared: 26,
            actual: 5
        })
    ));
    let mut flipped = payload.to_vec();
    flipped[0] ^= 0xFF;
    assert_eq!(
        opened.blob.verify_bytes(&flipped),
        Err(BlobObjectError::DigestMismatch)
    );

    // Boundary rejections: bao_chunk_log, byte_len, unsupported hash profile, zero sprite dim
    let mut bad_bao = make_blob(2, b"a", "text/plain");
    bad_bao.bao_chunk_log = MAX_BAO_CHUNK_LOG + 1;
    assert_eq!(bad_bao.validate().unwrap_err().class(), "malformed");

    let mut bad_len = make_blob(3, b"a", "text/plain");
    bad_len.byte_len = MAX_BLOB_BYTE_LEN + 1;
    assert_eq!(bad_len.validate().unwrap_err().class(), "malformed");

    let mut bad_profile = make_blob(4, b"a", "text/plain");
    bad_profile.content_id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x11; 32]);
    assert_eq!(bad_profile.validate().unwrap_err().class(), "unsupported");

    let mut bad_grid = make_blob(5, b"a", "image/png");
    bad_grid.metadata = Some(BlobMetadata {
        sprite_grid: Some(SpriteGrid {
            columns: 0,
            rows: 1,
            tile_width: 10,
            tile_height: 10,
        }),
        ..BlobMetadata::default()
    });
    assert!(matches!(
        bad_grid.validate(),
        Err(BlobObjectError::InvalidField {
            field: "metadata.sprite_grid",
            ..
        })
    ));
}

#[test]
fn deduplication_tiers_and_partition_isolation_table() {
    let cid = raw_content_id(b"same-bytes");

    let plain_unscoped = make_blob(1, b"same-bytes", "text/plain");
    let mut aead_eu = make_blob(2, b"same-bytes", "text/plain");
    aead_eu.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    aead_eu.residency_scope = scoped(&["eu-west"]);

    let local = BlobDeduplicationTier::LocalSingleUserPlaintext;
    let public = BlobDeduplicationTier::PublicImmutablePlaintext;
    let mt_t1_eu = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "eu-west".to_owned(),
    };
    let mt_t2_eu = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 2,
        jurisdiction: "eu-west".to_owned(),
    };
    let mt_t1_us = BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id: 1,
        jurisdiction: "us-east".to_owned(),
    };

    local.validate_for_blob(&plain_unscoped).unwrap();
    assert_eq!(
        local.validate_for_blob(&aead_eu).unwrap_err().class(),
        "dedup_policy"
    );

    public.validate_for_blob(&plain_unscoped).unwrap();
    let mut plain_eu = plain_unscoped.clone();
    plain_eu.residency_scope = scoped(&["eu-west"]);
    assert_eq!(
        public.validate_for_blob(&plain_eu).unwrap_err().class(),
        "dedup_policy"
    );

    mt_t1_eu.validate_for_blob(&aead_eu).unwrap();
    assert_eq!(
        mt_t1_eu
            .validate_for_blob(&plain_unscoped)
            .unwrap_err()
            .class(),
        "dedup_policy"
    );
    assert_eq!(
        mt_t1_us.validate_for_blob(&aead_eu).unwrap_err().class(),
        "dedup_policy"
    );

    // Distinct partitions yield distinct 32-byte keys for identical content
    let k1 = mt_t1_eu.dedup_partition_key(&cid);
    let k2 = mt_t2_eu.dedup_partition_key(&cid);
    let k3 = mt_t1_us.dedup_partition_key(&cid);
    assert_ne!(k1, k2);
    assert_ne!(k1, k3);
    assert_ne!(k2, k3);
}

#[test]
fn lineage_graph_succeeds_thumbnail_and_cycle_rules() {
    let k = key(9);
    let graph_id = LogicalGraphId::new([0x55; 32]);
    let mut lineage = BlobLineageGraph::new();

    let mut src_v1 = make_blob(10, b"source-image-bytes-v1-long", "image/png");
    src_v1.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    src_v1.residency_scope = scoped(&["eu-west"]);
    let o_v1 = src_v1.sign(graph_id, "ctx", "alice", &k).unwrap();

    let mut src_v2 = make_blob(10, b"source-image-bytes-v2-longer", "image/webp");
    src_v2.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    src_v2.residency_scope = scoped(&["eu-west"]);
    let o_v2 = src_v2.sign(graph_id, "ctx", "alice", &k).unwrap();

    let mut thumb_ok = make_blob(11, b"thumb", "image/webp");
    thumb_ok.encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    thumb_ok.residency_scope = scoped(&["eu-west"]);
    let o_thumb = thumb_ok.sign(graph_id, "ctx", "alice", &k).unwrap();

    let thumb_relaxed = make_blob(12, b"thumb", "image/webp");
    let o_thumb_relaxed = thumb_relaxed.sign(graph_id, "ctx", "alice", &k).unwrap();

    lineage.register(&o_v1).unwrap();
    lineage.register(&o_v2).unwrap();
    lineage.register(&o_thumb).unwrap();
    lineage.register(&o_thumb_relaxed).unwrap();

    // Self-edge refused
    let self_err = lineage
        .add_edge(BlobLineageEdge {
            from: o_v1.id,
            to: o_v1.id,
            kind: BlobLineageKind::Succeeds,
        })
        .unwrap_err();
    assert_eq!(self_err, BlobObjectError::SelfEdge);
    assert_eq!(self_err.class(), "self_edge");

    // Valid Succeeds edge advances head from v1 to v2
    lineage
        .add_edge(BlobLineageEdge {
            from: o_v1.id,
            to: o_v2.id,
            kind: BlobLineageKind::Succeeds,
        })
        .unwrap();
    assert_eq!(lineage.heads(LogicalBlobId::new([10; 32])), vec![o_v2.id]);
    assert_eq!(lineage.ancestors(&o_v2.id), vec![o_v1.id]);

    // Reverse edge introducing cycle refused
    let cyc_err = lineage
        .add_edge(BlobLineageEdge {
            from: o_v2.id,
            to: o_v1.id,
            kind: BlobLineageKind::Succeeds,
        })
        .unwrap_err();
    assert_eq!(cyc_err.class(), "lineage_cycle");

    // Thumbnail that relaxes encryption/residency is refused
    let relax_err = lineage
        .add_edge(BlobLineageEdge {
            from: o_thumb_relaxed.id,
            to: o_v2.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 1024,
            },
        })
        .unwrap_err();
    assert_eq!(relax_err.class(), "authority_relaxation");

    // Thumbnail exceeding ceiling is refused; valid thumbnail succeeds
    let ceil_err = lineage
        .add_edge(BlobLineageEdge {
            from: o_thumb.id,
            to: o_v2.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 2,
            },
        })
        .unwrap_err();
    assert_eq!(ceil_err.class(), "thumbnail_ceiling");

    lineage
        .add_edge(BlobLineageEdge {
            from: o_thumb.id,
            to: o_v2.id,
            kind: BlobLineageKind::ThumbnailOf {
                max_decode_bytes: 1024,
            },
        })
        .unwrap();
    assert_eq!(lineage.thumbnails_of(&o_v2.id).len(), 1);
}
