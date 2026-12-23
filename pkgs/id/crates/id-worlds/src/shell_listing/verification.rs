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
    if listing.evidence.is_empty() {
        return BTreeSet::new();
    }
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
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use std::collections::BTreeMap;

    use super::*;
    use crate::shell_listing::{
        CONFORMANCE_REPORT_EVIDENCE, ListingEvidence, ListingSource, ListingStatement,
        SHELL_LISTING_PROFILE, SHELL_LISTING_PROFILE_VERSION,
    };
    use proptest::prelude::*;

    fn non_blank_ident() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9._-]{0,15}"
    }

    fn valid_verification_strategy() -> impl Strategy<Value = ShellVerification> {
        (
            non_blank_ident(),
            non_blank_ident(),
            prop::collection::vec(any::<u8>(), 1..=32),
            any::<u32>(),
            any::<u32>(),
            prop::collection::vec(any::<u8>(), 1..=32),
            prop::collection::vec(any::<u8>(), 1..=32),
        )
            .prop_map(
                |(name, version, art_bytes, c_ver, c_rev, c_bytes, r_bytes)| ShellVerification {
                    profile: SHELL_VERIFICATION_PROFILE.to_owned(),
                    profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
                    artifact: ListingArtifact {
                        name,
                        version,
                        digest: blake3_digest(&art_bytes),
                    },
                    contract: ListingContractPin {
                        version: c_ver,
                        revision: c_rev,
                        digest: blake3_digest(&c_bytes),
                    },
                    report: blake3_digest(&r_bytes),
                    outcome: REPRODUCED_OUTCOME.to_owned(),
                },
            )
    }

    fn listing_with_evidence(
        artifact: ListingArtifact,
        contract: ListingContractPin,
        report_digests: Vec<String>,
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
            evidence: report_digests
                .into_iter()
                .map(|digest| ListingEvidence {
                    kind: CONFORMANCE_REPORT_EVIDENCE.to_owned(),
                    digest,
                })
                .collect(),
            extensions: BTreeMap::new(),
        }
    }

    proptest! {
        #[test]
        fn verification_json_roundtrip_and_strict_rejection(v in valid_verification_strategy()) {
            let bytes = v.to_bytes().unwrap();
            let parsed = ShellVerification::parse(&bytes).unwrap();
            prop_assert_eq!(&parsed, &v);

            let mut bad_profile = v.clone();
            bad_profile.profile = "other-profile".to_owned();
            prop_assert!(matches!(
                ShellVerification::parse(&bad_profile.to_bytes().unwrap()),
                Err(ListingError::Malformed(_))
            ));

            let mut bad_version = v.clone();
            bad_version.profile_version = SHELL_VERIFICATION_PROFILE_VERSION.wrapping_add(1);
            prop_assert!(matches!(
                ShellVerification::parse(&bad_version.to_bytes().unwrap()),
                Err(ListingError::Malformed(_))
            ));

            let mut bad_outcome = v.clone();
            bad_outcome.outcome = "failed".to_owned();
            prop_assert!(matches!(
                ShellVerification::parse(&bad_outcome.to_bytes().unwrap()),
                Err(ListingError::Malformed(_))
            ));

            let mut blank_name = v.clone();
            blank_name.artifact.name = "   ".to_owned();
            prop_assert!(matches!(
                ShellVerification::parse(&blank_name.to_bytes().unwrap()),
                Err(ListingError::Malformed(_))
            ));

            let mut bad_digest = v.clone();
            bad_digest.report = "sha256:0000".to_owned();
            prop_assert!(matches!(
                ShellVerification::parse(&bad_digest.to_bytes().unwrap()),
                Err(ListingError::Malformed(_))
            ));

            let mut obj: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            obj.as_object_mut()
                .unwrap()
                .insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
            let with_extra = serde_json::to_vec(&obj).unwrap();
            prop_assert!(matches!(
                ShellVerification::parse(&with_extra),
                Err(ListingError::Malformed(_))
            ));
        }

        #[test]
        fn publish_and_read_verification_bundle_roundtrip(
            v in valid_verification_strategy(),
            version in 1_u64..=1_000,
            seed in any::<[u8; 32]>(),
        ) {
            let key = SigningKey::from_bytes(&seed);
            let bundle = publish_verification(&v, version, &key).unwrap();
            let raw = bundle.to_bytes();
            let signed = read_verification(&raw).unwrap();
            prop_assert_eq!(signed.verification, v);
            prop_assert!(!signed.verifier.is_empty());
            prop_assert!(!signed.content_hash.is_empty());
        }

        #[test]
        fn reproduced_by_fails_closed_on_empty_evidence(
            v in valid_verification_strategy(),
            publisher in non_blank_ident(),
            trusted in prop::collection::btree_set(non_blank_ident(), 0..=4),
        ) {
            let listing = listing_with_evidence(v.artifact.clone(), v.contract.clone(), Vec::new());
            let signed: Vec<SignedVerification> = trusted
                .iter()
                .map(|verifier| SignedVerification {
                    verifier: verifier.clone(),
                    content_hash: blake3_digest(verifier.as_bytes()),
                    verification: v.clone(),
                })
                .collect();
            let result = reproduced_by(&listing, &publisher, &trusted, &signed);
            prop_assert!(result.is_empty());
        }

        #[test]
        fn reproduced_by_excludes_publisher_and_requires_full_coverage(
            v in valid_verification_strategy(),
            report_b_bytes in prop::collection::vec(any::<u8>(), 1..=32),
            publisher in non_blank_ident(),
            verifier_full in non_blank_ident(),
            verifier_partial in non_blank_ident(),
        ) {
            prop_assume!(publisher != verifier_full);
            prop_assume!(publisher != verifier_partial);
            prop_assume!(verifier_full != verifier_partial);

            let report_a = v.report.clone();
            let report_b = blake3_digest(&report_b_bytes);
            prop_assume!(report_a != report_b);

            let listing = listing_with_evidence(
                v.artifact.clone(),
                v.contract.clone(),
                vec![report_a.clone(), report_b.clone()],
            );

            let make_signed = |who: &str, report: &str| {
                let mut doc = v.clone();
                doc.report = report.to_owned();
                SignedVerification {
                    verifier: who.to_owned(),
                    content_hash: blake3_digest(format!("{who}:{report}").as_bytes()),
                    verification: doc,
                }
            };

            let trusted = BTreeSet::from([
                publisher.clone(),
                verifier_full.clone(),
                verifier_partial.clone(),
            ]);
            let verifications = vec![
                // Publisher covers every cited report, yet must never count.
                make_signed(&publisher, &report_a),
                make_signed(&publisher, &report_b),
                // Full independent verifier covers every cited report.
                make_signed(&verifier_full, &report_a),
                make_signed(&verifier_full, &report_b),
                // Partial independent verifier covers only one of two cited reports.
                make_signed(&verifier_partial, &report_a),
            ];

            let result = reproduced_by(&listing, &publisher, &trusted, &verifications);
            prop_assert!(!result.contains(&publisher));
            prop_assert!(!result.contains(&verifier_partial));
            prop_assert!(result.contains(&verifier_full));
            prop_assert_eq!(result.len(), 1);
        }
    }
}
