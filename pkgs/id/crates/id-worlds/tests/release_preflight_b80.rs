#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_preflight::verify_active_release;
use id_worlds::world::{ModuleProvenance, TrustBasis, TrustDecision};

#[test]
fn verifies_trusted_signed_release_and_refuses_untrusted_or_missing() {
    let author = SigningKey::from_bytes(&[32_u8; 32]);
    let bundle = export_with_capability_release(
        b"\0asm\x01\0\0\0 preflight-b80".to_vec(),
        ProgramSpec {
            name: "preflight-app",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        CapabilityReleaseInputs {
            requested: BTreeSet::from(["chat.say".to_owned()]),
            optional: BTreeSet::new(),
        },
        &author,
    )
    .unwrap();

    let mut prov = bundle.provenance();
    let hash = prov.program.content_hash.clone();

    // Without publisher_trust decision, preflight must refuse.
    assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov.clone()))).is_err());

    prov.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(prov.program.author.clone()),
    });
    let verified =
        verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov.clone()))).unwrap();
    assert_eq!(verified.module_hash, hash);
    assert_eq!(verified.publisher, prov.program.author);
    assert_eq!(
        verified.release_identity,
        release_manifest_identity(prov.release_manifest.as_deref().unwrap())
    );

    // Mismatched active module hash must refuse.
    assert!(verify_active_release("deadbeef", Some(&ModuleProvenance::Bundle(prov))).is_err());
    assert!(verify_active_release(&hash, None).is_err());
}
