#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `release_manifest`,
//! `release_preflight`, and `world_doctor` (`pkgs/id/crates/id-worlds`,
//! audit run `20261224-123853`).
//!
//! Exercises:
//! 1. `JournalFormatWindow::current()` boundary checks (`contains`, `check`,
//!    `check_journal_version`) against `world_doctor::validate_journal_file`,
//!    `world_doctor::journal_facts` (including torn-tail detection), and
//!    `DoctorReport` health/failure/exit/text invariants.
//! 2. `world_doctor::check_clock` epoch and `ABSURD_FUTURE_NOW_MS` boundaries
//!    alongside `ReleaseManifest::current().to_json()` contract fields.
//! 3. `verify_active_release` fail-closed behavior under valid `SignatureVerified`
//!    bundles (`matches_join`, `is_published_by`), tampered manifests/signatures,
//!    publisher mismatch, and non-verified trust bases.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_manifest::{
    JournalFormatWindow, ReleaseManifest, check_journal_version, current_release_manifest,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{
    JOURNAL_VERSION, JournalEntry, MAX_JOURNAL_VERSION, ModuleProvenance, TrustBasis, TrustDecision,
};
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, Severity, check_clock, journal_facts, run as run_doctor,
    validate_journal_file,
};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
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

    /// `JournalFormatWindow::current()` agrees with `check_journal_version`,
    /// `world_doctor::validate_journal_file`, `world_doctor::journal_facts`
    /// (including torn trailing bytes), and `DoctorReport` exit semantics.
    #[test]
    fn journal_format_window_torn_tail_and_doctor_report_invariants(
        world_id in arb_slug(),
        version in 0_u32..=(MAX_JOURNAL_VERSION + 6),
        append_torn_tail in any::<bool>(),
    ) {
        let window = JournalFormatWindow::current();
        let in_window = window.contains(version);
        prop_assert_eq!(window.check(version).is_ok(), in_window);
        prop_assert_eq!(check_journal_version(version).is_ok(), in_window);

        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let journal_path = dir.path().join("journal.jsonl");
        let created = JournalEntry::Created { world_id, version };
        let mut bytes = serde_json::to_vec(&created)
            .map_err(|e| TestCaseError::fail(format!("serialize Created failed: {e}")))?;
        bytes.push(b'\n');
        if append_torn_tail {
            bytes.extend_from_slice(b"{\"incomplete\":true");
        }
        std::fs::write(&journal_path, &bytes)
            .map_err(|e| TestCaseError::fail(format!("write journal failed: {e}")))?;

        let facts = journal_facts(&journal_path)
            .map_err(|e| TestCaseError::fail(format!("journal_facts failed: {e}")))?;
        prop_assert_eq!(facts.entries, 1);
        prop_assert_eq!(facts.version, version);
        prop_assert_eq!(facts.torn_tail, append_torn_tail);

        let validated = validate_journal_file(&journal_path);
        prop_assert_eq!(validated.is_ok(), in_window);

        // `run_doctor` also checks the platform directory, which fails when
        // no directory is supplied; give it a synthetic complete platform
        // (the same shape as `world_doctor`'s own `healthy_inputs`) so the
        // report-level assertions below isolate the journal finding.
        let platform_dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("platform tempdir failed: {e}")))?;
        std::fs::create_dir_all(platform_dir.path().join("targets/wasm32"))
            .map_err(|e| TestCaseError::fail(format!("platform mkdir failed: {e}")))?;
        std::fs::write(platform_dir.path().join("platform.roc"), "platform")
            .map_err(|e| TestCaseError::fail(format!("platform.roc write failed: {e}")))?;
        std::fs::write(
            platform_dir.path().join("targets/wasm32/host.wasm"),
            "wasm",
        )
        .map_err(|e| TestCaseError::fail(format!("host.wasm write failed: {e}")))?;

        let report = run_doctor(&DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            platform_dir: Some(platform_dir.path().to_path_buf()),
            journal: Some(journal_path),
            now_ms: Some(1_795_000_000_000),
            ..DoctorInputs::default()
        });
        let finding = report
            .findings
            .iter()
            .find(|f| f.check == "journal")
            .ok_or_else(|| TestCaseError::fail("missing journal finding"))?;

        if !in_window {
            prop_assert_eq!(finding.severity, Severity::Fail);
            prop_assert!(report.has_failures());
            prop_assert!(!report.healthy());
            prop_assert!(report.exit_result().is_err());
        } else if append_torn_tail {
            prop_assert_eq!(finding.severity, Severity::Warn);
            prop_assert!(!report.has_failures());
            prop_assert!(report.exit_result().is_ok());
        } else {
            prop_assert_eq!(finding.severity, Severity::Ok);
            prop_assert!(!report.has_failures());
            prop_assert!(report.exit_result().is_ok());
        }
        prop_assert_eq!(report.failure_count() > 0, report.has_failures());
        prop_assert!(!report.render_text().is_empty());
    }

    /// `world_doctor::check_clock` enforces both the zero/epoch lower bound and
    /// `ABSURD_FUTURE_NOW_MS` upper bound, while `ReleaseManifest::current()`
    /// matches `current_release_manifest()` and serializes all required fields.
    #[test]
    fn clock_bounds_and_release_manifest_serialization_invariants(
        clock_sample in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            (1u64..ABSURD_FUTURE_NOW_MS).prop_map(Some),
            (ABSURD_FUTURE_NOW_MS..=ABSURD_FUTURE_NOW_MS.saturating_add(1_000_000)).prop_map(Some),
        ],
    ) {
        let finding = check_clock(&DoctorInputs {
            now_ms: clock_sample,
            ..DoctorInputs::default()
        });
        let expected_ok = matches!(clock_sample, Some(ms) if ms > 0 && ms < ABSURD_FUTURE_NOW_MS);
        if expected_ok {
            prop_assert_eq!(finding.severity, Severity::Ok);
        } else {
            prop_assert_eq!(finding.severity, Severity::Fail);
        }

        let manifest = ReleaseManifest::current();
        prop_assert_eq!(manifest, current_release_manifest());
        prop_assert_eq!(manifest.journal_format.min_read, JOURNAL_VERSION);
        prop_assert_eq!(manifest.journal_format.max_read, MAX_JOURNAL_VERSION);
        let json = manifest
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("manifest to_json failed: {e}")))?;
        let val: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("parse manifest json failed: {e}")))?;
        prop_assert!(val.get("journal_format").is_some());
    }

    /// `verify_active_release` accepts only `SignatureVerified` bundles whose
    /// manifest, signature, publisher, and module hash all agree, and fails
    /// closed on tampered manifests, mismatched publishers, or weak trust bases.
    #[test]
    fn release_preflight_tamper_publisher_and_join_binding(
        program_name in arb_slug(),
        version in 1_u64..500_u64,
        payload in prop::collection::vec(any::<u8>(), 8..64),
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        trust_basis in arb_trust_basis(),
    ) {
        prop_assume!(author_seed != other_seed);
        let author = SigningKey::from_bytes(&author_seed);
        let other = SigningKey::from_bytes(&other_seed);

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
        .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))?;

        let mut provenance = bundle.provenance();
        let active_hash = provenance.program.content_hash.clone();
        let author_pub = provenance.program.author.clone();
        let other_pub = other
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();

        provenance.publisher_trust = Some(TrustDecision {
            basis: trust_basis,
            publisher: Some(author_pub.clone()),
        });

        let res = verify_active_release(&active_hash, Some(&ModuleProvenance::Bundle(provenance.clone())));
        if trust_basis == TrustBasis::SignatureVerified {
            let verified = res.map_err(|e| TestCaseError::fail(format!("expected ok: {e}")))?;
            let manifest = provenance
                .release_manifest
                .as_deref()
                .ok_or_else(|| TestCaseError::fail("missing release_manifest"))?;
            let identity = release_manifest_identity(manifest);
            prop_assert!(verified.matches_join(&active_hash, &identity));
            prop_assert!(!verified.matches_join(&active_hash, "0000"));
            prop_assert!(verified.is_published_by(&author_pub));
            prop_assert!(!verified.is_published_by(&other_pub));

            // Tampering the signed manifest must fail closed.
            let mut tampered = provenance.clone();
            tampered.release_manifest = Some(format!("{manifest} "));
            prop_assert!(matches!(
                verify_active_release(&active_hash, Some(&ModuleProvenance::Bundle(tampered))),
                Err(UnverifiedRelease(_))
            ));

            // Mismatched publisher in TrustDecision must fail closed.
            let mut wrong_pub = provenance.clone();
            wrong_pub.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some(other_pub),
            });
            prop_assert!(matches!(
                verify_active_release(&active_hash, Some(&ModuleProvenance::Bundle(wrong_pub))),
                Err(UnverifiedRelease(_))
            ));
        } else {
            prop_assert!(matches!(res, Err(UnverifiedRelease(_))));
        }
    }
}
