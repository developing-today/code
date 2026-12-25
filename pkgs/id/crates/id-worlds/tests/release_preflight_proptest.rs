//! Property-based tests for [`id_worlds::release_preflight`] (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};
use proptest::prelude::*;

const BASE_PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 release preflight proptest payload";

fn arb_program_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}"
}

fn arb_caps() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("chat.say".to_owned()),
            Just("world.read".to_owned()),
            Just("world.write".to_owned()),
            Just("http.fetch".to_owned()),
        ],
        0..4,
    )
}

fn build_signed_bundle(
    name: &str,
    version: u64,
    requested: BTreeSet<String>,
    author: &SigningKey,
) -> Result<ProgramBundle, id_worlds::program_bundle::BundleError> {
    let mut payload = BASE_PAYLOAD.to_vec();
    payload.extend_from_slice(name.as_bytes());
    payload.extend_from_slice(&version.to_le_bytes());
    export_with_capability_release(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        CapabilityReleaseInputs {
            requested,
            optional: BTreeSet::new(),
        },
        author,
    )
}

fn trusted_provenance(bundle: &ProgramBundle) -> BundleProvenance {
    let mut prov = bundle.provenance();
    prov.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(prov.program.author.clone()),
    });
    prov
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn verified_release_succeeds_for_trusted_signed_bundle_and_matches_join(
        seed in prop::array::uniform32(any::<u8>()),
        name in arb_program_name(),
        version in 1u64..10_000,
        requested in arb_caps(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let Ok(bundle) = build_signed_bundle(&name, version, requested, &key) else {
            prop_assert!(false, "valid bundle spec should export with capability release");
            return Ok(());
        };
        let prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();
        let Some(manifest_str) = prov.release_manifest.as_deref() else {
            prop_assert!(false, "signed bundle provenance should include release_manifest");
            return Ok(());
        };

        let expected_identity = release_manifest_identity(manifest_str);
        let res = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov.clone())));
        let Ok(verified) = res else {
            prop_assert!(false, "trusted signed bundle should verify cleanly");
            return Ok(());
        };

        prop_assert_eq!(&verified.module_hash, &hash);
        prop_assert_eq!(&verified.release_identity, &expected_identity);
        prop_assert_eq!(&verified.publisher, &prov.program.author);
        prop_assert!(verified.matches_join(&hash, &expected_identity));
        prop_assert!(!verified.matches_join("different-hash", &expected_identity));
        prop_assert!(!verified.matches_join(&hash, "different-identity"));
        prop_assert!(verified.is_published_by(&prov.program.author));
        prop_assert!(!verified.is_published_by("0000000000000000"));
    }

    #[test]
    fn verify_active_release_rejects_missing_provenance_non_bundle_and_missing_fields(
        seed in prop::array::uniform32(any::<u8>()),
        name in arb_program_name(),
        version in 1u64..1000,
        requested in arb_caps(),
    ) {
        let key = SigningKey::from_bytes(&seed);

        let err_none = verify_active_release("abc", None);
        prop_assert!(matches!(err_none, Err(UnverifiedRelease(_))));
        if let Err(err) = err_none {
            prop_assert_eq!(err.to_string(), format!("release unavailable: {}", err.reason()));
        }

        let err_art = verify_active_release("abc", Some(&ModuleProvenance::Artifact));
        prop_assert!(matches!(err_art, Err(UnverifiedRelease(_))));

        let Ok(bundle) = build_signed_bundle(&name, version, requested, &key) else {
            prop_assert!(false, "valid bundle should export");
            return Ok(());
        };
        let hash = bundle.provenance().program.content_hash;

        // Missing publisher_trust
        let mut no_trust = trusted_provenance(&bundle);
        no_trust.publisher_trust = None;
        prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_trust))).is_err());

        // Missing release_manifest
        let mut no_manifest = trusted_provenance(&bundle);
        no_manifest.release_manifest = None;
        prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_manifest))).is_err());

        // Missing release_proof_signature
        let mut no_proof = trusted_provenance(&bundle);
        no_proof.release_proof_signature = None;
        prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_proof))).is_err());

        // Bundle exported without capability release declaration
        let mut payload = BASE_PAYLOAD.to_vec();
        payload.extend_from_slice(&version.to_le_bytes());
        let Ok(plain_bundle) = export(
            payload,
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &key,
        ) else {
            prop_assert!(false, "plain bundle should export");
            return Ok(());
        };
        let plain_prov = trusted_provenance(&plain_bundle);
        let plain_hash = plain_prov.program.content_hash.clone();
        prop_assert!(
            verify_active_release(&plain_hash, Some(&ModuleProvenance::Bundle(plain_prov))).is_err()
        );
    }

    #[test]
    fn verify_active_release_rejects_mismatched_hash_publisher_and_tampered_manifest(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        name in arb_program_name(),
        version in 1u64..1000,
        requested in arb_caps(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let Ok(bundle) = build_signed_bundle(&name, version, requested, &key_a) else {
            prop_assert!(false, "valid bundle should export");
            return Ok(());
        };
        let prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();

        // Wrong active module_hash
        let wrong_hash = format!("{hash}00");
        prop_assert!(
            verify_active_release(&wrong_hash, Some(&ModuleProvenance::Bundle(prov.clone()))).is_err()
        );

        // Tampered manifest bytes fail signature verification
        let mut tampered = prov.clone();
        if let Some(m) = tampered.release_manifest.as_mut() {
            m.push(' ');
        }
        prop_assert!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(tampered))).is_err()
        );

        // Mismatched publisher on trust decision
        if seed_a != seed_b {
            let Ok(other_bundle) = build_signed_bundle(&name, version, BTreeSet::new(), &key_b) else {
                prop_assert!(false, "other bundle should export");
                return Ok(());
            };
            let other_author = other_bundle.provenance().program.author;
            let mut wrong_pub = prov;
            wrong_pub.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some(other_author),
            });
            prop_assert!(
                verify_active_release(&hash, Some(&ModuleProvenance::Bundle(wrong_pub))).is_err()
            );
        }
    }
}
