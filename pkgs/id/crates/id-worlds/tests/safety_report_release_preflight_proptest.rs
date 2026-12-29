//! Property-based tests for `safety_report` (`SignedReport`, `ReportReason`,
//! `ReportTarget`) and `release_preflight` (`verify_active_release`,
//! `VerifiedRelease`).
//!
//! Refs #20785.

use std::collections::BTreeSet;
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export_with_capability_release,
    release_manifest_identity,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::safety_report::{
    MAX_DETAIL_BYTES, MAX_WORLD_ID_BYTES, ReportError, ReportReason, ReportTarget, SignedReport,
};
use id_worlds::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn make_signed_bundle(
    seed: [u8; 32],
    version: u64,
    payload_extra: &[u8],
) -> Result<ProgramBundle, String> {
    let author = SigningKey::from_bytes(&seed);
    let mut payload = b"\0asm\x01\0\0\0".to_vec();
    payload.extend_from_slice(payload_extra);
    export_with_capability_release(
        payload,
        ProgramSpec {
            name: "audit-widget",
            version,
            licence: Some("MIT"),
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
    .map_err(|err| err.to_string())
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
    #[test]
    fn report_reason_display_from_str_round_trips(reason in arb_reason()) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        prop_assert_eq!(ReportReason::from_str(wire), Ok(reason));
        prop_assert!(matches!(
            ReportReason::from_str("not_a_reason"),
            Err(ReportError::Malformed(_))
        ));
    }

    #[test]
    fn signed_report_round_trips_and_rejects_tampering_and_bounds(
        seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        reason in arb_reason(),
        detail in "[a-zA-Z0-9 _.-]{0,120}",
        filed_at_ms in any::<u64>(),
    ) {
        let reporter = SigningKey::from_bytes(&seed);
        let content_hash = hex_of(&hash_bytes);
        let target = ReportTarget::ListedProgram {
            content_hash: content_hash.clone(),
        };
        let Ok(signed) = SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &reporter) else {
            return Err(TestCaseError::fail("valid report should sign"));
        };
        let id1 = signed.id();
        prop_assert_eq!(id1.len(), 64);

        let Ok(verified) = signed.verify() else {
            return Err(TestCaseError::fail("freshly signed report should verify"));
        };
        prop_assert_eq!(verified.target, target);
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
        prop_assert_eq!(verified.reporter, hex_of(&reporter.verifying_key().to_bytes()));

        // Mutating one byte of the signature must fail with ReportError::Signature.
        let mut tampered_sig = signed.clone();
        let flipped = if tampered_sig.signature.starts_with('0') { '1' } else { '0' };
        tampered_sig.signature.replace_range(0..1, &flipped.to_string());
        prop_assert_eq!(tampered_sig.verify(), Err(ReportError::Signature));

        // Mutating the JSON payload after signing must fail signature verification.
        let mut tampered_body = signed.clone();
        tampered_body.report.push(' ');
        prop_assert_eq!(tampered_body.verify(), Err(ReportError::Signature));

        // Detail exceeding MAX_DETAIL_BYTES is rejected at sign time.
        let oversized = "x".repeat(MAX_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::ListedProgram { content_hash },
                reason,
                &oversized,
                filed_at_ms,
                &reporter,
            ),
            Err(ReportError::Malformed(_))
        ), "expected SignedReport::sign");
    }

    #[test]
    fn signed_report_enforces_world_id_bounds_and_control_chars(
        seed in any::<[u8; 32]>(),
        world_len in 1_usize..=MAX_WORLD_ID_BYTES,
        filed_at_ms in any::<u64>(),
    ) {
        let reporter = SigningKey::from_bytes(&seed);
        let ok_world = "w".repeat(world_len);
        let signed = SignedReport::sign(
            ReportTarget::HostedWorld { world_id: ok_world },
            ReportReason::Spam,
            "",
            filed_at_ms,
            &reporter,
        );
        prop_assert!(signed.is_ok());

        // Empty world_id, control characters, and over-length world_id are rejected.
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: String::new() },
                ReportReason::Spam,
                "",
                filed_at_ms,
                &reporter,
            ),
            Err(ReportError::Malformed(_))
        ), "expected SignedReport::sign");
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: "bad\nworld".to_owned() },
                ReportReason::Spam,
                "",
                filed_at_ms,
                &reporter,
            ),
            Err(ReportError::Malformed(_))
        ), "expected SignedReport::sign");
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: "w".repeat(MAX_WORLD_ID_BYTES + 1) },
                ReportReason::Spam,
                "",
                filed_at_ms,
                &reporter,
            ),
            Err(ReportError::Malformed(_))
        ), "expected SignedReport::sign");
    }

    #[test]
    fn release_preflight_verifies_trusted_bundle_and_refuses_mismatches(
        seed in any::<[u8; 32]>(),
        version in 1_u64..10_000,
        extra in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(bundle) = make_signed_bundle(seed, version, &extra) else {
            return Err(TestCaseError::fail("bundle export should succeed"));
        };
        let provenance = trusted_provenance(&bundle);
        let active_hash = provenance.program.content_hash.clone();

        // Missing provenance is refused.
        prop_assert!(verify_active_release(&active_hash, None).is_err());

        // Valid trusted bundle verifies and matches join identity & publisher.
        let Ok(verified) = verify_active_release(
            &active_hash,
            Some(&ModuleProvenance::Bundle(provenance.clone())),
        ) else {
            return Err(TestCaseError::fail("trusted signed release must verify"));
        };
        let Some(manifest) = provenance.release_manifest.as_ref() else {
            return Err(TestCaseError::fail("release manifest missing"));
        };
        let expected_rel_id = release_manifest_identity(manifest);
        prop_assert!(verified.matches_join(&active_hash, &expected_rel_id));
        prop_assert!(!verified.matches_join("deadbeef", &expected_rel_id));
        prop_assert!(verified.is_published_by(&provenance.program.author));
        prop_assert!(!verified.is_published_by("0000"));

        // Wrong active module hash is refused.
        let wrong_hash = format!("{active_hash}0");
        let err = verify_active_release(
            &wrong_hash,
            Some(&ModuleProvenance::Bundle(provenance.clone())),
        );
        prop_assert!(matches!(err, Err(UnverifiedRelease(_))));

        // Missing publisher trust decision is refused.
        let mut untrusted = provenance.clone();
        untrusted.publisher_trust = None;
        prop_assert!(verify_active_release(&active_hash, Some(&ModuleProvenance::Bundle(untrusted))).is_err());

        // Missing release proof signature is refused.
        let mut unsigned_proof = provenance;
        unsigned_proof.release_proof_signature = None;
        prop_assert!(verify_active_release(&active_hash, Some(&ModuleProvenance::Bundle(unsigned_proof))).is_err());
    }
}
