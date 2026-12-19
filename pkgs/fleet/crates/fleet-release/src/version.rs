//! Version core, prerelease, build metadata, total same-line ordering (§8),
//! and type-level cross-line incomparability (R-DOM-1, R-ORD-1, R-ORD-3).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::cmp::Ordering;
use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::grammar::{
    Sha, Slug, TagParseError, UnitName, UtcStamp, format_build_meta, format_tag, format_version,
    parse_core, parse_tag, parse_version,
};

/// Clean version core `0.<minor>.<patch>`.
///
/// MAJOR is intentionally NOT a field: R-DOM-1 holds by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Core {
    pub minor: u64,
    pub patch: u64,
}

impl Core {
    /// First version on any line (spec §5.1, §11.3, §13.1).
    pub const FIRST: Self = Self { minor: 1, patch: 0 };

    pub const fn new(minor: u64, patch: u64) -> Self {
        Self { minor, patch }
    }

    /// `bumpMinor(0.Y.Z) = 0.(Y+1).0`, checked against `u64::MAX`.
    pub fn bump_minor(self) -> Option<Self> {
        Some(Self {
            minor: self.minor.checked_add(1)?,
            patch: 0,
        })
    }

    /// `bumpPatch(0.Y.Z) = 0.Y.(Z+1)`, checked against `u64::MAX`.
    pub fn bump_patch(self) -> Option<Self> {
        Some(Self {
            minor: self.minor,
            patch: self.patch.checked_add(1)?,
        })
    }

    pub fn bare_string(self) -> String {
        format!("0.{}.{}", self.minor, self.patch)
    }
}

impl fmt::Display for Core {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0.{}.{}", self.minor, self.patch)
    }
}

impl FromStr for Core {
    type Err = TagParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_core(s)
    }
}

/// Strictly positive prerelease build counter (`>= 1` when minted, §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Counter(NonZeroU64);

impl Counter {
    pub const ONE: Self = match NonZeroU64::new(1) {
        Some(v) => Self(v),
        None => unreachable!(),
    };

    pub const fn new(n: u64) -> Option<Self> {
        match NonZeroU64::new(n) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    pub fn checked_next(self) -> Option<Self> {
        self.0.get().checked_add(1).and_then(Self::new)
    }
}

impl fmt::Display for Counter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.get())
    }
}

/// Canonical §7.3 build metadata.
///
/// Build metadata is identity, NEVER precedence (R-META-1, R-ORD-3).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BuildMeta {
    pub branch: Slug,
    pub sha: Sha,
    pub actor: Slug,
    pub datetime: UtcStamp,
    pub run: Option<(u64, u32)>,
    pub dirty: bool,
}

impl fmt::Display for BuildMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_build_meta(self))
    }
}

/// Prerelease suffix `-dev.<counter>+<build-meta>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PreRelease {
    pub counter: Counter,
    pub meta: BuildMeta,
}

/// A version on one line: clean or prerelease.
///
/// Ordering compares ONLY `(core, is_clean, counter)` — build metadata never
/// participates in precedence (R-ORD-1, R-ORD-3, R-META-1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Version {
    Clean(Core),
    Pre { core: Core, pre: PreRelease },
}

impl Version {
    pub fn core(&self) -> Core {
        match self {
            Self::Clean(c) | Self::Pre { core: c, .. } => *c,
        }
    }

    pub fn is_clean(&self) -> bool {
        matches!(self, Self::Clean(_))
    }

    pub fn is_prerelease(&self) -> bool {
        matches!(self, Self::Pre { .. })
    }

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Clean(_) => false,
            Self::Pre { pre, .. } => pre.meta.dirty,
        }
    }

    pub fn counter(&self) -> Option<Counter> {
        match self {
            Self::Clean(_) => None,
            Self::Pre { pre, .. } => Some(pre.counter),
        }
    }

    pub fn meta(&self) -> Option<&BuildMeta> {
        match self {
            Self::Clean(_) => None,
            Self::Pre { pre, .. } => Some(&pre.meta),
        }
    }

    /// SemVer 2.0.0 precedence restricted to one line:
    /// `0.Y.Z < 0.Y.(Z+1)-dev.1 < 0.Y.(Z+1)-dev.2 < 0.Y.(Z+1)-dev.10 < 0.Y.(Z+1)`.
    /// Build metadata is never compared.
    pub fn cmp_precedence(&self, other: &Self) -> Ordering {
        match self.core().cmp(&other.core()) {
            Ordering::Equal => match (self, other) {
                (Self::Clean(_), Self::Clean(_)) => Ordering::Equal,
                (Self::Clean(_), Self::Pre { .. }) => Ordering::Greater,
                (Self::Pre { .. }, Self::Clean(_)) => Ordering::Less,
                (Self::Pre { pre: a, .. }, Self::Pre { pre: b, .. }) => {
                    a.counter.cmp(&b.counter)
                }
            },
            ord => ord,
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        // Primary order is SemVer precedence (metadata ignored).
        // No tie-breaker on metadata so BTreeMap/comparisons strictly obey R-ORD-3.
        self.cmp_precedence(other)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_version(self))
    }
}

impl FromStr for Version {
    type Err = TagParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_version(s)
    }
}

/// Wrapper implementing `Ord` with canonical precedence + deterministic metadata
/// tie-breaking for storage in `BTreeSet` when two prereleases share `(core, counter)`
/// on different commits/branches.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VersionKey {
    pub version: Version,
    tie_break: String,
}

impl VersionKey {
    pub fn new(version: Version) -> Self {
        let tie_break = match &version {
            Version::Clean(_) => String::new(),
            Version::Pre { pre, .. } => format_build_meta(&pre.meta),
        };
        Self { version, tie_break }
    }
}

impl PartialOrd for VersionKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for VersionKey {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.version.cmp_precedence(&other.version) {
            Ordering::Equal => self.tie_break.cmp(&other.tie_break),
            ord => ord,
        }
    }
}

/// A parsed release tag `<unit>/v<version>`.
///
/// Intentionally does NOT implement `Ord` across units (R-ORD-1): use [`Line::compare`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tag {
    pub unit: UnitName,
    pub version: Version,
}

impl Tag {
    pub fn parse(raw: &str) -> Result<Self, TagParseError> {
        parse_tag(raw)
    }

    pub fn is_clean(&self) -> bool {
        self.version.is_clean()
    }

    pub fn clean_core(&self) -> Option<Core> {
        match self.version {
            Version::Clean(c) => Some(c),
            Version::Pre { .. } => None,
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_tag(self))
    }
}

impl FromStr for Tag {
    type Err = TagParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_tag(s)
    }
}

/// Line handle scoping comparisons to one unit (R-ORD-1).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Line {
    pub unit: UnitName,
}

impl Line {
    pub fn new(unit: UnitName) -> Self {
        Self { unit }
    }

    /// Compare two tags ONLY if both belong to this line.
    /// Returns `None` if either tag belongs to a different line (R-ORD-1).
    pub fn compare(&self, a: &Tag, b: &Tag) -> Option<Ordering> {
        if a.unit != self.unit || b.unit != self.unit {
            return None;
        }
        Some(a.version.cmp_precedence(&b.version))
    }
}
