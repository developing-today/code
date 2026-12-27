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
