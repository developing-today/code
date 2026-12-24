#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, PhysicalKey,
};

#[test]
fn generation_authority_tracks_preconditions_and_registers_once() {
    let mut auth = GenerationAuthority::new();
    assert!(!auth.deletion_enabled());
    auth.attest_fence_proven();
    assert!(!auth.deletion_enabled());
    auth.attest_non_reuse_proven();
    assert!(auth.deletion_enabled());

    let cid = CanonicalId {
        content_id: [5u8; 32],
        payload_id: [5u8; 32],
    };
    let key: PhysicalKey = auth.register(cid).unwrap();
    assert!(!key.render().is_empty());

    assert!(matches!(
        auth.register(cid),
        Err(GenerationError::AlreadyRegistered(_))
    ));
}
