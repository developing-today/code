//! Cross-module property-based integration tests spanning `release_manifest`,
//! `release_preflight`, and `world_doctor` (audit run `20261223-052031`).
//!
//! Exercises the `JournalFormatWindow` contract against `world_doctor` journal
//! validation and `DoctorReport` exit semantics, plus `verify_active_release`
//! trust-basis, signature, and module-hash binding invariants.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_manifest::{
    JournalFormatWindow, check_journal_version, current_release_manifest,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{
    JOURNAL_VERSION, JournalEntry, MAX_JOURNAL_VERSION, ModuleProvenance, TrustBasis, TrustDecision,
};
use id_worlds::world_doctor::{DoctorInputs, Severity, run as run_doctor, validate_journal_file};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,12}"
}

fn arb_trust_basis() -> impl Strategy<Value = TrustBasis> {
    prop_oneof![
        Just(TrustBasis::SignatureVerified),
        Just(TrustBasis::NoTrustList),
        Just(TrustBasis::ServerCompiled),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_release_manifest_window_matches_doctor_journal_validation(
        world_id in arb_slug(),
        version in 0_u32..=(MAX_JOURNAL_VERSION + 8),
    ) {
        let window = JournalFormatWindow::current();
        prop_assert_eq!(window.min_read, JOURNAL_VERSION);
        prop_assert_eq!(window.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(window.new_journal_version, JOURNAL_VERSION);
        prop_assert_eq!(window.max_write, MAX_JOURNAL_VERSION);

        let in_window = window.contains(version);
        prop_assert_eq!(check_journal_version(version).is_ok(), in_window);

        let manifest = current_release_manifest();
        prop_assert_eq!(manifest.journal_format, window);
        let manifest_json = manifest
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("manifest to_json: {err}")))?;
        prop_assert!(manifest_json.contains("min_read"));
        prop_assert!(manifest_json.contains("max_read"));

        // Write a one-line journal at header `version` and confirm world_doctor agrees.
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let journal_path = dir.path().join("journal.jsonl");
        let entry = JournalEntry::Created { world_id, version };
        let mut bytes = serde_json::to_vec(&entry)
            .map_err(|err| TestCaseError::fail(format!("encode Created: {err}")))?;
        bytes.push(b'\n');
        std::fs::write(&journal_path, &bytes)
            .map_err(|err| TestCaseError::fail(format!("write journal: {err}")))?;

        let validated = validate_journal_file(&journal_path);
        prop_assert_eq!(validated.is_ok(), in_window);
        if let Ok((entries, seen_version)) = validated {
            prop_assert_eq!(entries, 1);
            prop_assert_eq!(seen_version, version);
        }

        let report = run_doctor(&DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            journal: Some(journal_path),
            now_ms: Some(1_795_000_000_000),
            ..DoctorInputs::default()
        });
        let journal_finding = report
            .findings
            .iter()
            .find(|f| f.check == "journal")
            .ok_or_else(|| TestCaseError::fail("missing journal finding in DoctorReport"))?;
        if in_window {
            prop_assert_eq!(journal_finding.severity, Severity::Ok);
        } else {
            prop_assert_eq!(journal_finding.severity, Severity::Fail);
        }
        prop_assert_eq!(report.exit_result().is_ok(), !report.has_failures());
    }

    #[test]
    fn prop_release_preflight_trust_and_identity_binding(
        program_name in arb_slug(),
        version in 1_u64..1_000_u64,
        payload in proptest::collection::vec(any::<u8>(), 8..64),
        author_seed in any::<[u8; 32]>(),
        trust_basis in arb_trust_basis(),
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let bundle = export_with_capability_release(
            payload,
            ProgramSpec {
                name: &program_name,
                version,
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
        .map_err(|err| TestCaseError::fail(format!("export_with_capability_release: {err}")))?;

        let mut provenance = bundle.provenance();
        let active_hash = provenance.program.content_hash.clone();
        provenance.publisher_trust = Some(TrustDecision {
            basis: trust_basis,
            publisher: Some(provenance.program.author.clone()),
        });

        let result = verify_active_release(
            &active_hash,
            Some(&ModuleProvenance::Bundle(provenance.clone())),
        );

        if trust_basis == TrustBasis::SignatureVerified {
            let verified = result
                .map_err(|err| TestCaseError::fail(format!("expected verified release: {err}")))?;
            let manifest = provenance
                .release_manifest
                .as_deref()
                .ok_or_else(|| TestCaseError::fail("missing release_manifest"))?;
            prop_assert_eq!(&verified.module_hash, &active_hash);
            prop_assert_eq!(verified.release_identity, release_manifest_identity(manifest));
            prop_assert_eq!(&verified.publisher, &provenance.program.author);

            // Mismatched active module hash must fail closed.
            let wrong_hash = format!("ff{}", &verified.module_hash[2..]);
            prop_assert!(matches!(
                verify_active_release(&wrong_hash, Some(&ModuleProvenance::Bundle(provenance))),
                Err(UnverifiedRelease(_))
            ));
        } else {
            prop_assert!(matches!(result, Err(UnverifiedRelease(_))));
        }

        // Absent provenance or raw artifact provenance must always fail closed.
        prop_assert!(matches!(
            verify_active_release("00", None),
            Err(UnverifiedRelease(_))
        ));
        prop_assert!(matches!(
            verify_active_release("00", Some(&ModuleProvenance::Artifact)),
            Err(UnverifiedRelease(_))
        ));
    }
}
