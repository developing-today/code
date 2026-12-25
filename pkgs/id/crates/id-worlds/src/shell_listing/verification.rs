//! Independent verifications of a shell listing's evidence (#20320).
//!
//! A verification is a verifier's own signed statement that it ran the
//! conformance suite against the listed artifact and contract and got
//! the report with exactly the digest it names. Conformance reports carry
//! no time or machine fields, so a faithful reproduction yields the same
//! bytes, and therefore the same digest, as the publisher's report.
//!
//! It rides the program registry exactly as a listing does: the payload
//! of a signed program bundle with the [`SHELL_VERIFICATION_CATEGORY`]
//! category, attributable to the verifier's key and delisted the same
//! way. A reader counts a verification only from a verifier on its own
//! verifier trust list, never from the listing's own publisher, and only
//! when it names the listing's artifact, contract pin and a cited report.
//! It never turns a failing or mismatched report into a passing one.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use super::{
    ListingArtifact, ListingContractPin, ListingError, ShellListing, blake3_digest,
    is_blake3_digest, report_matches,
};
use crate::program_bundle::{ProgramBundle, ProgramSpec, export};

/// The bundle category that marks a payload as a verification.
pub const SHELL_VERIFICATION_CATEGORY: &str = "id-shell-verification-v1";

/// The profile name a verification document carries.
pub const SHELL_VERIFICATION_PROFILE: &str = "id-shell-verification";

/// The verification profile version this build reads and writes.
pub const SHELL_VERIFICATION_PROFILE_VERSION: u32 = 1;

/// The one outcome a verification states: the verifier's run produced
/// the named report.
pub const REPRODUCED_OUTCOME: &str = "reproduced";

/// A verifier's statement about one report of one artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellVerification {
    /// Always [`SHELL_VERIFICATION_PROFILE`].
    pub profile: String,
    /// Always [`SHELL_VERIFICATION_PROFILE_VERSION`].
    pub profile_version: u32,
    /// The artifact the verifier ran.
    pub artifact: ListingArtifact,
    /// The contract it ran against.
    pub contract: ListingContractPin,
    /// The digest of the report its own run produced.
    pub report: String,
    /// Always [`REPRODUCED_OUTCOME`].
    pub outcome: String,
}

impl ShellVerification {
    /// Parse a verification document strictly, as a listing is parsed.
    ///
    /// # Errors
    ///
    /// The first rule the document breaks.
    pub fn parse(bytes: &[u8]) -> Result<Self, ListingError> {
        let verification: Self = id_core::json_unique::from_slice_without_duplicate_keys(bytes)
            .map_err(|error| ListingError::Malformed(error.to_string()))?;
        verification.check()?;
        Ok(verification)
    }

    fn check(&self) -> Result<(), ListingError> {
        let malformed = |why: String| Err(ListingError::Malformed(why));
        if self.profile != SHELL_VERIFICATION_PROFILE
            || self.profile_version != SHELL_VERIFICATION_PROFILE_VERSION
        {
            return malformed(format!(
                "unsupported verification profile {:?} version {}",
                self.profile, self.profile_version
            ));
        }
        if self.outcome != REPRODUCED_OUTCOME {
            return malformed(format!("unknown verification outcome {:?}", self.outcome));
        }
        if self.artifact.name.trim().is_empty() || self.artifact.version.trim().is_empty() {
            return malformed("a verification names the artifact and its version".to_owned());
        }
        for digest in [&self.artifact.digest, &self.contract.digest, &self.report] {
            if !is_blake3_digest(digest) {
                return malformed(format!(
                    "{digest:?} is not blake3:<64 lower-case hex digits>"
                ));
            }
        }
        Ok(())
    }

    /// The document's payload bytes, as this build serializes it.
    ///
    /// # Errors
    ///
    /// Serialization fails, which a valid verification never does.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ListingError> {
        serde_json::to_vec_pretty(self).map_err(|error| ListingError::Malformed(error.to_string()))
    }

    /// The verification a verifier signs after its own run of the suite
    /// produced `report` for `listing`'s artifact. The report must be one
    /// the listing cites and must itself match and pass for the listing,
    /// so a verifier cannot attest a result the listing never claimed.
    ///
    /// # Errors
    ///
    /// The report is not cited by the listing, or does not match it.
    pub fn of_report(listing: &ShellListing, report: &[u8]) -> Result<Self, ListingError> {
        let digest = blake3_digest(report);
        if !listing.evidence.iter().any(|cited| cited.digest == digest) {
            return Err(ListingError::Malformed(format!(
                "the listing does not cite report {digest}; the verifier's run differs"
            )));
        }
        let value = id_core::json_unique::from_slice_without_duplicate_keys(report)
            .map_err(|error| ListingError::Malformed(error.to_string()))?;
        report_matches(listing, &value).map_err(ListingError::Malformed)?;
        Ok(Self {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: listing.artifact.clone(),
            contract: listing.contract.clone(),
            report: digest,
            outcome: REPRODUCED_OUTCOME.to_owned(),
        })
    }

    fn covers(&self, listing: &ShellListing, report: &str) -> bool {
        self.artifact == listing.artifact
            && self.contract == listing.contract
            && self.report == report
    }
}

/// A verification read from a verified bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedVerification {
    /// The verifier: the bundle author's key, lower-case hex.
    pub verifier: String,
    /// The bundle's content hash.
    pub content_hash: String,
    /// The verification document.
    pub verification: ShellVerification,
}

/// Seal `verification` as a program bundle signed by `verifier`.
///
/// # Errors
///
/// The verification breaks the profile, or the bundle cannot be sealed.
pub fn publish_verification(
    verification: &ShellVerification,
    version: u64,
    verifier: &SigningKey,
) -> Result<ProgramBundle, ListingError> {
    verification.check()?;
    let name = format!("shell-verification:{}", verification.artifact.name);
    let description = format!(
        "reproduced conformance report for {} {}",
        verification.artifact.name, verification.artifact.version
    );
    Ok(export(
        verification.to_bytes()?,
        ProgramSpec {
            name: &name,
            version,
            licence: None,
            description: Some(&description),
            categories: &[SHELL_VERIFICATION_CATEGORY],
            http_fetch_sources: &[],
            level: None,
        },
        verifier,
    )?)
}

/// Verify a verification bundle offline and read its document.
///
/// # Errors
///
/// The bundle does not verify, is not a verification, or its payload
/// breaks the profile.
pub fn read_verification(bundle: &[u8]) -> Result<SignedVerification, ListingError> {
    let bundle = ProgramBundle::decode(bundle)?;
    let manifest = bundle.manifest();
    if !manifest
        .categories
        .iter()
        .any(|category| category == SHELL_VERIFICATION_CATEGORY)
    {
        return Err(ListingError::NotAVerification);
    }
    Ok(SignedVerification {
        verifier: manifest.author.clone(),
        content_hash: manifest.content_hash.clone(),
        verification: ShellVerification::parse(bundle.payload())?,
    })
}

/// The trusted verifiers, other than the publisher, whose verifications
/// cover every report the listing cites.
pub(super) fn reproduced_by(
    listing: &ShellListing,
    publisher: &str,
    trusted_verifiers: &BTreeSet<String>,
    verifications: &[SignedVerification],
) -> BTreeSet<String> {
    trusted_verifiers
        .iter()
        .filter(|verifier| verifier.as_str() != publisher)
        .filter(|verifier| {
            listing.evidence.iter().all(|cited| {
                verifications.iter().any(|signed| {
                    &signed.verifier == *verifier
                        && signed.verification.covers(listing, &cited.digest)
                })
            })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use super::*;
    use crate::shell_listing::{
        CONFORMANCE_REPORT_EVIDENCE, ListingEvidence, ListingSource, ListingStatement,
        SHELL_LISTING_PROFILE, SHELL_LISTING_PROFILE_VERSION,
    };

    fn make_verification(
        name: String,
        version: String,
        artifact_bytes: &[u8],
        contract_version: u32,
        contract_revision: u32,
        contract_bytes: &[u8],
        report_bytes: &[u8],
    ) -> ShellVerification {
        ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version,
                digest: blake3_digest(artifact_bytes),
            },
            contract: ListingContractPin {
                version: contract_version,
                revision: contract_revision,
                digest: blake3_digest(contract_bytes),
            },
            report: blake3_digest(report_bytes),
            outcome: REPRODUCED_OUTCOME.to_owned(),
        }
    }

    fn make_listing(
        artifact: ListingArtifact,
        contract: ListingContractPin,
        evidence_digests: Vec<String>,
    ) -> ShellListing {
        ShellListing {
            profile: SHELL_LISTING_PROFILE.to_owned(),
            profile_version: SHELL_LISTING_PROFILE_VERSION,
            requires: Vec::new(),
            artifact,
            source: ListingSource {
                location: "https://example.invalid/shell".to_owned(),
                license: "MIT".to_owned(),
            },
            targets: vec!["x86_64-unknown-linux-gnu".to_owned()],
            contract,
            statement: ListingStatement {
                sends: BTreeSet::new(),
                presents: BTreeSet::new(),
                providers: Vec::new(),
                workflow: Vec::new(),
            },
            exclusions: Vec::new(),
            evidence: evidence_digests
                .into_iter()
                .map(|digest| ListingEvidence {
                    kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                    digest,
                })
                .collect(),
            extensions: std::collections::BTreeMap::new(),
        }
    }

    proptest::proptest! {
        #[test]
        fn verification_json_round_trip_and_strict_checks(
            name in "[a-z][a-z0-9-]{0,24}",
            version in r"[0-9]+\.[0-9]+\.[0-9]+",
            artifact_bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..32),
            contract_version in 1u32..100u32,
            contract_revision in 0u32..100u32,
            contract_bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..32),
            report_bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..32),
        ) {
            let v = make_verification(
                name,
                version,
                &artifact_bytes,
                contract_version,
                contract_revision,
                &contract_bytes,
                &report_bytes,
            );
            let bytes = v.to_bytes().expect("valid verification serializes");
            let parsed = ShellVerification::parse(&bytes).expect("valid verification parses");
            proptest::prop_assert_eq!(&parsed, &v);

            // Wrong profile version must fail closed.
            let mut bad_ver = v.clone();
            bad_ver.profile_version = SHELL_VERIFICATION_PROFILE_VERSION.wrapping_add(1);
            let bad_bytes = serde_json::to_vec(&bad_ver).expect("serializes");
            proptest::prop_assert!(matches!(
                ShellVerification::parse(&bad_bytes),
                Err(ListingError::Malformed(_))
            ));

            // Wrong outcome must fail closed.
            let mut bad_outcome = v.clone();
            bad_outcome.outcome = "failed".to_owned();
            let bad_bytes = serde_json::to_vec(&bad_outcome).expect("serializes");
            proptest::prop_assert!(matches!(
                ShellVerification::parse(&bad_bytes),
                Err(ListingError::Malformed(_))
            ));

            // Uppercase digest hex must fail closed.
            let mut bad_digest = v;
            bad_digest.report = bad_digest.report.to_ascii_uppercase();
            let bad_bytes = serde_json::to_vec(&bad_digest).expect("serializes");
            proptest::prop_assert!(matches!(
                ShellVerification::parse(&bad_bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        #[test]
        fn publish_and_read_verification_bundle_round_trip_and_tamper_detection(
            seed in proptest::array::uniform32(proptest::num::u8::ANY),
            bundle_version in 1u64..10_000u64,
            name in "[a-z][a-z0-9-]{0,16}",
            report_bytes in proptest::collection::vec(proptest::num::u8::ANY, 1..32),
            flip_pos in 0usize..512usize,
            flip_mask in 1u8..=u8::MAX,
        ) {
            let key = SigningKey::from_bytes(&seed);
            let v = make_verification(
                name,
                "1.0.0".to_owned(),
                b"artifact",
                1,
                0,
                b"contract",
                &report_bytes,
            );
            let bundle = publish_verification(&v, bundle_version, &key)
                .expect("valid verification publishes");
            let encoded = bundle.to_bytes();
            let read = read_verification(&encoded).expect("signed verification reads back");
            proptest::prop_assert_eq!(read.verification, v);

            // Flipping any byte in the signed bundle must break verification.
            let mut tampered = encoded;
            let idx = flip_pos % tampered.len();
            tampered[idx] ^= flip_mask;
            proptest::prop_assert!(read_verification(&tampered).is_err());
        }

        #[test]
        fn reproduced_by_excludes_publisher_untrusted_and_partial_coverage(
            publisher_id in "[a-f0-9]{8}",
            verifier_id in "[a-f0-9]{8}",
            extra_untrusted in "[a-f0-9]{8}",
            r1 in proptest::collection::vec(proptest::num::u8::ANY, 1..16),
            r2 in proptest::collection::vec(proptest::num::u8::ANY, 1..16),
        ) {
            let d1 = blake3_digest(&r1);
            let d2 = blake3_digest(&r2);
            let artifact = ListingArtifact {
                name: "demo-shell".to_owned(),
                version: "1.0.0".to_owned(),
                digest: blake3_digest(b"art"),
            };
            let contract = ListingContractPin {
                version: 1,
                revision: 0,
                digest: blake3_digest(b"con"),
            };
            let listing = make_listing(
                artifact.clone(),
                contract.clone(),
                vec![d1.clone(), d2.clone()],
            );

            let trusted: BTreeSet<String> =
                [publisher_id.clone(), verifier_id.clone()].into_iter().collect();

            let mk_signed = |who: &str, report: &str| SignedVerification {
                verifier: who.to_owned(),
                content_hash: blake3_digest(report.as_bytes()),
                verification: ShellVerification {
                    profile: SHELL_VERIFICATION_PROFILE.to_owned(),
                    profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
                    artifact: artifact.clone(),
                    contract: contract.clone(),
                    report: report.to_owned(),
                    outcome: REPRODUCED_OUTCOME.to_owned(),
                },
            };

            // Publisher self-verifying both reports must never count.
            let self_only = vec![mk_signed(&publisher_id, &d1), mk_signed(&publisher_id, &d2)];
            proptest::prop_assert!(reproduced_by(&listing, &publisher_id, &trusted, &self_only).is_empty());

            // Untrusted verifier covering both reports must not count unless it matches verifier_id.
            let untrusted_only = vec![
                mk_signed(&extra_untrusted, &d1),
                mk_signed(&extra_untrusted, &d2),
            ];
            let res_untrusted = reproduced_by(&listing, &publisher_id, &trusted, &untrusted_only);
            let untrusted_is_valid_verifier =
                extra_untrusted == verifier_id && extra_untrusted != publisher_id;
            proptest::prop_assert_eq!(!res_untrusted.is_empty(), untrusted_is_valid_verifier);

            // Partial coverage (only d1) does not count when d1 != d2.
            if d1 != d2 {
                let partial = vec![mk_signed(&verifier_id, &d1)];
                proptest::prop_assert!(reproduced_by(&listing, &publisher_id, &trusted, &partial).is_empty());
            }

            // Full coverage by trusted non-publisher verifier counts.
            let full = vec![mk_signed(&verifier_id, &d1), mk_signed(&verifier_id, &d2)];
            let res_full = reproduced_by(&listing, &publisher_id, &trusted, &full);
            if verifier_id != publisher_id {
                proptest::prop_assert!(res_full.contains(&verifier_id));
                proptest::prop_assert_eq!(res_full.len(), 1);
            } else {
                proptest::prop_assert!(res_full.is_empty());
            }
        }
    }
}
