//! Grandfathering allowlist (§11.5, §13.8) and legacy decoy tag classifier.
//!
//! `mcpx/v0.1.0` is an annotated tag cut before `release-attestation:v1` existed
//! (tag object `b42e7290caf41b1687723d4c8bdc62e23c2a677e`, peeled commit
//! `c90fcbc779c09c14d0769a2a1b2061c37e514221`). It is grandfathered ONLY when
//! both tag name AND peeled commit SHA match verbatim. All non-conforming
//! historical series (`fleet-static-*`, `pm-console-android-v*`,
//! `id-launchpad-v*`, bare `vX.Y.Z`, `archive/*`, baselines) are ignored
//! forever (R-DOM-3).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use serde::{Deserialize, Serialize};

use crate::grammar::{Sha, parse_tag};

/// A commit-pinned grandfather entry for a conforming pre-attestation tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrandfatherEntry {
    pub tag: String,
    pub commit: String,
    pub reason: String,
}

/// Hard-coded fallback allowlist matching origin tags as of 2026-12-19.
pub fn default_grandfathered() -> Vec<GrandfatherEntry> {
    vec![GrandfatherEntry {
        tag: "mcpx/v0.1.0".to_string(),
        commit: "c90fcbc779c09c14d0769a2a1b2061c37e514221".to_string(),
        reason: "spec §11.5 / §13.8: annotated pre-attestation first release (#1881)".to_string(),
    }]
}

/// Check if `(tag_name, peeled_commit)` matches a commit-pinned grandfather entry.
pub fn is_grandfathered(
    entries: &[GrandfatherEntry],
    tag_name: &str,
    peeled_commit: &Sha,
) -> bool {
    entries
        .iter()
        .any(|e| e.tag == tag_name && e.commit == peeled_commit.as_str())
}

/// Classification of a raw git tag name from `refs/tags/<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyTagClass {
    /// Conforms to spec §4 `<unit>/v0.<minor>.<patch>...`.
    Conforming,
    /// `fleet-static-<sha>` legacy pin (ignored; §13.8).
    FleetStaticPin,
    /// `pm-console-android` / `pm-console-android-v<build>` (ignored; §13.8).
    PmConsoleAndroid,
    /// `id-launchpad-android` / `id-launchpad-v<ver>` (ignored; §13.8).
    IdLaunchpadLegacy,
    /// Bare `vX.Y.Z` or `vX.Y.Z-...` (ignored; R-DOM-3).
    BareVPrefix,
    /// `archive/...` historical tag (ignored).
    Archive,
    /// `*-baseline-*` marker tag (ignored).
    Baseline,
    /// Any other non-conforming tag (ignored; R-DOM-3).
    OtherIgnored,
}

/// Classify a tag name (with or without leading `refs/tags/`).
pub fn classify_tag_name(raw_name: &str) -> LegacyTagClass {
    let name = raw_name.strip_prefix("refs/tags/").unwrap_or(raw_name);
    if parse_tag(name).is_ok() {
        return LegacyTagClass::Conforming;
    }
    if name.starts_with("fleet-static-") {
        LegacyTagClass::FleetStaticPin
    } else if name == "pm-console-android" || name.starts_with("pm-console-android-v") {
        LegacyTagClass::PmConsoleAndroid
    } else if name == "id-launchpad-android" || name.starts_with("id-launchpad-v") {
        LegacyTagClass::IdLaunchpadLegacy
    } else if name.starts_with('v') && name.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        LegacyTagClass::BareVPrefix
    } else if name.starts_with("archive/") {
        LegacyTagClass::Archive
    } else if name.contains("-baseline-") {
        LegacyTagClass::Baseline
    } else {
        LegacyTagClass::OtherIgnored
    }
}

/// Parse lines of `git ls-remote --tags` output into `(tag_name, oid, is_peeled)`.
pub fn parse_ls_remote_lines(output: &str) -> Vec<(String, String, bool)> {
    let mut rows = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(oid), Some(refname)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(name_raw) = refname.strip_prefix("refs/tags/") else {
            continue;
        };
        if let Some(base) = name_raw.strip_suffix("^{}") {
            rows.push((base.to_string(), oid.to_string(), true));
        } else {
            rows.push((name_raw.to_string(), oid.to_string(), false));
        }
    }
    rows
}
