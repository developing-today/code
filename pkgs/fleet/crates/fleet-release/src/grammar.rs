//! Tag grammar (§4), identifiers, slugs (§7.3.1), build metadata (§7.3),
//! and canonical parse/format enforcement (R-META-1, R-TAG-1, R-DOM-1).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::version::{BuildMeta, Core, Counter, PreRelease, Tag, Version};

/// Errors produced when parsing tag strings or grammar atoms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagParseError {
    Empty,
    MissingUnitSlashV,
    InvalidUnitName(String),
    EmptyVersion,
    MajorNotZero(String),
    InvalidCore(String),
    LeadingZero(String),
    InvalidPrerelease(String),
    ZeroCounter,
    InvalidBuildMeta(String),
    DuplicateMetaField(&'static str),
    OutOfOrderMetaField(&'static str),
    MissingMetaField(&'static str),
    EmptySlug,
    InvalidSha(String),
    InvalidDigest(String),
    InvalidTimestamp(String),
    Uppercase,
    Whitespace,
    MultiplePlus,
}

impl fmt::Display for TagParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty tag"),
            Self::MissingUnitSlashV => write!(f, "tag must match <unit>/v<version>"),
            Self::InvalidUnitName(s) => write!(f, "invalid unit name '{s}'"),
            Self::EmptyVersion => write!(f, "empty version"),
            Self::MajorNotZero(s) => write!(f, "major version must be 0, got '{s}'"),
            Self::InvalidCore(s) => write!(f, "invalid version core '{s}'"),
            Self::LeadingZero(s) => write!(f, "leading zero in numeric segment '{s}'"),
            Self::InvalidPrerelease(s) => write!(f, "invalid prerelease segment '{s}'"),
            Self::ZeroCounter => write!(f, "prerelease counter must be >= 1"),
            Self::InvalidBuildMeta(s) => write!(f, "invalid build metadata '{s}'"),
            Self::DuplicateMetaField(k) => write!(f, "duplicate build metadata field '{k}'"),
            Self::OutOfOrderMetaField(k) => write!(f, "out-of-order build metadata field '{k}'"),
            Self::MissingMetaField(k) => write!(f, "missing mandatory build metadata field '{k}'"),
            Self::EmptySlug => write!(f, "slug is empty after normalization"),
            Self::InvalidSha(s) => write!(f, "invalid commit sha '{s}'"),
            Self::InvalidDigest(s) => write!(f, "invalid sha256 digest '{s}'"),
            Self::InvalidTimestamp(s) => write!(f, "invalid UTC timestamp '{s}'"),
            Self::Uppercase => write!(f, "uppercase characters are not permitted"),
            Self::Whitespace => write!(f, "whitespace is not permitted"),
            Self::MultiplePlus => write!(f, "multiple '+' build-metadata separators"),
        }
    }
}

impl std::error::Error for TagParseError {}

/// A validated unit name: `[a-z0-9-]+`, non-empty, no leading/trailing `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UnitName(String);

impl UnitName {
    pub const REPO_STR: &'static str = "repo";

    pub fn repo() -> Self {
        Self(Self::REPO_STR.to_string())
    }

    pub fn is_repo(&self) -> bool {
        self.0 == Self::REPO_STR
    }

    pub fn new(raw: &str) -> Result<Self, TagParseError> {
        if raw.is_empty()
            || raw.starts_with('-')
            || raw.ends_with('-')
            || !raw
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(TagParseError::InvalidUnitName(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UnitName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for UnitName {
    type Err = TagParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

/// Maximum slug length per spec §7.3.1.
pub const SLUG_MAX_LEN: usize = 39;

/// Normalized slug per spec §7.3.1:
/// lowercase; maximal runs outside `[a-z0-9-]` -> single `-`; strip edge `-`;
/// truncate to 39 chars and re-strip trailing `-`; non-empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Slug(String);

impl Slug {
    pub fn from_raw(input: &str) -> Result<Self, TagParseError> {
        let s = slugify(input)?;
        Ok(Self(s))
    }

    pub fn parse_strict(s: &str) -> Result<Self, TagParseError> {
        if s.is_empty() {
            return Err(TagParseError::EmptySlug);
        }
        if s.len() > SLUG_MAX_LEN {
            return Err(TagParseError::InvalidBuildMeta(format!(
                "slug '{s}' exceeds {SLUG_MAX_LEN} chars"
            )));
        }
        if s.starts_with('-') || s.ends_with('-') {
            return Err(TagParseError::InvalidBuildMeta(format!(
                "slug '{s}' has leading or trailing '-'"
            )));
        }
        if !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(TagParseError::InvalidBuildMeta(format!(
                "slug '{s}' contains invalid characters"
            )));
        }
        Ok(Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Normalize an input string according to spec §7.3.1.
/// Returns `Err(TagParseError::EmptySlug)` if the result would be empty.
pub fn slugify(input: &str) -> Result<String, TagParseError> {
    let mut out = String::new();
    let mut last_was_dash = false;
    for ch in input.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            last_was_dash = false;
        } else if lower == '-' {
            if !out.is_empty() && !last_was_dash {
                out.push('-');
                last_was_dash = true;
            }
        } else if !out.is_empty() && !last_was_dash {
            out.push('-');
            last_was_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > SLUG_MAX_LEN {
        out.truncate(SLUG_MAX_LEN);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        return Err(TagParseError::EmptySlug);
    }
    Ok(out)
}

/// Commit SHA (lowercase hex). Minted tags require 40 hex chars; parsers accept 7..=40.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sha(String);

impl Sha {
    pub fn full(raw: &str) -> Result<Self, TagParseError> {
        if raw.len() != 40
            || !raw
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(TagParseError::InvalidSha(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn abbrev_or_full(raw: &str) -> Result<Self, TagParseError> {
        if !(7..=40).contains(&raw.len())
            || !raw
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(TagParseError::InvalidSha(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn is_full(&self) -> bool {
        self.0.len() == 40
    }

    pub fn short(&self, len: usize) -> &str {
        let end = len.min(self.0.len());
        &self.0[..end]
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Content digest in canonical `sha256:<64 lowercase hex>` form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Digest(String);

impl Digest {
    pub fn parse(raw: &str) -> Result<Self, TagParseError> {
        let hex = raw
            .strip_prefix("sha256:")
            .ok_or_else(|| TagParseError::InvalidDigest(raw.to_string()))?;
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(TagParseError::InvalidDigest(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn from_hex(hex: &str) -> Result<Self, TagParseError> {
        Self::parse(&format!("sha256:{hex}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn hex(&self) -> &str {
        &self.0["sha256:".len()..]
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Compact UTC timestamp `YYYYMMDDTHHMMSSZ` (spec §7.3 field 4).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UtcStamp(String);

impl UtcStamp {
    pub fn parse_compact(raw: &str) -> Result<Self, TagParseError> {
        let b = raw.as_bytes();
        if b.len() != 16 || b[8] != b'T' || b[15] != b'Z' {
            return Err(TagParseError::InvalidTimestamp(raw.to_string()));
        }
        for &i in &[0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14] {
            if !b[i].is_ascii_digit() {
                return Err(TagParseError::InvalidTimestamp(raw.to_string()));
            }
        }
        let month: u32 = raw[4..6].parse().unwrap_or(0);
        let day: u32 = raw[6..8].parse().unwrap_or(0);
        let hour: u32 = raw[9..11].parse().unwrap_or(99);
        let min: u32 = raw[11..13].parse().unwrap_or(99);
        let sec: u32 = raw[13..15].parse().unwrap_or(99);
        if !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
            || hour > 23
            || min > 59
            || sec > 59
        {
            return Err(TagParseError::InvalidTimestamp(raw.to_string()));
        }
        Ok(Self(raw.to_string()))
    }

    pub fn from_rfc3339(raw: &str) -> Result<Self, TagParseError> {
        // Expect `YYYY-MM-DDTHH:MM:SSZ`
        let b = raw.as_bytes();
        if b.len() != 20
            || b[4] != b'-'
            || b[7] != b'-'
            || b[10] != b'T'
            || b[13] != b':'
            || b[16] != b':'
            || b[19] != b'Z'
        {
            return Err(TagParseError::InvalidTimestamp(raw.to_string()));
        }
        let compact = format!(
            "{}{}{}T{}{}{}Z",
            &raw[0..4],
            &raw[5..7],
            &raw[8..10],
            &raw[11..13],
            &raw[14..16],
            &raw[17..19]
        );
        Self::parse_compact(&compact)
    }

    pub fn from_unix_seconds(secs: u64) -> Self {
        let days = secs / 86_400;
        let sod = secs % 86_400;
        let hour = sod / 3_600;
        let min = (sod % 3_600) / 60;
        let sec = sod % 60;
        // Howard Hinnant's civil_from_days algorithm.
        let z = days as i64 + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        Self(format!("{y:04}{m:02}{d:02}T{hour:02}{min:02}{sec:02}Z"))
    }

    pub fn to_rfc3339(&self) -> String {
        let s = &self.0;
        format!(
            "{}-{}-{}T{}:{}:{}Z",
            &s[0..4],
            &s[4..6],
            &s[6..8],
            &s[9..11],
            &s[11..13],
            &s[13..15]
        )
    }

    pub fn to_year_month(&self) -> String {
        let s = &self.0;
        format!("{}-{}", &s[0..4], &s[4..6])
    }

    /// Approximate unix seconds (exact for UTC calendar timestamps since 1970-01-01).
    pub fn to_unix_seconds(&self) -> u64 {
        let s = &self.0;
        let y: i64 = s[0..4].parse().unwrap_or(1970);
        let m: u64 = s[4..6].parse().unwrap_or(1);
        let d: u64 = s[6..8].parse().unwrap_or(1);
        let hour: u64 = s[9..11].parse().unwrap_or(0);
        let min: u64 = s[11..13].parse().unwrap_or(0);
        let sec: u64 = s[13..15].parse().unwrap_or(0);
        // Howard Hinnant's days_from_civil algorithm.
        let y_adj = if m <= 2 { y - 1 } else { y };
        let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
        let yoe = (y_adj - era * 400) as u64;
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe as i64 - 719_468;
        let days_u = if days < 0 { 0 } else { days as u64 };
        days_u * 86_400 + hour * 3_600 + min * 60 + sec
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UtcStamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Parse a non-negative integer with NO leading zeros (EBNF `nat`).
pub fn parse_nat(s: &str) -> Result<u64, TagParseError> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TagParseError::InvalidCore(s.to_string()));
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err(TagParseError::LeadingZero(s.to_string()));
    }
    s.parse::<u64>()
        .map_err(|_| TagParseError::InvalidCore(s.to_string()))
}

/// Parse a clean version core `0.<minor>.<patch>` (no `v`, no unit prefix).
pub fn parse_core(s: &str) -> Result<Core, TagParseError> {
    if s.is_empty() {
        return Err(TagParseError::EmptyVersion);
    }
    if s.chars().any(char::is_whitespace) {
        return Err(TagParseError::Whitespace);
    }
    if s.contains('+') {
        return Err(TagParseError::InvalidCore(s.to_string()));
    }
    let mut parts = s.split('.');
    let major_str = parts
        .next()
        .ok_or_else(|| TagParseError::InvalidCore(s.to_string()))?;
    let minor_str = parts
        .next()
        .ok_or_else(|| TagParseError::InvalidCore(s.to_string()))?;
    let patch_str = parts
        .next()
        .ok_or_else(|| TagParseError::InvalidCore(s.to_string()))?;
    if parts.next().is_some() {
        return Err(TagParseError::InvalidCore(s.to_string()));
    }
    let major = parse_nat(major_str)?;
    if major != 0 {
        return Err(TagParseError::MajorNotZero(major_str.to_string()));
    }
    let minor = parse_nat(minor_str)?;
    let patch = parse_nat(patch_str)?;
    Ok(Core { minor, patch })
}

/// Parse canonical §7.3 build metadata (without leading `+`):
/// `<branchslug>.g<sha>.<actor>.dt<datetime>[.run<runid>.a<attempt>][.dirty]`
///
/// Positional parsing ensures slugs named `dirty`, `dt...`, `g...`, or `run...`
/// are accepted unambiguously while out-of-order, duplicated, or missing fields
/// are rejected (R-META-1).
pub fn parse_build_meta(meta: &str) -> Result<BuildMeta, TagParseError> {
    if meta.is_empty() {
        return Err(TagParseError::InvalidBuildMeta(
            "empty metadata".to_string(),
        ));
    }
    if meta.contains('+') {
        return Err(TagParseError::MultiplePlus);
    }
    if meta.chars().any(char::is_whitespace) {
        return Err(TagParseError::Whitespace);
    }
    if meta
        .bytes()
        .any(|b| b.is_ascii_uppercase() && b != b'T' && b != b'Z')
    {
        return Err(TagParseError::Uppercase);
    }
    let fields: Vec<&str> = meta.split('.').collect();
    if fields.len() < 4 {
        let missing = match fields.len() {
            0 => "branchslug",
            1 => "g<sha>",
            2 => "actor",
            _ => "dt<datetime>",
        };
        return Err(TagParseError::MissingMetaField(missing));
    }
    // Field 1: branchslug
    let branch = Slug::parse_strict(fields[0])?;

    // Field 2: g<sha> (7..=40 lowercase hex)
    let sha_str = fields[1].strip_prefix('g').ok_or_else(|| {
        TagParseError::InvalidBuildMeta(format!("expected g<sha>, got '{}'", fields[1]))
    })?;
    let sha = Sha::abbrev_or_full(sha_str)?;

    // Field 3: actor slug
    let actor = Slug::parse_strict(fields[2])?;

    // Field 4: dt<YYYYMMDDTHHMMSSZ>
    let dt_str = fields[3].strip_prefix("dt").ok_or_else(|| {
        TagParseError::InvalidBuildMeta(format!("expected dt<timestamp>, got '{}'", fields[3]))
    })?;
    let datetime = UtcStamp::parse_compact(dt_str)?;

    let mut idx = 4;
    let mut run: Option<(u64, u32)> = None;
    let mut dirty = false;

    if idx < fields.len() && fields[idx].starts_with("run") {
        let run_digits = &fields[idx][3..];
        let run_id = parse_nat(run_digits)?;
        idx += 1;
        if idx >= fields.len() {
            return Err(TagParseError::MissingMetaField("a<attempt>"));
        }
        let att_digits = fields[idx]
            .strip_prefix('a')
            .ok_or_else(|| TagParseError::OutOfOrderMetaField("a<attempt>"))?;
        let att_u64 = parse_nat(att_digits)?;
        let attempt = u32::try_from(att_u64).map_err(|_| {
            TagParseError::InvalidBuildMeta(format!("attempt out of range: '{att_u64}'"))
        })?;
        if attempt == 0 {
            return Err(TagParseError::InvalidBuildMeta(
                "run attempt must be >= 1".to_string(),
            ));
        }
        run = Some((run_id, attempt));
        idx += 1;
    } else if idx < fields.len()
        && fields[idx].starts_with('a')
        && fields[idx].len() > 1
        && fields[idx][1..].bytes().all(|b| b.is_ascii_digit())
    {
        return Err(TagParseError::MissingMetaField("run<runid>"));
    }

    if idx < fields.len() && fields[idx] == "dirty" {
        dirty = true;
        idx += 1;
    }

    if idx < fields.len() {
        let extra = fields[idx];
        if extra == "dirty" {
            return Err(TagParseError::DuplicateMetaField("dirty"));
        }
        if extra.starts_with("run") {
            return Err(TagParseError::OutOfOrderMetaField("run<runid>"));
        }
        if extra.starts_with("dt") {
            return Err(TagParseError::DuplicateMetaField("dt<datetime>"));
        }
        if extra.starts_with('g') && extra.len() >= 8 {
            return Err(TagParseError::DuplicateMetaField("g<sha>"));
        }
        return Err(TagParseError::InvalidBuildMeta(format!(
            "unexpected metadata field '{extra}'"
        )));
    }

    Ok(BuildMeta {
        branch,
        sha,
        actor,
        datetime,
        run,
        dirty,
    })
}

/// Format canonical §7.3 build metadata (without leading `+`).
pub fn format_build_meta(meta: &BuildMeta) -> String {
    let mut parts = vec![
        meta.branch.as_str().to_string(),
        format!("g{}", meta.sha.as_str()),
        meta.actor.as_str().to_string(),
        format!("dt{}", meta.datetime.as_str()),
    ];
    if let Some((run_id, attempt)) = meta.run {
        parts.push(format!("run{run_id}"));
        parts.push(format!("a{attempt}"));
    }
    if meta.dirty {
        parts.push("dirty".to_string());
    }
    parts.join(".")
}

/// Parse a bare version string (no `<unit>/v` prefix):
/// either `0.<minor>.<patch>` or `0.<minor>.<patch>-dev.<counter>+<build-meta>`.
///
/// Prerelease tags minted under §4/§7 require build metadata in canonical §7.3 order.
pub fn parse_version(raw: &str) -> Result<Version, TagParseError> {
    if raw.is_empty() {
        return Err(TagParseError::EmptyVersion);
    }
    if raw.chars().any(char::is_whitespace) {
        return Err(TagParseError::Whitespace);
    }
    let (without_meta, meta_opt) = match raw.split_once('+') {
        Some((left, right)) => {
            if right.contains('+') {
                return Err(TagParseError::MultiplePlus);
            }
            (left, Some(right))
        }
        None => (raw, None),
    };
    let (core_str, pre_opt) = match without_meta.split_once('-') {
        Some((left, right)) => (left, Some(right)),
        None => (without_meta, None),
    };
    let core = parse_core(core_str)?;
    match (pre_opt, meta_opt) {
        (None, None) => Ok(Version::Clean(core)),
        (None, Some(_)) => Err(TagParseError::InvalidBuildMeta(
            "clean version must not carry build metadata".to_string(),
        )),
        (Some(pre_str), Some(meta_str)) => {
            let counter_str = pre_str
                .strip_prefix("dev.")
                .ok_or_else(|| TagParseError::InvalidPrerelease(pre_str.to_string()))?;
            let counter_val = parse_nat(counter_str)?;
            let counter = Counter::new(counter_val).ok_or(TagParseError::ZeroCounter)?;
            let meta = parse_build_meta(meta_str)?;
            Ok(Version::Pre {
                core,
                pre: PreRelease { counter, meta },
            })
        }
        (Some(pre_str), None) => Err(TagParseError::InvalidPrerelease(format!(
            "missing +build-meta after '-{pre_str}'"
        ))),
    }
}

/// Format a version (without `<unit>/v` prefix).
pub fn format_version(v: &Version) -> String {
    match v {
        Version::Clean(c) => format!("0.{}.{}", c.minor, c.patch),
        Version::Pre { core, pre } => format!(
            "0.{}.{}-dev.{}+{}",
            core.minor,
            core.patch,
            pre.counter.get(),
            format_build_meta(&pre.meta)
        ),
    }
}

/// Parse a full release tag string `<unit>/v<version>` per spec §4.
pub fn parse_tag(raw: &str) -> Result<Tag, TagParseError> {
    if raw.is_empty() {
        return Err(TagParseError::Empty);
    }
    if raw.chars().any(char::is_whitespace) {
        return Err(TagParseError::Whitespace);
    }
    let (unit_str, ver_str) = raw
        .split_once("/v")
        .ok_or(TagParseError::MissingUnitSlashV)?;
    let unit = UnitName::new(unit_str)?;
    let version = parse_version(ver_str)?;
    Ok(Tag { unit, version })
}

/// Format a full release tag string `<unit>/v<version>`.
pub fn format_tag(tag: &Tag) -> String {
    format!("{}/v{}", tag.unit.as_str(), format_version(&tag.version))
}

/// Predicate for R-TAG-1: true iff `raw` parses as a clean tag `<unit>/v0.<minor>.<patch>`.
pub fn is_clean_tag(raw: &str) -> bool {
    matches!(parse_tag(raw), Ok(t) if t.is_clean())
}

/// Predicate for a bare semver string `0.<minor>.<patch>` (version files, R-DOM-2).
pub fn is_bare_clean_version(raw: &str) -> bool {
    parse_core(raw).is_ok()
}
