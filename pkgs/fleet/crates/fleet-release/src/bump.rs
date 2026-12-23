//! Bump functions (§5), change-class precedence (R-BUMP-3), deploy kinds
//! (R-KIND-1), exactly-next validation (R-BUMP-5), and version-file mirror
//! planning (R-DOM-2, R-BUMP-7).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::grammar::{Slug, UnitName};
use crate::plan::Refusal;
use crate::version::Core;

/// Change classification of one unit since its last clean tag (§5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeClass {
    Fix,
    Feature,
}

impl ChangeClass {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "fix" => Some(Self::Fix),
            "feature" => Some(Self::Feature),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fix => "fix",
            Self::Feature => "feature",
        }
    }
}

impl fmt::Display for ChangeClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Sources for R-BUMP-3 change-class precedence:
/// 1. explicit declaration
/// 2. merged change metadata (PR labels / commit trailers); any `Feature` => `Feature`
/// 3. default `Fix`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassEvidence {
    pub explicit: Option<ChangeClass>,
    pub merged: Vec<ChangeClass>,
}

/// Resolve the unit's change class per R-BUMP-3 (§13.3).
pub fn resolve_class(ev: &ClassEvidence) -> ChangeClass {
    if let Some(explicit) = ev.explicit {
        return explicit;
    }
    if ev.merged.iter().any(|c| *c == ChangeClass::Feature) {
        return ChangeClass::Feature;
    }
    ChangeClass::Fix
}

/// Parse `Release-Class:` and `Release-Class-<unit>:` commit trailers.
pub fn parse_class_trailers(commit_messages: &[String], unit: &UnitName) -> Vec<ChangeClass> {
    let unit_key = format!("release-class-{}:", unit.as_str());
    let mut out = Vec::new();
    for msg in commit_messages {
        for line in msg.lines() {
            let trimmed = line.trim();
            let lower = trimmed.to_ascii_lowercase();
            let value = if let Some(rest) = lower.strip_prefix(&unit_key) {
                Some(rest.trim())
            } else if let Some(rest) = lower.strip_prefix("release-class:") {
                Some(rest.trim())
            } else {
                None
            };
            if let Some(v) = value
                && let Some(class) = ChangeClass::parse(v)
            {
                out.push(class);
            }
        }
    }
    out
}

/// Compute `next(u, class)` per §5.1 / §11.3:
/// - `None` (⊥) -> `0.1.0` regardless of class
/// - `Some(c)` + `Feature` -> `0.(minor+1).0`
/// - `Some(c)` + `Fix` -> `0.minor.(patch+1)`
pub fn next_version(
    last_clean: Option<Core>,
    class: ChangeClass,
    unit: &UnitName,
) -> Result<Core, Refusal> {
    match last_clean {
        None => Ok(Core::FIRST),
        Some(core) => match class {
            ChangeClass::Feature => core.bump_minor(),
            ChangeClass::Fix => core.bump_patch(),
        }
        .ok_or_else(|| Refusal::VersionOverflow {
            unit: unit.to_string(),
        }),
    }
}

/// Validate that a requested core equals `next(u, class)` (R-BUMP-5).
pub fn check_exactly_next(
    unit: &UnitName,
    last_clean: Option<Core>,
    class: ChangeClass,
    requested: Core,
) -> Result<(), Refusal> {
    let expected = next_version(last_clean, class, unit)?;
    if requested != expected {
        return Err(Refusal::NotExactlyNext {
            unit: unit.to_string(),
            requested: Some(requested.to_string()),
            expected: expected.to_string(),
        });
    }
    Ok(())
}

/// Deploy ref classification.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RefKind {
    Main,
    Other(Slug),
}

impl RefKind {
    pub fn from_branch_name(name: &str) -> Result<Self, Refusal> {
        if name == "main" || name == "refs/heads/main" {
            return Ok(Self::Main);
        }
        let short = name.strip_prefix("refs/heads/").unwrap_or(name);
        let slug = Slug::from_raw(short).map_err(|_| Refusal::EmptySlug {
            input: name.to_string(),
        })?;
        if slug.as_str() == "main" {
            Ok(Self::Main)
        } else {
            Ok(Self::Other(slug))
        }
    }

    pub fn is_main(&self) -> bool {
        matches!(self, Self::Main)
    }

    pub fn slug(&self) -> Slug {
        match self {
            Self::Main => Slug::parse_strict("main").expect("main is a valid slug"),
            Self::Other(s) => s.clone(),
        }
    }
}

/// Deploy kind (§6.1). `Hotfix` is not a distinct algebra kind (§13.4):
/// it maps to `Standard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeployKind {
    Full,
    Standard,
    Feature,
    UnitRelease,
}

impl DeployKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "full" => Some(Self::Full),
            "standard" | "hotfix" => Some(Self::Standard),
            "feature" => Some(Self::Feature),
            "unit-release" => Some(Self::UnitRelease),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Standard => "standard",
            Self::Feature => "feature",
            Self::UnitRelease => "unit-release",
        }
    }
}

impl fmt::Display for DeployKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Enrolled unit set and built-in exclusions (§6.1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrollment {
    pub enrolled: BTreeSet<UnitName>,
    pub builtin_exclusions: BTreeSet<UnitName>,
    /// Frozen lines (renamed legacy units, §11.4).
    pub frozen: BTreeSet<UnitName>,
    /// Optional unit -> version file path (for D2 mirror planning).
    pub version_files: std::collections::BTreeMap<UnitName, String>,
}

impl Enrollment {
    pub fn new(enrolled: BTreeSet<UnitName>) -> Self {
        Self {
            enrolled,
            ..Self::default()
        }
    }

    pub fn full_target_set(&self) -> BTreeSet<UnitName> {
        self.enrolled
            .difference(&self.builtin_exclusions)
            .cloned()
            .collect()
    }

    pub fn is_enrolled(&self, unit: &UnitName) -> bool {
        self.enrolled.contains(unit)
    }

    pub fn is_frozen(&self, unit: &UnitName) -> bool {
        self.frozen.contains(unit)
    }
}

/// Derive the deploy kind from `(ref, targets, enrollment)` per R-KIND-1.
/// A contradicting explicit `declared` kind refuses (`Refusal::KindMismatch`).
pub fn derive_kind(
    ref_kind: &RefKind,
    targets: &BTreeSet<UnitName>,
    enrollment: &Enrollment,
    declared: Option<DeployKind>,
) -> Result<DeployKind, Refusal> {
    let derived = match ref_kind {
        RefKind::Other(_) => DeployKind::Feature,
        RefKind::Main => {
            let full = enrollment.full_target_set();
            if !full.is_empty() && targets == &full {
                DeployKind::Full
            } else if targets.len() == 1 && declared == Some(DeployKind::UnitRelease) {
                DeployKind::UnitRelease
            } else {
                DeployKind::Standard
            }
        }
    };
    if let Some(decl) = declared {
        // unit-release is algebraically a 1-unit standard deploy (§6.1, §11.2).
        let compatible = decl == derived
            || (decl == DeployKind::Standard && derived == DeployKind::UnitRelease)
            || (decl == DeployKind::UnitRelease
                && derived == DeployKind::Standard
                && targets.len() == 1);
        if !compatible {
            return Err(Refusal::KindMismatch {
                declared: decl.to_string(),
                derived: derived.to_string(),
            });
        }
    }
    Ok(derived)
}

/// Compute the repo clean version bump per R-BUMP-1 (§13.1):
/// - `last_clean == None` (⊥) -> `0.1.0` regardless of kind
/// - `Full` -> `bumpMinor`
/// - `Standard | UnitRelease` -> `bumpPatch`
/// - `Feature` -> error (feature deploys never mint clean repo tags, R-BUMP-2)
pub fn repo_bump(last_clean_repo: Option<Core>, kind: DeployKind) -> Result<Core, Refusal> {
    match kind {
        DeployKind::Feature => Err(Refusal::KindMismatch {
            declared: kind.to_string(),
            derived: "main-only".to_string(),
        }),
        DeployKind::Full => match last_clean_repo {
            None => Ok(Core::FIRST),
            Some(c) => c.bump_minor().ok_or_else(|| Refusal::VersionOverflow {
                unit: UnitName::REPO_STR.to_string(),
            }),
        },
        DeployKind::Standard | DeployKind::UnitRelease => match last_clean_repo {
            None => Ok(Core::FIRST),
            Some(c) => c.bump_patch().ok_or_else(|| Refusal::VersionOverflow {
                unit: UnitName::REPO_STR.to_string(),
            }),
        },
    }
}

/// Planned update to a unit's bare version file (R-DOM-2, R-BUMP-7, D2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionFileUpdate {
    pub unit: UnitName,
    pub path: String,
    /// Bare semver string `0.<minor>.<patch>` (never has `v` or `<unit>/`).
    pub bare_version: String,
}

/// Build bare version-file mirror entries for newly minted clean unit tags.
pub fn plan_version_file_updates(
    enrollment: &Enrollment,
    clean_unit_cores: &[(UnitName, Core)],
) -> Vec<VersionFileUpdate> {
    let mut updates = Vec::new();
    for (unit, core) in clean_unit_cores {
        if let Some(path) = enrollment.version_files.get(unit) {
            updates.push(VersionFileUpdate {
                unit: unit.clone(),
                path: path.clone(),
                bare_version: core.bare_string(),
            });
        }
    }
    updates
}
