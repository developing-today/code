//! Shell listings: the portable registry profile for third-party shells
//! (#20320; design of record
//! `doc/2026-12-05T23-45-00Z_design_more_shells_v4/`, decisions D3 and D4).
//!
//! **Record family.** A listing rides the program registry line that
//! already carries world programs ([`crate::program_registry`]): it is
//! the payload of a signed program bundle whose manifest carries the
//! [`SHELL_LISTING_CATEGORY`] category. That gives a listing the
//! existing publication identity and trust for free: the publisher is
//! the bundle's author key, the bundle signature attributes every byte,
//! (author, name, version) is monotonic and a second bundle claiming the
//! same version is a provenance conflict, an author's signed unpublish
//! or an operator's removal delists it on that registry, and any
//! registry (self-hosted, mirrored, or ours) serves it through the same
//! list and fetch operations. No hosted account or central approval is
//! involved, and no new record type or protocol is added.
//!
//! **What a listing states.** The shell artifact (name, version, BLAKE3
//! digest), where its source lives and its licence, the targets it
//! claims, the exact contract it was tested against (no semver ranges,
//! D4), its capability statement and exclusions, and the digests of the
//! conformance reports (`id world contract --check-suite --json`) that
//! back the claim. Unknown fields are refused; optional metadata goes in
//! `extensions`, which is kept and grants nothing. A listing that
//! `requires` a profile this reader does not know fails closed for any
//! compatibility claim.
//!
//! **What a reader concludes.** [`inspect`] binds a listing to the
//! reports the reader fetched, the reader's own embedded contract, its
//! own publisher trust list, and what one registry was observed to hold
//! and when. Every listing-carried report is the publisher's
//! self-report ([`EvidenceBasis::SelfReported`]). A verifier's
//! independently reproduced result is a separate signed statement
//! ([`verification`]); only a verifier on the reader's own verifier trust
//! list, other than the publisher, that reproduced every cited report
//! makes the evidence [`EvidenceBasis::Reproduced`]. A passing report is neither a
//! safety certification nor a grant, and nothing here downloads,
//! installs or runs the shell. Delisting affects one registry's
//! discovery; it does not revoke a local installation, and an offline
//! reader reports the head and time it observed rather than claiming
//! current global revocation.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::program_bundle::{BundleError, ProgramBundle, ProgramSpec, export};
use crate::shell_contract::{SHELL_CONTRACT_JSON, ShellContract};

/// The bundle category that marks a program bundle's payload as a
/// shell listing rather than a world module.
pub const SHELL_LISTING_CATEGORY: &str = "id-shell-listing-v1";

/// The `profile` value of a shell listing document.
pub const SHELL_LISTING_PROFILE: &str = "id-shell-listing";

/// The listing profile version this build reads.
pub const SHELL_LISTING_PROFILE_VERSION: u32 = 1;

/// The only evidence kind this profile version knows.
pub const CONFORMANCE_REPORT_EVIDENCE: &str = "conformance-report";

/// Required profiles this reader understands. None yet: any entry in a
/// listing's `requires` fails closed for a compatibility claim.
const KNOWN_REQUIRED_PROFILES: &[&str] = &[];

/// A shell listing document, the payload of a listing bundle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellListing {
    /// Always [`SHELL_LISTING_PROFILE`].
    pub profile: String,
    /// Always [`SHELL_LISTING_PROFILE_VERSION`] for this reader.
    pub profile_version: u32,
    /// Extension profiles a reader must understand before it may make
    /// any compatibility claim from this listing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// The shell artifact this listing describes.
    pub artifact: ListingArtifact,
    /// Where the artifact's source and install live, and its licence.
    pub source: ListingSource,
    /// Target triples the publisher claims.
    pub targets: Vec<String>,
    /// The exact contract the artifact was tested against.
    pub contract: ListingContractPin,
    /// The capability statement the reports assessed.
    pub statement: ListingStatement,
    /// Areas the shell explicitly does not claim.
    #[serde(default)]
    pub exclusions: Vec<String>,
    /// Digests of the conformance reports behind the claim.
    pub evidence: Vec<ListingEvidence>,
    /// Optional metadata, kept verbatim and granting nothing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<String, Value>,
}

/// The listed shell artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingArtifact {
    /// Artifact name.
    pub name: String,
    /// Publisher-assigned artifact version.
    pub version: String,
    /// BLAKE3 digest of the artifact, `blake3:<hex>`.
    pub digest: String,
}

/// Where the shell comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingSource {
    /// Source or install location, as the publisher states it. A reader
    /// shows it; discovery never fetches or runs it.
    pub location: String,
    /// The licence statement, recorded and not adjudicated.
    pub license: String,
}

/// The contract pin a listing was tested against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingContractPin {
    /// Contract wire version.
    pub version: u32,
    /// Contract revision.
    pub revision: u32,
    /// BLAKE3 digest of the contract document, `blake3:<hex>`.
    pub digest: String,
}

/// The capability statement, the same closed shape the public
/// conformance suite uses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingStatement {
    /// Client frames the shell may send.
    pub sends: BTreeSet<String>,
    /// Server frames the shell presents.
    pub presents: BTreeSet<String>,
    /// Providers the shell declares.
    #[serde(default)]
    pub providers: Vec<String>,
    /// Client frames its workflow exercises.
    pub workflow: Vec<String>,
}

/// One piece of evidence the listing cites.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingEvidence {
    /// Always [`CONFORMANCE_REPORT_EVIDENCE`] in this profile version.
    pub kind: String,
    /// BLAKE3 digest of the report bytes, `blake3:<hex>`.
    pub digest: String,
}

mod verification;

pub use verification::{
    REPRODUCED_OUTCOME, SHELL_VERIFICATION_CATEGORY, SHELL_VERIFICATION_PROFILE,
    SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification, SignedVerification,
    publish_verification, read_verification,
};

/// Why a listing was refused before inspection.
#[derive(Debug, thiserror::Error)]
pub enum ListingError {
    /// The bundle does not verify.
    #[error(transparent)]
    Bundle(#[from] BundleError),
    /// The bundle is a program, not a shell listing.
    #[error("the bundle is not a shell listing (no {SHELL_LISTING_CATEGORY} category)")]
    NotAListing,
    /// The bundle is not a shell verification.
    #[error("the bundle is not a shell verification (no {SHELL_VERIFICATION_CATEGORY} category)")]
    NotAVerification,
    /// The listing document is malformed or breaks the profile.
    #[error("the shell listing is malformed: {0}")]
    Malformed(String),
}

impl ShellListing {
    /// Parse a listing document strictly: duplicate keys, unknown
    /// fields, another profile or version, empty identity fields and
    /// malformed digests are refused.
    ///
    /// # Errors
    ///
    /// The first rule the document breaks.
    pub fn parse(bytes: &[u8]) -> Result<Self, ListingError> {
        let listing: Self = id_core::json_unique::from_slice_without_duplicate_keys(bytes)
            .map_err(|error| ListingError::Malformed(error.to_string()))?;
        listing.check()?;
        Ok(listing)
    }

    fn check(&self) -> Result<(), ListingError> {
        let malformed = |why: &str| Err(ListingError::Malformed(why.to_owned()));
        if self.profile != SHELL_LISTING_PROFILE {
            return Err(ListingError::Malformed(format!(
                "unsupported listing profile {:?}",
                self.profile
            )));
        }
        if self.profile_version != SHELL_LISTING_PROFILE_VERSION {
            return Err(ListingError::Malformed(format!(
                "unsupported listing profile version {}",
                self.profile_version
            )));
        }
        if [
            &self.artifact.name,
            &self.artifact.version,
            &self.source.location,
            &self.source.license,
        ]
        .iter()
        .any(|field| field.trim().is_empty())
        {
            return malformed(
                "artifact name and version, source location and license must be non-empty",
            );
        }
        if self.targets.is_empty() || self.targets.iter().any(|target| target.trim().is_empty()) {
            return malformed("a listing names at least one non-empty target");
        }
        if !is_blake3_digest(&self.artifact.digest) {
            return malformed("artifact digest must be blake3:<64 lower-case hex digits>");
        }
        if !is_blake3_digest(&self.contract.digest) {
            return malformed("contract digest must be blake3:<64 lower-case hex digits>");
        }
        if self.evidence.is_empty() {
            return malformed("a listing cites at least one conformance report");
        }
        for evidence in &self.evidence {
            if evidence.kind != CONFORMANCE_REPORT_EVIDENCE {
                return Err(ListingError::Malformed(format!(
                    "unknown evidence kind {:?}",
                    evidence.kind
                )));
            }
            if !is_blake3_digest(&evidence.digest) {
                return malformed("evidence digest must be blake3:<64 lower-case hex digits>");
            }
        }
        Ok(())
    }

    /// The listing's canonical payload bytes: the document as this
    /// build serializes it.
    ///
    /// # Errors
    ///
    /// Serialization fails, which a valid listing never does.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ListingError> {
        serde_json::to_vec_pretty(self).map_err(|error| ListingError::Malformed(error.to_string()))
    }
}

/// A listing read from a verified bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedListing {
    /// The publisher: the bundle author's key, lower-case hex.
    pub publisher: String,
    /// The bundle's name, scoped to the publisher.
    pub name: String,
    /// The publisher's monotonic version of this listing.
    pub version: u64,
    /// The bundle's content hash: the BLAKE3 of the listing payload.
    pub content_hash: String,
    /// The listing document.
    pub listing: ShellListing,
}

/// Sign `listing` as version `version` of the publisher's listing for
/// its artifact name.
///
/// # Errors
///
/// The listing breaks the profile, or the bundle cannot be sealed.
pub fn publish_listing(
    listing: &ShellListing,
    version: u64,
    publisher: &SigningKey,
) -> Result<ProgramBundle, ListingError> {
    listing.check()?;
    let name = format!("shell-listing:{}", listing.artifact.name);
    let description = format!(
        "shell listing for {} {}",
        listing.artifact.name, listing.artifact.version
    );
    Ok(export(
        listing.to_bytes()?,
        ProgramSpec {
            name: &name,
            version,
            licence: Some(&listing.source.license),
            description: Some(&description),
            categories: &[SHELL_LISTING_CATEGORY],
            http_fetch_sources: &[],
            level: None,
        },
        publisher,
    )?)
}

/// Verify a listing bundle offline and read its listing.
///
/// # Errors
///
/// The bundle does not verify, is not a listing, or its payload breaks
/// the profile.
pub fn read_listing(bundle: &[u8]) -> Result<SignedListing, ListingError> {
    let bundle = ProgramBundle::decode(bundle)?;
    let manifest = bundle.manifest();
    if !manifest
        .categories
        .iter()
        .any(|category| category == SHELL_LISTING_CATEGORY)
    {
        return Err(ListingError::NotAListing);
    }
    let listing = ShellListing::parse(bundle.payload())?;
    Ok(SignedListing {
        publisher: manifest.author.clone(),
        name: manifest.name.clone(),
        version: manifest.version,
        content_hash: manifest.content_hash.clone(),
        listing,
    })
}

/// What a reader observed one registry to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryObservation {
    /// Which registry, as the reader names it.
    pub registry: String,
    /// Unix seconds when the reader read it.
    pub observed_at: u64,
    /// Whether that registry listed this listing's content hash then.
    pub listed: bool,
}

/// The reader's side of an inspection.
#[derive(Clone, Debug)]
pub struct InspectContext<'a> {
    /// The reader's own contract; a listing pinned to another is
    /// incompatible for this reader.
    pub contract: &'a ShellContract,
    /// Publisher keys (lower-case hex) the reader accepts.
    pub trusted_publishers: &'a BTreeSet<String>,
    /// Report documents the reader fetched; each is matched to the
    /// listing's evidence by its BLAKE3 digest.
    pub reports: &'a [Vec<u8>],
    /// Verifier keys (lower-case hex) the reader accepts for independent
    /// verifications. The listing's own publisher never counts as one.
    pub trusted_verifiers: &'a BTreeSet<String>,
    /// Verifications the reader fetched, already read from their
    /// bundles; those from untrusted verifiers are ignored.
    pub verifications: &'a [SignedVerification],
    /// What a registry was observed to hold, or `None` for a listing
    /// read only from a local file.
    pub observation: Option<RegistryObservation>,
    /// Unix seconds now.
    pub now: u64,
    /// How old an observation may be and still count as fresh.
    pub max_age_secs: u64,
}

/// Whether the reader trusts the publisher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublisherStanding {
    /// On the reader's trust list.
    Trusted,
    /// Attributable (the signature verifies) but not trusted.
    Unknown,
}

/// Whether the listing's pins match the reader's contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compatibility {
    /// The exact contract the reader runs.
    Matches,
    /// Anything else, with the reason.
    Incompatible(String),
}

/// Who stands behind the evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceBasis {
    /// The publisher's own report, carried in its listing, with no
    /// trusted independent verification of every cited report.
    SelfReported,
    /// Every cited report was also reproduced by a verifier the reader
    /// trusts, other than the publisher; see
    /// [`ListingInspection::verified_by`].
    Reproduced,
}

/// What the cited reports show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvidenceStanding {
    /// Every cited report was fetched, matches the listing and passed.
    Passed(EvidenceBasis),
    /// A cited report was not among those the reader fetched.
    Missing(String),
    /// A fetched report is not a conformance report.
    Corrupt(String),
    /// A report is about something other than this listing, or failed.
    Mismatch(String),
}

/// How current the reader's view of the listing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// Observed on a registry within the allowed age.
    Fresh {
        /// When.
        observed_at: u64,
    },
    /// Observed, but longer ago than the allowed age.
    Stale {
        /// When.
        observed_at: u64,
    },
    /// Never observed on a registry (a local file).
    Unobserved,
}

/// A reader's conclusion about one listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingInspection {
    /// The publisher key, lower-case hex.
    pub publisher: String,
    /// Whether the reader trusts it.
    pub standing: PublisherStanding,
    /// Whether the pins match the reader's contract.
    pub compatibility: Compatibility,
    /// What the reports show.
    pub evidence: EvidenceStanding,
    /// How current the view is.
    pub freshness: Freshness,
    /// Whether the observed registry listed it; `None` when unobserved.
    pub listed: Option<bool>,
    /// The registry and time the view rests on, for display.
    pub observed: Option<(String, u64)>,
    /// The trusted verifiers that reproduced every cited report; empty
    /// unless the evidence passed.
    pub verified_by: BTreeSet<String>,
}

impl ListingInspection {
    /// Whether the reader may show the listing as currently compatible
    /// on the publisher's own evidence: a trusted publisher, an exact
    /// contract match, passing reports that match the listing, and a
    /// fresh observation of a registry that lists it. This is never a
    /// safety certification or a grant.
    #[must_use]
    pub fn shows_current_compatibility(&self) -> bool {
        self.standing == PublisherStanding::Trusted
            && self.compatibility == Compatibility::Matches
            && matches!(self.evidence, EvidenceStanding::Passed(_))
            && matches!(self.freshness, Freshness::Fresh { .. })
            && self.listed == Some(true)
    }
}

/// Inspect a verified listing from the reader's side.
#[must_use]
pub fn inspect(signed: &SignedListing, context: &InspectContext<'_>) -> ListingInspection {
    let listing = &signed.listing;
    let standing = if context.trusted_publishers.contains(&signed.publisher) {
        PublisherStanding::Trusted
    } else {
        PublisherStanding::Unknown
    };
    let (freshness, listed, observed) = match &context.observation {
        Some(observation) => {
            let fresh = context.now.saturating_sub(observation.observed_at) <= context.max_age_secs;
            let freshness = if fresh {
                Freshness::Fresh {
                    observed_at: observation.observed_at,
                }
            } else {
                Freshness::Stale {
                    observed_at: observation.observed_at,
                }
            };
            (
                freshness,
                Some(observation.listed),
                Some((observation.registry.clone(), observation.observed_at)),
            )
        }
        None => (Freshness::Unobserved, None, None),
    };
    let mut evidence = evidence_standing(listing, context.reports);
    let verified_by = if matches!(evidence, EvidenceStanding::Passed(_)) {
        verification::reproduced_by(
            listing,
            &signed.publisher,
            context.trusted_verifiers,
            context.verifications,
        )
    } else {
        BTreeSet::new()
    };
    if !verified_by.is_empty() {
        evidence = EvidenceStanding::Passed(EvidenceBasis::Reproduced);
    }
    ListingInspection {
        publisher: signed.publisher.clone(),
        standing,
        compatibility: compatibility(listing, context.contract),
        evidence,
        freshness,
        listed,
        observed,
        verified_by,
    }
}

fn compatibility(listing: &ShellListing, contract: &ShellContract) -> Compatibility {
    if let Some(unknown) = listing
        .requires
        .iter()
        .find(|profile| !KNOWN_REQUIRED_PROFILES.contains(&profile.as_str()))
    {
        return Compatibility::Incompatible(format!(
            "the listing requires profile {unknown:?}, which this reader does not support"
        ));
    }
    let digest = contract_digest();
    if listing.contract.version != contract.version
        || listing.contract.revision != contract.revision
        || listing.contract.digest != digest
    {
        return Compatibility::Incompatible(format!(
            "the listing was tested against contract v{}.{} ({}); this reader runs v{}.{} ({digest})",
            listing.contract.version,
            listing.contract.revision,
            listing.contract.digest,
            contract.version,
            contract.revision
        ));
    }
    Compatibility::Matches
}

fn evidence_standing(listing: &ShellListing, reports: &[Vec<u8>]) -> EvidenceStanding {
    for evidence in &listing.evidence {
        let Some(report) = reports
            .iter()
            .find(|report| blake3_digest(report) == evidence.digest)
        else {
            return EvidenceStanding::Missing(format!(
                "report {} was not fetched or does not match its digest",
                evidence.digest
            ));
        };
        let report: Value = match id_core::json_unique::from_slice_without_duplicate_keys(report) {
            Ok(value) => value,
            Err(error) => return EvidenceStanding::Corrupt(error.to_string()),
        };
        if report["schema"] != "id-shell-conformance-report" || report["schema_version"] != 1 {
            return EvidenceStanding::Corrupt(format!(
                "report {} is not an id-shell-conformance-report v1",
                evidence.digest
            ));
        }
        if let Err(why) = report_matches(listing, &report) {
            return EvidenceStanding::Mismatch(format!("report {}: {why}", evidence.digest));
        }
    }
    EvidenceStanding::Passed(EvidenceBasis::SelfReported)
}

fn report_matches(listing: &ShellListing, report: &Value) -> Result<(), String> {
    if report["profile"] != "strict-public/v1" {
        return Err("the report is not from the strict public profile".to_owned());
    }
    if report["passed"] != true {
        return Err("the report did not pass".to_owned());
    }
    let contract = &report["contract"];
    let pinned = contract["digest"]["value"]
        .as_str()
        .map(|value| format!("blake3:{value}"));
    if contract["version"] != listing.contract.version
        || contract["revision"] != listing.contract.revision
        || contract["digest"]["algorithm"] != "blake3"
        || pinned.as_deref() != Some(listing.contract.digest.as_str())
    {
        return Err(
            "the report was made against another contract than the listing pins".to_owned(),
        );
    }
    let checks = report["checks"]
        .as_array()
        .filter(|checks| !checks.is_empty())
        .ok_or("the report checks no shell")?;
    // A report may check several cases of one artifact. Every case about
    // this artifact must pass on a recorded session for a claimed target,
    // and one of them must have assessed exactly the listed statement.
    let statement = serde_json::to_value(&listing.statement).map_err(|error| error.to_string())?;
    let about_this_artifact = checks
        .iter()
        .filter(|check| {
            let artifact = &check["artifact"];
            artifact["name"] == listing.artifact.name.as_str()
                && artifact["version"] == listing.artifact.version.as_str()
                && artifact["digest"] == listing.artifact.digest.as_str()
        })
        .collect::<Vec<_>>();
    if about_this_artifact.is_empty() {
        return Err("the report is about another artifact than the listing".to_owned());
    }
    for check in &about_this_artifact {
        if !check["target"]
            .as_str()
            .is_some_and(|target| listing.targets.iter().any(|listed| listed == target))
        {
            return Err("the report checks a target the listing does not claim".to_owned());
        }
        let passed = check["checks"].as_array().is_some_and(|outcomes| {
            !outcomes.is_empty() && outcomes.iter().all(|outcome| outcome["outcome"] == "pass")
        });
        if !passed {
            return Err(
                "a shell check in the report did not pass on a recorded session".to_owned(),
            );
        }
    }
    if !about_this_artifact
        .iter()
        .any(|check| same_statement(&check["statement"], &statement))
    {
        return Err("the report never assessed the listed capability statement".to_owned());
    }
    Ok(())
}

/// Compare two statements as the suite reads them: `sends` and
/// `presents` are sets, `providers` and `workflow` lists.
fn same_statement(reported: &Value, listed: &Value) -> bool {
    let set = |value: &Value, key: &str| -> Option<BTreeSet<String>> {
        value[key]
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    let list = |value: &Value, key: &str| -> Option<Vec<String>> {
        match &value[key] {
            Value::Null => Some(Vec::new()),
            Value::Array(items) => items
                .iter()
                .map(|item| item.as_str().map(str::to_owned))
                .collect(),
            _ => None,
        }
    };
    ["sends", "presents"]
        .iter()
        .all(|key| set(reported, key).is_some() && set(reported, key) == set(listed, key))
        && ["providers", "workflow"]
            .iter()
            .all(|key| list(reported, key).is_some() && list(reported, key) == list(listed, key))
}

/// The reader's embedded contract digest, `blake3:<hex>`.
#[must_use]
pub fn contract_digest() -> String {
    blake3_digest(SHELL_CONTRACT_JSON.as_bytes())
}

/// The `blake3:<hex>` digest of `bytes`.
#[must_use]
pub fn blake3_digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn is_blake3_digest(value: &str) -> bool {
    value.strip_prefix("blake3:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[cfg(test)]
mod tests;
