//! Property-based tests for `id_worlds::release_preflight` active release
//! verification, trust-basis gating, and join-identity matching (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};
use proptest::prelude::*;

fn test_spec(version: u32) -> ProgramSpec<'static> {
    ProgramSpec {
        name: "preflight-proptest",
        version: u64::from(version),
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

fn trusted_provenance(bundle: &ProgramBundle) -> BundleProvenance {
    let mut provenance = bundle.provenance();
    provenance.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(provenance.program.author.clone()),
    });
    provenance
}

proptest! {
    #[test]
    fn trusted_signed_release_verifies_and_matches_join_identity(
        key_seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        version in 1u32..=1000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let bundle_res = export_with_capability_release(
            payload,
            test_spec(version),
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &key,
        );
        prop_assert!(bundle_res.is_ok());
        if let Ok(bundle) = bundle_res {
            let provenance = trusted_provenance(&bundle);
            let hash = provenance.program.content_hash.clone();
            let verified_res = verify_active_release(
                &hash,
                Some(&ModuleProvenance::Bundle(provenance.clone())),
            );
            prop_assert!(verified_res.is_ok());
            if let Ok(verified) = verified_res {
                prop_assert_eq!(verified.module_hash.as_str(), hash.as_str());
                prop_assert_eq!(verified.publisher.as_str(), provenance.program.author.as_str());
                if let Some(manifest) = provenance.release_manifest.as_deref() {
                    let expected_id = release_manifest_identity(manifest);
                    prop_assert_eq!(verified.release_identity.as_str(), expected_id.as_str());
                    prop_assert!(verified.matches_join(&hash, &expected_id));
                    prop_assert!(!verified.matches_join("different-hash", &expected_id));
                    prop_assert!(!verified.matches_join(&hash, "different-release-id"));
                }
                prop_assert!(verified.is_published_by(&provenance.program.author));
                prop_assert!(!verified.is_published_by("different-publisher"));
            }
        }
    }

    #[test]
    fn missing_or_artifact_provenance_is_always_refused(
        module_hash in "[0-9a-f]{4,32}",
    ) {
        let none_res = verify_active_release(&module_hash, None);
        prop_assert!(none_res.is_err());
        if let Err(err) = none_res {
            prop_assert!(err.reason().contains("no recorded provenance"));
            prop_assert_eq!(err.to_string(), format!("release unavailable: {}", err.reason()));
        }

        let artifact_res = verify_active_release(&module_hash, Some(&ModuleProvenance::Artifact));
        prop_assert!(artifact_res.is_err());
        if let Err(err) = artifact_res {
            prop_assert!(err.reason().contains("not a signed program bundle"));
            prop_assert_eq!(err.to_string(), format!("release unavailable: {}", err.reason()));
        }
    }

    #[test]
    fn untrusted_mismatched_or_undeclared_bundles_are_refused(
        key_seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        version in 1u32..=1000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        // Bundle without capability release declaration must fail closed.
        let undeclared_res = export(payload.clone(), test_spec(version), &key);
        prop_assert!(undeclared_res.is_ok());
        if let Ok(undeclared) = undeclared_res {
            let prov = trusted_provenance(&undeclared);
            let hash = prov.program.content_hash.clone();
            let res = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov)));
            prop_assert!(matches!(res, Err(UnverifiedRelease(_))));
        }

        let signed_res = export_with_capability_release(
            payload,
            test_spec(version),
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &key,
        );
        prop_assert!(signed_res.is_ok());
        if let Ok(bundle) = signed_res {
            let base = trusted_provenance(&bundle);
            let hash = base.program.content_hash.clone();

            // Missing publisher_trust fails closed.
            let mut no_trust = base.clone();
            no_trust.publisher_trust = None;
            prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_trust))).is_err());

            // Non-SignatureVerified trust bases fail closed.
            for basis in [TrustBasis::NoTrustList, TrustBasis::ServerCompiled] {
                let mut weak = base.clone();
                weak.publisher_trust = Some(TrustDecision {
                    basis,
                    publisher: Some(base.program.author.clone()),
                });
                prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(weak))).is_err());
            }

            // Mismatched publisher in trust decision fails closed.
            let mut wrong_pub = base.clone();
            wrong_pub.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some("0000000000000000".to_owned()),
            });
            prop_assert!(verify_active_release(&hash, Some(&ModuleProvenance::Bundle(wrong_pub))).is_err());

            // Mismatched active module hash fails closed.
            let wrong_hash = format!("{hash}-other");
            prop_assert!(verify_active_release(&wrong_hash, Some(&ModuleProvenance::Bundle(base))).is_err());
        }
    }
}
