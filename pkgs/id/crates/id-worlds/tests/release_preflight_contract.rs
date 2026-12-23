#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::release_preflight::verify_active_release;
use id_worlds::world::{ModuleProvenance, TrustBasis, TrustDecision};

#[test]
fn preflight_verifies_trusted_release_and_rejects_mismatch_or_missing_provenance() {
    let author = SigningKey::from_bytes(&[19; 32]);
    let bundle = export_with_capability_release(
        b"\0asm\x01\0\0\0preflight".to_vec(),
        ProgramSpec {
            name: "counter",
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
    prov.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(prov.program.author.clone()),
    });
    let hash = prov.program.content_hash.clone();

    let verified =
        verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov.clone()))).unwrap();
    assert_eq!(verified.module_hash, hash);
    assert_eq!(verified.publisher, prov.program.author);
    assert_eq!(
        verified.release_identity,
        release_manifest_identity(prov.release_manifest.as_deref().unwrap())
    );

    assert!(verify_active_release(&hash, None).is_err());
    assert!(verify_active_release(&"0".repeat(64), Some(&ModuleProvenance::Bundle(prov))).is_err());
}
