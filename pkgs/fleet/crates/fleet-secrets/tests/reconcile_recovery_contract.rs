use fleet_secrets::model::{
    LogicalId, MappingVersion, NativeBinding, NativeId, PolicyVersion, Revision, ScopeEpoch,
};
use fleet_secrets::reconcile::contract::{EncryptedArtifactRef, ReadbackProof, VerifiedItemBase};
use fleet_secrets::reconcile::recovery::{
    Channel, MANIFEST_ARTIFACT_PREFIX, MANIFEST_SCHEMA, OWNING_STEP, RestoreMode, base_digest,
};

fn sample_base(rev: &str) -> VerifiedItemBase {
    let src = NativeBinding::new(NativeId::new("src-1"), Revision::new(rev));
    let dst = NativeBinding::new(NativeId::new("dst-1"), Revision::new("r1"));
    VerifiedItemBase {
        logical_id: LogicalId::new("item-rec-1"),
        source: src.clone(),
        target: dst.clone(),
        scope_epoch: ScopeEpoch(1),
        mapping_version: MappingVersion(1),
        policy_version: PolicyVersion(1),
        payload_ref: EncryptedArtifactRef::new("payload-1", "e".repeat(64)),
        event_prefix_len: 10,
        source_readback: ReadbackProof {
            binding: src,
            field_catalog_digest: "f".repeat(64),
        },
        target_readback: ReadbackProof {
            binding: dst,
            field_catalog_digest: "f".repeat(64),
        },
    }
}

#[test]
fn recovery_constants_and_base_digest_determinism() {
    assert_eq!(OWNING_STEP, 10);
    assert_eq!(MANIFEST_SCHEMA, 1);
    assert_eq!(MANIFEST_ARTIFACT_PREFIX, "backup-manifest-");
    assert_ne!(Channel::Manifest, Channel::Keys);
    assert_ne!(RestoreMode::Anchored, RestoreMode::UnanchoredLocal);

    let d1 = base_digest(&sample_base("r1"));
    let d2 = base_digest(&sample_base("r1"));
    let d3 = base_digest(&sample_base("r2"));
    assert_eq!(d1.len(), 64);
    assert_eq!(d1, d2);
    assert_ne!(d1, d3);
}
