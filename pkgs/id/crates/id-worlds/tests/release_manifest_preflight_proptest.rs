//! Cross-module property-based tests for `release_manifest` and
//! `release_preflight` (#20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{
    JOURNAL_VERSION, MAX_JOURNAL_VERSION, ModuleProvenance, TrustBasis, TrustDecision,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn journal_format_window_contains_check_and_manifest_json(
        min_read in 1_u32..500_u32,
        span in 0_u32..500_u32,
        version in 0_u32..1200_u32,
    ) {
        let max_read = min_read.saturating_add(span);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };
        let inside = version >= min_read && version <= max_read;
        prop_assert_eq!(window.contains(version), inside);

        match window.check(version) {
            Ok(()) => prop_assert!(inside),
            Err(err) => {
                prop_assert!(!inside);
                prop_assert_eq!(err, JournalOutsideWindow { version, window });
                let msg = err.to_string();
                prop_assert!(msg.contains(&version.to_string()));
                prop_assert!(msg.contains(&min_read.to_string()));
                prop_assert!(msg.contains(&max_read.to_string()));
            }
        }

        // Current release manifest stays coupled to JOURNAL_VERSION..=MAX_JOURNAL_VERSION.
        let current = current_release_manifest();
        prop_assert_eq!(current, ReleaseManifest::current());
        prop_assert_eq!(current.journal_format.min_read, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(
            check_journal_version(version),
            current.journal_format.check(version)
        );

        let json = current
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("json parse failed: {e}")))?;
        prop_assert_eq!(
            parsed["journal_format"]["min_read"].as_u64(),
            Some(u64::from(JOURNAL_VERSION))
        );
        prop_assert_eq!(
            parsed["journal_format"]["max_read"].as_u64(),
            Some(u64::from(MAX_JOURNAL_VERSION))
        );
    }

    #[test]
    fn verify_active_release_accepts_trusted_bundle_and_refuses_tampering(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{0,16}",
        version in 1_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(author_seed != other_seed);

        let author = SigningKey::from_bytes(&author_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let spec = ProgramSpec {
            name: &name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export_with_capability_release(
            payload,
            spec,
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &author,
        )
        .map_err(|e| TestCaseError::fail(format!("export_with_capability_release failed: {e}")))?;

        let mut provenance = bundle.provenance();
        let hash = provenance.program.content_hash.clone();
        let author_hex = provenance.program.author.clone();
        provenance.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some(author_hex.clone()),
        });

        let Some(manifest_str) = provenance.release_manifest.as_deref() else {
            return Err(TestCaseError::fail("expected release_manifest on exported bundle"));
        };
        let expected_identity = release_manifest_identity(manifest_str);

        let verified = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(provenance.clone())))
            .map_err(|e| TestCaseError::fail(format!("verify_active_release failed: {e}")))?;
        prop_assert_eq!(&verified.module_hash, &hash);
        prop_assert_eq!(&verified.release_identity, &expected_identity);
        prop_assert_eq!(&verified.publisher, &author_hex);

        // Missing or non-bundle provenance is refused.
        prop_assert!(matches!(
            verify_active_release(&hash, None),
            Err(UnverifiedRelease(_))
        ));
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Artifact)),
            Err(UnverifiedRelease(_))
        ));

        // Mismatched module hash is refused.
        let wrong_hash = if hash == "00".repeat(32) {
            "ff".repeat(32)
        } else {
            "00".repeat(32)
        };
        prop_assert!(matches!(
            verify_active_release(&wrong_hash, Some(&ModuleProvenance::Bundle(provenance.clone()))),
            Err(UnverifiedRelease(_))
        ));

        // Missing publisher trust decision is refused.
        let mut no_trust = provenance.clone();
        no_trust.publisher_trust = None;
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_trust))),
            Err(UnverifiedRelease(_))
        ));

        // Mismatched publisher in trust decision is refused.
        let mut wrong_pub = provenance.clone();
        wrong_pub.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some(id_worlds::world_session::encode_hex(
                other.verifying_key().as_bytes(),
            )),
        });
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(wrong_pub))),
            Err(UnverifiedRelease(_))
        ));

        // Missing release proof signature is refused.
        let mut no_proof = provenance.clone();
        no_proof.release_proof_signature = None;
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(no_proof))),
            Err(UnverifiedRelease(_))
        ));

        // Tampered bundle signature is refused.
        let mut bad_sig = provenance;
        bad_sig.bundle_signature = "00".repeat(64);
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(bad_sig))),
            Err(UnverifiedRelease(_))
        ));
    }
}
