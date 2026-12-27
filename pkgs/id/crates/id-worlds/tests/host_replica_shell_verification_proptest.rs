//! Property-based tests for `host_replica` constants and
//! `shell_listing::verification` (`ShellVerification`) strict parsing invariants
//! (`id-worlds` audit wave 52, Refs #20785).

use id_worlds::host_replica::{
    REPLICA_DIR_NAME, REPLICA_REGISTRY_FILE, REPLICA_REGISTRY_VERSION,
};
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, REPRODUCED_OUTCOME, SHELL_VERIFICATION_CATEGORY,
    SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification,
};
use proptest::prelude::*;

fn arb_blake3_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(|hex| format!("blake3:{hex}"))
}

fn arb_non_empty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

proptest! {
    #[test]
    fn shell_verification_to_bytes_parse_roundtrips_valid_documents(
        name in arb_non_empty_ident(),
        version in arb_non_empty_ident(),
        artifact_digest in arb_blake3_digest(),
        contract_version in 1u32..100,
        contract_revision in 0u32..100,
        contract_digest in arb_blake3_digest(),
        report in arb_blake3_digest(),
    ) {
        prop_assert!(!REPLICA_DIR_NAME.is_empty());
        prop_assert!(!REPLICA_REGISTRY_FILE.is_empty());
        prop_assert!(REPLICA_REGISTRY_VERSION >= 1);
        prop_assert!(!SHELL_VERIFICATION_CATEGORY.is_empty());

        let doc = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version,
                digest: artifact_digest,
            },
            contract: ListingContractPin {
                version: contract_version,
                revision: contract_revision,
                digest: contract_digest,
            },
            report,
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };

        let bytes = doc
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize ShellVerification: {err}")))?;
        let parsed = ShellVerification::parse(&bytes)
            .map_err(|err| TestCaseError::fail(format!("parse serialized ShellVerification: {err}")))?;
        prop_assert_eq!(parsed, doc);
    }

    #[test]
    fn shell_verification_parse_rejects_bad_outcome_and_malformed_digests(
        name in arb_non_empty_ident(),
        version in arb_non_empty_ident(),
        artifact_digest in arb_blake3_digest(),
        contract_digest in arb_blake3_digest(),
        bad_report in "[a-z0-9_-]{1,24}",
    ) {
        let bad_digest_doc = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name: name.clone(),
                version: version.clone(),
                digest: artifact_digest.clone(),
            },
            contract: ListingContractPin {
                version: 1,
                revision: 0,
                digest: contract_digest.clone(),
            },
            report: bad_report,
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };
        let bytes = bad_digest_doc
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize bad-digest doc: {err}")))?;
        prop_assert!(ShellVerification::parse(&bytes).is_err());

        let bad_outcome_doc = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version,
                digest: artifact_digest,
            },
            contract: ListingContractPin {
                version: 1,
                revision: 0,
                digest: contract_digest,
            },
            report: format!("blake3:{}", "0".repeat(64)),
            outcome: "failed".to_owned(),
        };
        let bytes = bad_outcome_doc
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("serialize bad-outcome doc: {err}")))?;
        prop_assert!(ShellVerification::parse(&bytes).is_err());
    }
}
