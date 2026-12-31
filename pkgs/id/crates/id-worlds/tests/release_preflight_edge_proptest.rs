//! Property-based edge-case tests for [`id_worlds::release_preflight`].
//!
//! Complements the unit and inline proptest suite in `src/release_preflight.rs` by
//! exercising join/publisher matcher symmetry, missing or untrusted provenance gates,
//! independent `release_manifest`/`release_proof_signature` omission, cryptographic
//! tampering, active-hash vs. program-hash divergence, and publisher mismatch refusal.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};
use proptest::prelude::*;

fn test_spec(name: &str, version: u32) -> ProgramSpec<'_> {
    ProgramSpec {
        name,
        version: u64::from(version),
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

fn build_signed_bundle(
    seed: [u8; 32],
    name: &str,
    version: u32,
    payload: Vec<u8>,
) -> Result<ProgramBundle, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    export_with_capability_release(
        payload,
        test_spec(name, version),
        CapabilityReleaseInputs {
            requested: BTreeSet::from(["chat.say".to_owned()]),
            optional: BTreeSet::new(),
        },
        &key,
    )
    .map_err(|err| TestCaseError::fail(format!("export_with_capability_release failed: {err}")))
}

fn trusted_provenance(bundle: &ProgramBundle) -> BundleProvenance {
    let mut prov = bundle.provenance();
    prov.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(prov.program.author.clone()),
    });
    prov
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let Some(first) = chars.next() else {
        return "0".to_owned();
    };
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn trusted_signed_release_verifies_and_matchers_are_exact(
        seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,12}",
        version in 1u32..=50,
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        other_hash in "[0-9a-f]{64}",
        other_identity in "[0-9a-f]{64}",
        other_publisher in "[0-9a-f]{64}",
    ) {
        let bundle = build_signed_bundle(seed, &name, version, payload)?;
        let prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();
        let Some(manifest) = prov.release_manifest.as_deref() else {
            return Err(TestCaseError::fail("signed bundle missing release_manifest"));
        };
        let expected_identity = release_manifest_identity(manifest);

        let verified = verify_active_release(
            &hash,
            Some(&ModuleProvenance::Bundle(prov.clone())),
        )
        .map_err(|err| TestCaseError::fail(format!("expected Ok, got Err({err})")))?;

        prop_assert_eq!(verified.module_hash.as_str(), hash.as_str());
        prop_assert_eq!(verified.release_identity.as_str(), expected_identity.as_str());
        prop_assert_eq!(verified.publisher.as_str(), prov.program.author.as_str());

        prop_assert!(verified.matches_join(&hash, &expected_identity));
        if other_hash != hash {
            prop_assert!(!verified.matches_join(&other_hash, &expected_identity));
        }
        if other_identity != expected_identity {
            prop_assert!(!verified.matches_join(&hash, &other_identity));
        }

        prop_assert!(verified.is_published_by(&prov.program.author));
        if other_publisher != prov.program.author {
            prop_assert!(!verified.is_published_by(&other_publisher));
        }
    }

    #[test]
    fn missing_or_untrusted_provenance_is_refused_with_display_contract(
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        module_hash in "[0-9a-f]{8,64}",
        use_server_compiled in any::<bool>(),
        include_publisher in any::<bool>(),
    ) {
        let Err(none_err) = verify_active_release(&module_hash, None) else {
            return Err(TestCaseError::fail("None provenance must be refused"));
        };
        prop_assert!(none_err.reason().contains("no recorded provenance"));
        prop_assert_eq!(
            none_err.to_string(),
            format!("release unavailable: {}", none_err.reason())
        );

        let Err(art_err) = verify_active_release(&module_hash, Some(&ModuleProvenance::Artifact))
        else {
            return Err(TestCaseError::fail("Artifact provenance must be refused"));
        };
        prop_assert!(art_err.reason().contains("not a signed program bundle"));
        prop_assert_eq!(
            art_err.to_string(),
            format!("release unavailable: {}", art_err.reason())
        );

        let bundle = build_signed_bundle(seed, "mod", 1, payload)?;
        let mut prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();

        prov.publisher_trust = None;
        let Err(no_trust_err) =
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov.clone())))
        else {
            return Err(TestCaseError::fail("missing publisher_trust must be refused"));
        };
        prop_assert!(no_trust_err.reason().contains("no publisher trust decision"));

        let basis = if use_server_compiled {
            TrustBasis::ServerCompiled
        } else {
            TrustBasis::NoTrustList
        };
        prov.publisher_trust = Some(TrustDecision {
            basis,
            publisher: include_publisher.then(|| prov.program.author.clone()),
        });
        let Err(basis_err) = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov)))
        else {
            return Err(TestCaseError::fail("non-SignatureVerified basis must be refused"));
        };
        prop_assert!(basis_err.reason().contains("trust list"));
    }

    #[test]
    fn missing_release_declaration_components_are_refused(
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        drop_manifest in any::<bool>(),
    ) {
        let bundle = build_signed_bundle(seed, "decl", 1, payload.clone())?;
        let mut prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();

        if drop_manifest {
            prov.release_manifest = None;
        } else {
            prov.release_proof_signature = None;
        }
        let Err(missing_err) = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov)))
        else {
            return Err(TestCaseError::fail("incomplete release declaration must be refused"));
        };
        prop_assert!(missing_err.reason().contains("signed release declaration is missing"));

        let key = SigningKey::from_bytes(&seed);
        let plain = export(payload, test_spec("decl", 1), &key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let plain_prov = trusted_provenance(&plain);
        let plain_hash = plain_prov.program.content_hash.clone();
        let Err(plain_err) = verify_active_release(
            &plain_hash,
            Some(&ModuleProvenance::Bundle(plain_prov)),
        ) else {
            return Err(TestCaseError::fail("bundle without capability release must be refused"));
        };
        prop_assert!(
            plain_err.reason().contains("signed release declaration is missing")
                || plain_err
                    .reason()
                    .contains("capability release declaration is missing")
        );
    }

    #[test]
    fn tampered_manifest_or_signatures_are_refused(
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        tamper_target in 0u8..3,
    ) {
        let bundle = build_signed_bundle(seed, "tamper", 1, payload)?;
        let mut prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();

        match tamper_target {
            0 => {
                if let Some(manifest) = prov.release_manifest.as_mut() {
                    manifest.push(' ');
                }
            }
            1 => {
                prov.bundle_signature = flip_first_hex_nibble(&prov.bundle_signature);
            }
            _ => {
                if let Some(sig) = prov.release_proof_signature.as_mut() {
                    *sig = flip_first_hex_nibble(sig);
                }
            }
        }

        let Err(err) = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov))) else {
            return Err(TestCaseError::fail("tampered release must be refused"));
        };
        prop_assert!(err.reason().contains("does not verify"));
    }

    #[test]
    fn mismatched_active_hash_or_program_content_hash_is_refused(
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        alt_hash in "[0-9a-f]{64}",
    ) {
        let bundle = build_signed_bundle(seed, "hashcheck", 1, payload)?;
        let prov = trusted_provenance(&bundle);
        let real_hash = prov.program.content_hash.clone();
        prop_assume!(alt_hash != real_hash);

        let Err(active_err) = verify_active_release(
            &alt_hash,
            Some(&ModuleProvenance::Bundle(prov.clone())),
        ) else {
            return Err(TestCaseError::fail("mismatched active hash must be refused"));
        };
        prop_assert!(active_err.reason().contains("different module"));

        let mut drifted = prov;
        drifted.program.content_hash = alt_hash;
        let Err(drifted_err) = verify_active_release(
            &real_hash,
            Some(&ModuleProvenance::Bundle(drifted)),
        ) else {
            return Err(TestCaseError::fail("drifted program.content_hash must be refused"));
        };
        prop_assert!(drifted_err.reason().contains("different module"));
    }

    #[test]
    fn mismatched_author_or_trust_publisher_is_refused(
        seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        alt_author in "[0-9a-f]{64}",
    ) {
        let bundle = build_signed_bundle(seed, "authorcheck", 1, payload)?;
        let prov = trusted_provenance(&bundle);
        let hash = prov.program.content_hash.clone();
        prop_assume!(alt_author != prov.program.author);

        let mut wrong_program_author = prov.clone();
        wrong_program_author.program.author = alt_author.clone();
        let Err(prog_err) = verify_active_release(
            &hash,
            Some(&ModuleProvenance::Bundle(wrong_program_author)),
        ) else {
            return Err(TestCaseError::fail("mismatched program.author must be refused"));
        };
        prop_assert!(prog_err.reason().contains("publisher does not match"));

        let mut wrong_trust_pub = prov.clone();
        wrong_trust_pub.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some(alt_author),
        });
        let Err(trust_err) = verify_active_release(
            &hash,
            Some(&ModuleProvenance::Bundle(wrong_trust_pub)),
        ) else {
            return Err(TestCaseError::fail("mismatched trust.publisher must be refused"));
        };
        prop_assert!(trust_err.reason().contains("publisher does not match"));

        let mut missing_trust_pub = prov;
        missing_trust_pub.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: None,
        });
        let Err(none_pub_err) = verify_active_release(
            &hash,
            Some(&ModuleProvenance::Bundle(missing_trust_pub)),
        ) else {
            return Err(TestCaseError::fail("None trust.publisher must be refused"));
        };
        prop_assert!(none_pub_err.reason().contains("publisher does not match"));

        let sample = UnverifiedRelease("sample".to_owned());
        prop_assert_eq!(sample.reason(), "sample");
    }
}
