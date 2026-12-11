use fleet_secrets::reconcile::contract::{
    ARTIFACT_CIPHER_NAME, EncryptedArtifactRef, LogicalId, NativeBinding, NativeId, PlannedEffect,
    ReadbackProof, Revision, ScopeEpoch, ScopeId, ScopeWatermark,
};

#[test]
fn encrypted_artifact_ref_pins_aes_256_gcm_cipher() {
    assert_eq!(ARTIFACT_CIPHER_NAME, "AES-256-GCM");
    let r = EncryptedArtifactRef::new("art-01", "a".repeat(64));
    assert_eq!(r.artifact_id, "art-01");
    assert_eq!(r.cipher, "AES-256-GCM");
    assert_eq!(r.ciphertext_sha256.len(), 64);
}

#[test]
fn readback_proof_watermark_and_planned_effect_preserve_bindings() {
    let binding = NativeBinding::new(NativeId::new("nat-1"), Revision::new("rev-1"));
    let proof = ReadbackProof {
        binding: binding.clone(),
        field_catalog_digest: "b".repeat(64),
    };
    assert_eq!(proof.binding.native_id.as_str(), "nat-1");

    let wm = ScopeWatermark {
        scope_id: ScopeId::new("scope-a"),
        scope_epoch: ScopeEpoch(3),
        complete_event_prefix_len: 42,
    };
    assert_eq!(wm.scope_epoch, ScopeEpoch(3));
    assert_eq!(wm.complete_event_prefix_len, 42);

    let create = PlannedEffect::CreateCounterpart {
        logical_id: LogicalId::new("item-1"),
    };
    let update = PlannedEffect::UpdateNativeField {
        binding,
        field_id: "username".to_string(),
    };
    assert_ne!(create, update);
}
