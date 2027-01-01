//! Property-based and boundary audit tests for `id_worlds::release_preflight`.
//!
//! Complements the inline unit tests by verifying `VerifiedRelease` determinism,
//! case-sensitive join/publisher binding helpers, partial declaration omission,
//! single-nibble signature tampering, `SignatureVerified` with `publisher: None`,
//! `program.author` mismatch, and distinct `release_identity` across versions
//! sharing an identical payload hash.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};
use proptest::prelude::*;

fn make_spec(name: &str, version: u64) -> ProgramSpec<'_> {
    ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut out = String::with_capacity(hex.len());
    let mut chars = hex.chars();
    if let Some(first) = chars.next() {
        let replacement = if first == '0' { '1' } else { '0' };
        out.push(replacement);
        out.extend(chars);
    }
    out
}

fn build_trusted_provenance(
    payload: Vec<u8>,
    key_seed: [u8; 32],
    name: &str,
    version: u64,
    requested: BTreeSet<String>,
    optional: BTreeSet<String>,
) -> Result<BundleProvenance, String> {
    let signing_key = SigningKey::from_bytes(&key_seed);
    let bundle = export_with_capability_release(
        payload,
        make_spec(name, version),
        CapabilityReleaseInputs {
            requested,
            optional,
        },
        &signing_key,
    )
    .map_err(|err| format!("export_with_capability_release failed: {err}"))?;

    let mut provenance = bundle.provenance();
    provenance.publisher_trust = Some(TrustDecision {
        basis: TrustBasis::SignatureVerified,
        publisher: Some(provenance.program.author.clone()),
    });
    Ok(provenance)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_verified_release_determinism_and_helper_bindings(
        payload in proptest::collection::vec(any::<u8>(), 1..=96),
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,15}",
        version in 1_u64..=1_000_u64,
        requested in proptest::collection::btree_set("[a-z]{2,6}\\.[a-z]{2,6}", 0..=3),
    ) {
        let provenance = build_trusted_provenance(
            payload,
            key_seed,
            &name,
            version,
            requested,
            BTreeSet::new(),
        )
        .map_err(TestCaseError::fail)?;

        let hash = provenance.program.content_hash.clone();
        let mod_prov = ModuleProvenance::Bundle(provenance.clone());

        let first = verify_active_release(&hash, Some(&mod_prov))
            .map_err(|err| TestCaseError::fail(format!("first verify failed: {err}")))?;
        let second = verify_active_release(&hash, Some(&mod_prov))
            .map_err(|err| TestCaseError::fail(format!("second verify failed: {err}")))?;
        prop_assert_eq!(&first, &second);

        // Hex format invariants (64 lower-case hex chars for hash, identity, and publisher).
        for hex in [&first.module_hash, &first.release_identity, &first.publisher] {
            prop_assert_eq!(hex.len(), 64);
            prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        }

        let manifest = provenance
            .release_manifest
            .as_deref()
            .ok_or_else(|| TestCaseError::fail("expected release_manifest on capability bundle"))?;
        prop_assert_eq!(&first.release_identity, &release_manifest_identity(manifest));

        // Positive and negative binding checks.
        prop_assert!(first.matches_join(&first.module_hash, &first.release_identity));
        prop_assert!(!first.matches_join(&first.release_identity, &first.module_hash));
        prop_assert!(!first.matches_join("", &first.release_identity));
        prop_assert!(!first.matches_join(&first.module_hash, ""));

        prop_assert!(first.is_published_by(&first.publisher));
        prop_assert!(!first.is_published_by(""));
        let upper_pub = first.publisher.to_ascii_uppercase();
        if upper_pub != first.publisher {
            prop_assert!(!first.is_published_by(&upper_pub));
        }
    }

    #[test]
    fn prop_partial_declaration_signature_and_author_tampering_refused(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,12}",
        version in 1_u64..=500_u64,
    ) {
        let provenance = build_trusted_provenance(
            payload,
            key_seed,
            &name,
            version,
            BTreeSet::from(["chat.say".to_owned()]),
            BTreeSet::new(),
        )
        .map_err(TestCaseError::fail)?;
        let hash = provenance.program.content_hash.clone();

        // 1. Missing release_proof_signature while manifest is present.
        let mut no_proof_sig = provenance.clone();
        no_proof_sig.release_proof_signature = None;
        let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_proof_sig)))
            .err()
            .ok_or_else(|| TestCaseError::fail("expected refusal when proof signature missing"))?;
        prop_assert!(err.reason().contains("declaration is missing"));

        // 2. Missing release_manifest while proof signature is present.
        let mut no_manifest = provenance.clone();
        no_manifest.release_manifest = None;
        let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_manifest)))
            .err()
            .ok_or_else(|| TestCaseError::fail("expected refusal when manifest missing"))?;
        prop_assert!(err.reason().contains("declaration is missing"));

        // 3. Single-nibble tamper on bundle_signature.
        let mut bad_bundle_sig = provenance.clone();
        bad_bundle_sig.bundle_signature = flip_first_hex_nibble(&bad_bundle_sig.bundle_signature);
        let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(bad_bundle_sig)))
            .err()
            .ok_or_else(|| TestCaseError::fail("expected refusal on tampered bundle_signature"))?;
        prop_assert!(err.reason().starts_with("the release does not verify"));

        // 4. Single-nibble tamper on release_proof_signature.
        let mut bad_proof_sig = provenance.clone();
        if let Some(sig) = bad_proof_sig.release_proof_signature.as_deref() {
            bad_proof_sig.release_proof_signature = Some(flip_first_hex_nibble(sig));
        }
        let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(bad_proof_sig)))
            .err()
            .ok_or_else(|| TestCaseError::fail("expected refusal on tampered proof signature"))?;
        prop_assert!(err.reason().starts_with("the release does not verify"));

        // 5. SignatureVerified trust decision with publisher: None.
        let mut none_publisher = provenance.clone();
        none_publisher.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: None,
        });
        let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(none_publisher)))
            .err()
            .ok_or_else(|| TestCaseError::fail("expected refusal when trust.publisher is None"))?;
        prop_assert!(err.reason().contains("publisher does not match"));

        // 6. Mutated bundle.program.author while trust.publisher remains valid.
        let other_author = SigningKey::from_bytes(&other_seed)
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if other_author != provenance.program.author {
            let mut bad_author = provenance;
            bad_author.program.author = other_author;
            let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(bad_author)))
                .err()
                .ok_or_else(|| TestCaseError::fail("expected refusal on program.author mismatch"))?;
            prop_assert!(err.reason().contains("publisher does not match"));
        }
    }

    #[test]
    fn prop_distinct_versions_same_payload_yield_distinct_release_identity(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,12}",
        version in 1_u64..=10_000_u64,
    ) {
        let prov1 = build_trusted_provenance(
            payload.clone(),
            key_seed,
            &name,
            version,
            BTreeSet::from(["chat.say".to_owned()]),
            BTreeSet::new(),
        )
        .map_err(TestCaseError::fail)?;
        let prov2 = build_trusted_provenance(
            payload,
            key_seed,
            &name,
            version.saturating_add(1),
            BTreeSet::from(["chat.say".to_owned()]),
            BTreeSet::new(),
        )
        .map_err(TestCaseError::fail)?;

        let hash = prov1.program.content_hash.clone();
        prop_assert_eq!(&hash, &prov2.program.content_hash);

        let rel1 = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov1)))
            .map_err(|err| TestCaseError::fail(format!("v1 verify failed: {err}")))?;
        let rel2 = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(prov2)))
            .map_err(|err| TestCaseError::fail(format!("v2 verify failed: {err}")))?;

        prop_assert_eq!(&rel1.module_hash, &rel2.module_hash);
        prop_assert_eq!(&rel1.publisher, &rel2.publisher);
        prop_assert_ne!(&rel1.release_identity, &rel2.release_identity);
        prop_assert!(!rel1.matches_join(&rel2.module_hash, &rel2.release_identity));
    }

    #[test]
    fn prop_uppercase_and_empty_module_hash_refused(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        key_seed in any::<[u8; 32]>(),
    ) {
        let provenance = build_trusted_provenance(
            payload,
            key_seed,
            "case-check",
            1,
            BTreeSet::new(),
            BTreeSet::new(),
        )
        .map_err(TestCaseError::fail)?;
        let hash = provenance.program.content_hash.clone();
        let mod_prov = ModuleProvenance::Bundle(provenance);

        let empty_err = verify_active_release("", Some(&mod_prov))
            .err()
            .ok_or_else(|| TestCaseError::fail("empty module_hash must be refused"))?;
        prop_assert!(empty_err.reason().contains("different module"));

        let upper_hash = hash.to_ascii_uppercase();
        if upper_hash != hash {
            let upper_err = verify_active_release(&upper_hash, Some(&mod_prov))
                .err()
                .ok_or_else(|| TestCaseError::fail("uppercase module_hash must be refused"))?;
            prop_assert!(upper_err.reason().contains("different module"));
        }
    }
}

#[test]
fn test_unverified_release_display_error_trait_and_reason_consistency() -> Result<(), String> {
    let cases = [
        (
            verify_active_release("00", None),
            "the active module has no recorded provenance",
        ),
        (
            verify_active_release("00", Some(&ModuleProvenance::Artifact)),
            "the active module is not a signed program bundle",
        ),
    ];

    for (result, expected_reason) in cases {
        let err = result
            .err()
            .ok_or_else(|| "expected UnverifiedRelease error".to_owned())?;
        assert_eq!(err.reason(), expected_reason);
        assert_eq!(
            format!("{err}"),
            format!("release unavailable: {expected_reason}")
        );
        let dyn_err: &dyn std::error::Error = &err;
        assert!(dyn_err.source().is_none());
        assert_eq!(
            format!("{dyn_err}"),
            format!("release unavailable: {expected_reason}")
        );
    }

    Ok(())
}

#[test]
fn test_empty_manifest_and_missing_trust_decision_refused() -> Result<(), String> {
    let provenance = build_trusted_provenance(
        b"\0asm\x01\0\0\0 boundary".to_vec(),
        [42_u8; 32],
        "boundary-mod",
        1,
        BTreeSet::from(["chat.say".to_owned()]),
        BTreeSet::new(),
    )?;
    let hash = provenance.program.content_hash.clone();

    let mut no_trust = provenance.clone();
    no_trust.publisher_trust = None;
    let err_no_trust = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_trust)))
        .err()
        .ok_or_else(|| "expected refusal when publisher_trust is None".to_owned())?;
    assert_eq!(
        err_no_trust,
        UnverifiedRelease("the host recorded no publisher trust decision".to_owned())
    );

    let mut empty_manifest = provenance;
    empty_manifest.release_manifest = Some(String::new());
    let err_empty = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(empty_manifest)))
        .err()
        .ok_or_else(|| "expected refusal when release_manifest is empty".to_owned())?;
    assert!(
        err_empty
            .reason()
            .starts_with("the release does not verify")
    );

    Ok(())
}
