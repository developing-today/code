//! `id shell-listing`: publish and inspect signed shell listings
//! (#20320).
//!
//! A listing is the payload of a signed program bundle with the
//! `id-shell-listing-v1` category. `publish` checks a listing document
//! against the profile and signs it; `inspect` verifies a bundle and
//! prints [`id_worlds::shell_listing::inspect`]'s conclusion for the
//! reader's trust list, fetched reports and, when a gallery directory is
//! named, what that gallery lists now. `attest` signs a verifier's
//! independent verification of one cited report. None contacts a host:
//! a gallery is a directory on this machine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};

use id_worlds::program_gallery::Gallery;
use id_worlds::program_registry::AdmitAll;
use id_worlds::shell_contract::ShellContract;
use id_worlds::shell_listing::{
    Compatibility, EvidenceBasis, EvidenceStanding, Freshness, InspectContext, ListingInspection,
    PublisherStanding, RegistryObservation, ShellListing, ShellVerification, SignedListing,
    SignedVerification, inspect, publish_listing, publish_verification, read_listing,
    read_verification,
};

use crate::cli::{ShellListingArgs, ShellListingCommand};

/// Run `id shell-listing`.
///
/// # Errors
///
/// A file does not read, the listing breaks the profile, the bundle does
/// not verify, a trust key is not 64 hex characters, or the gallery
/// refuses the bundle.
pub async fn cmd_shell_listing(args: ShellListingArgs) -> Result<()> {
    match args.command {
        ShellListingCommand::Publish {
            listing,
            key_file,
            version,
            out,
            gallery,
        } => {
            let secret = id_store::store::load_or_create_keypair(&key_file).await?;
            let key = SigningKey::from_bytes(&secret.to_bytes());
            let published = publish(&listing, &key, version, &out, gallery.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&published)?);
            Ok(())
        }
        ShellListingCommand::Inspect {
            bundle,
            trust_keys,
            reports,
            verifier_keys,
            verifications,
            gallery,
            max_age,
            json,
        } => {
            let inspection = inspect_files(
                &bundle,
                &Reader {
                    trust_keys: &trust_keys,
                    reports: &reports,
                    verifier_keys: &verifier_keys,
                    verifications: &verifications,
                    gallery: gallery.as_deref(),
                },
                now(),
                max_age,
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&inspection_json(&inspection))?
                );
            } else {
                print!("{}", render(&inspection));
            }
            Ok(())
        }
        ShellListingCommand::Attest {
            bundle,
            report,
            key_file,
            version,
            out,
            gallery,
        } => {
            let secret = id_store::store::load_or_create_keypair(&key_file).await?;
            let key = SigningKey::from_bytes(&secret.to_bytes());
            let attested = attest(&bundle, &report, &key, version, &out, gallery.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&attested)?);
            Ok(())
        }
    }
}

/// What the reader brings to `inspect`: its trust lists and the files it
/// fetched.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reader<'a> {
    /// Publisher keys the reader trusts.
    pub trust_keys: &'a [String],
    /// Conformance report files.
    pub reports: &'a [PathBuf],
    /// Verifier keys the reader trusts.
    pub verifier_keys: &'a [String],
    /// Signed verification bundle files.
    pub verifications: &'a [PathBuf],
    /// A gallery directory to observe now.
    pub gallery: Option<&'a Path>,
}

/// Sign a verification of the listing in `bundle` from the verifier's
/// own `report`, write it to `out`, and publish it into `gallery` when
/// one is named. Returns what was published, as printed.
///
/// # Errors
///
/// A file does not read, the bundle is not a listing, the report is not
/// one the listing cites or does not match it, or the gallery does not
/// open or refuses the bundle.
pub fn attest(
    bundle: &Path,
    report: &Path,
    key: &SigningKey,
    version: u64,
    out: &Path,
    gallery: Option<&Path>,
) -> Result<Value> {
    let bytes = std::fs::read(bundle).with_context(|| format!("reading {}", bundle.display()))?;
    let listing = read_listing(&bytes)
        .with_context(|| format!("{} is not a signed shell listing", bundle.display()))?;
    let report_bytes =
        std::fs::read(report).with_context(|| format!("reading {}", report.display()))?;
    let verification = ShellVerification::of_report(&listing.listing, &report_bytes)
        .with_context(|| format!("{} does not verify this listing", report.display()))?;
    let sealed = publish_verification(&verification, version, key)
        .context("signing the verification")?
        .to_bytes();
    std::fs::write(out, &sealed).with_context(|| format!("writing {}", out.display()))?;
    let signed = read_verification(&sealed).context("reading back the signed verification")?;
    let gallery_listed = match gallery {
        Some(dir) => {
            let mut gallery = open_gallery(dir)?;
            gallery
                .publish(&sealed)
                .with_context(|| format!("publishing into the gallery in {}", dir.display()))?;
            Some(gallery.lists(&signed.content_hash))
        }
        None => None,
    };
    Ok(json!({
        "verifier": signed.verifier,
        "listing": listing.content_hash,
        "report": signed.verification.report,
        "content_hash": signed.content_hash,
        "out": out.display().to_string(),
        "gallery": gallery.map(|dir| dir.display().to_string()),
        "gallery_lists": gallery_listed,
    }))
}

/// Sign the listing in `listing` as `version` with `key`, write the
/// bundle to `out`, and publish it into `gallery` when one is named.
/// Returns what was published, as printed.
///
/// # Errors
///
/// The listing does not read or breaks the profile, the bundle cannot be
/// written, or the gallery does not open or refuses the bundle.
pub fn publish(
    listing: &Path,
    key: &SigningKey,
    version: u64,
    out: &Path,
    gallery: Option<&Path>,
) -> Result<Value> {
    let bytes = std::fs::read(listing).with_context(|| format!("reading {}", listing.display()))?;
    let parsed = ShellListing::parse(&bytes)
        .with_context(|| format!("{} is not a shell listing", listing.display()))?;
    let bundle = publish_listing(&parsed, version, key)
        .context("signing the listing")?
        .to_bytes();
    std::fs::write(out, &bundle).with_context(|| format!("writing {}", out.display()))?;
    let signed = read_listing(&bundle).context("reading back the signed listing")?;
    let gallery_listed = match gallery {
        Some(dir) => {
            let mut gallery = open_gallery(dir)?;
            gallery
                .publish(&bundle)
                .with_context(|| format!("publishing into the gallery in {}", dir.display()))?;
            Some(gallery.lists(&signed.content_hash))
        }
        None => None,
    };
    Ok(json!({
        "publisher": signed.publisher,
        "name": signed.name,
        "version": signed.version,
        "content_hash": signed.content_hash,
        "out": out.display().to_string(),
        "gallery": gallery.map(|dir| dir.display().to_string()),
        "gallery_lists": gallery_listed,
    }))
}

/// The inspection `id shell-listing inspect` prints for these files at
/// `now`, together with the verified listing it rests on.
///
/// # Errors
///
/// A file does not read, the bundle does not verify or is not a
/// listing, a trust key is not 64 hex characters, or the gallery does
/// not open.
pub fn inspect_files(
    bundle: &Path,
    reader: &Reader<'_>,
    now: u64,
    max_age_secs: u64,
) -> Result<(SignedListing, ListingInspection)> {
    let bytes = std::fs::read(bundle).with_context(|| format!("reading {}", bundle.display()))?;
    let signed = read_listing(&bytes)
        .with_context(|| format!("{} is not a signed shell listing", bundle.display()))?;
    let trusted = trust_set("--trust-key", reader.trust_keys)?;
    let trusted_verifiers = trust_set("--verifier-key", reader.verifier_keys)?;
    let reports = reader
        .reports
        .iter()
        .map(|path| std::fs::read(path).with_context(|| format!("reading {}", path.display())))
        .collect::<Result<Vec<_>>>()?;
    let verifications = reader
        .verifications
        .iter()
        .map(|path| {
            let bytes =
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            read_verification(&bytes)
                .with_context(|| format!("{} is not a signed shell verification", path.display()))
        })
        .collect::<Result<Vec<SignedVerification>>>()?;
    let observation = match reader.gallery {
        Some(dir) => Some(RegistryObservation {
            registry: dir.display().to_string(),
            observed_at: now,
            listed: open_gallery(dir)?.lists(&signed.content_hash),
        }),
        None => None,
    };
    let contract = ShellContract::embedded().map_err(anyhow::Error::msg)?;
    let inspection = inspect(
        &signed,
        &InspectContext {
            contract,
            trusted_publishers: &trusted,
            reports: &reports,
            trusted_verifiers: &trusted_verifiers,
            verifications: &verifications,
            observation,
            now,
            max_age_secs,
        },
    );
    Ok((signed, inspection))
}

fn trust_set(flag: &str, keys: &[String]) -> Result<BTreeSet<String>> {
    keys.iter()
        .map(|key| {
            let key = key.trim().to_ascii_lowercase();
            if key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(key)
            } else {
                bail!("{flag} {key:?} is not 64 hex characters")
            }
        })
        .collect()
}

fn open_gallery(dir: &Path) -> Result<Gallery> {
    if !dir.is_dir() {
        bail!("{} is not a gallery directory", dir.display());
    }
    Gallery::open_dir(dir, AdmitAll)
        .with_context(|| format!("opening the gallery in {}", dir.display()))
}

const fn standing_name(standing: PublisherStanding) -> &'static str {
    match standing {
        PublisherStanding::Trusted => "trusted",
        PublisherStanding::Unknown => "unknown",
    }
}

const fn basis_name(basis: EvidenceBasis) -> &'static str {
    match basis {
        EvidenceBasis::SelfReported => "self-reported",
        EvidenceBasis::Reproduced => "reproduced",
    }
}

fn compatibility_json(compatibility: &Compatibility) -> Value {
    match compatibility {
        Compatibility::Matches => json!({ "state": "matches" }),
        Compatibility::Incompatible(reason) => {
            json!({ "state": "incompatible", "reason": reason })
        }
    }
}

fn evidence_json(evidence: &EvidenceStanding) -> Value {
    match evidence {
        EvidenceStanding::Passed(basis) => {
            json!({ "state": "passed", "basis": basis_name(*basis) })
        }
        EvidenceStanding::Missing(detail) => json!({ "state": "missing", "detail": detail }),
        EvidenceStanding::Corrupt(detail) => json!({ "state": "corrupt", "detail": detail }),
        EvidenceStanding::Mismatch(detail) => json!({ "state": "mismatch", "detail": detail }),
    }
}

fn freshness_json(freshness: Freshness) -> Value {
    match freshness {
        Freshness::Fresh { observed_at } => json!({ "state": "fresh", "observed_at": observed_at }),
        Freshness::Stale { observed_at } => json!({ "state": "stale", "observed_at": observed_at }),
        Freshness::Unobserved => json!({ "state": "unobserved" }),
    }
}

/// The JSON object `inspect --json` prints.
#[must_use]
pub fn inspection_json((signed, inspection): &(SignedListing, ListingInspection)) -> Value {
    let listing = &signed.listing;
    json!({
        "publisher": inspection.publisher,
        "standing": standing_name(inspection.standing),
        "name": signed.name,
        "version": signed.version,
        "content_hash": signed.content_hash,
        "artifact": {
            "name": listing.artifact.name,
            "version": listing.artifact.version,
            "digest": listing.artifact.digest,
        },
        "targets": listing.targets,
        "compatibility": compatibility_json(&inspection.compatibility),
        "evidence": evidence_json(&inspection.evidence),
        "freshness": freshness_json(inspection.freshness),
        "listed": inspection.listed,
        "registry": inspection.observed.as_ref().map(|(registry, _)| registry),
        "verified_by": inspection.verified_by,
        "shows_current_compatibility": inspection.shows_current_compatibility(),
    })
}

/// The text lines `inspect` prints.
#[must_use]
pub fn render((signed, inspection): &(SignedListing, ListingInspection)) -> String {
    let listing = &signed.listing;
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };
    line(format!(
        "listing: {} {} ({})",
        listing.artifact.name, listing.artifact.version, listing.artifact.digest
    ));
    line(format!(
        "publisher: {} ({})",
        inspection.publisher,
        standing_name(inspection.standing)
    ));
    line(format!("targets: {}", listing.targets.join(", ")));
    line(match &inspection.compatibility {
        Compatibility::Matches => "contract: matches this binary's contract".to_owned(),
        Compatibility::Incompatible(reason) => format!("contract: incompatible ({reason})"),
    });
    line(match &inspection.evidence {
        EvidenceStanding::Passed(EvidenceBasis::Reproduced) => format!(
            "evidence: passed (reproduced by {})",
            inspection
                .verified_by
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ),
        EvidenceStanding::Passed(basis) => {
            format!("evidence: passed ({})", basis_name(*basis))
        }
        EvidenceStanding::Missing(detail) => format!("evidence: missing ({detail})"),
        EvidenceStanding::Corrupt(detail) => format!("evidence: corrupt ({detail})"),
        EvidenceStanding::Mismatch(detail) => format!("evidence: mismatch ({detail})"),
    });
    let registry = inspection
        .observed
        .as_ref()
        .map_or("", |(registry, _)| registry.as_str());
    line(match (inspection.freshness, inspection.listed) {
        (Freshness::Unobserved, _) => "registry: not observed (a local file)".to_owned(),
        (Freshness::Fresh { .. }, Some(true)) => format!("registry: listed by {registry}"),
        (Freshness::Stale { .. }, Some(true)) => {
            format!("registry: listed by {registry}, observed too long ago")
        }
        (_, _) => format!("registry: not listed by {registry}"),
    });
    line(if inspection.shows_current_compatibility() {
        match inspection.evidence {
            EvidenceStanding::Passed(EvidenceBasis::Reproduced) => {
                "verdict: currently compatible, reproduced independently".to_owned()
            }
            _ => "verdict: currently compatible, on the publisher's own evidence".to_owned(),
        }
    } else {
        "verdict: not shown as currently compatible".to_owned()
    });
    out
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests;
