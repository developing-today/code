use fleet_secrets::model::{ScopeEpoch, ScopeId};
use fleet_secrets::reconcile::contract::EncryptedArtifactRef;
use fleet_secrets::reconcile::executor::{
    OWNING_STEP, ScopeLease, VerifiedBackupProof, field_catalog_digest,
};

#[test]
fn field_catalog_digest_is_order_independent_and_deduplicated() {
    assert_eq!(OWNING_STEP, 9);
    let a = field_catalog_digest(&["username".to_string(), "password".to_string()]);
    let b = field_catalog_digest(&[
        "password".to_string(),
        "username".to_string(),
        "username".to_string(),
    ]);
    let c = field_catalog_digest(&["username".to_string()]);

    assert_eq!(a.len(), 64);
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn scope_lease_and_backup_proof_preserve_scope_identity() {
    let lease = ScopeLease {
        scope_id: ScopeId::new("scope-main"),
        holder_run_id: "run-001".to_string(),
    };
    let proof = VerifiedBackupProof {
        scope_id: ScopeId::new("scope-main"),
        scope_epoch: ScopeEpoch(5),
        manifest: EncryptedArtifactRef::new("backup-manifest-1", "c".repeat(64)),
    };
    assert_eq!(lease.scope_id, proof.scope_id);
    assert_eq!(lease.holder_run_id, "run-001");
    assert_eq!(proof.scope_epoch, ScopeEpoch(5));
}
