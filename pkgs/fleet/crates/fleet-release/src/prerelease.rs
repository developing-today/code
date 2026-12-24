//! Prerelease core, build counter rules (R-PRE-1, R-PRE-2, R-PRE-6),
//! derived versions (§7.4 R-PRE-4), and local dirty-build checks (R-PRE-5).
//!
//! Pure module: no filesystem, process, network, or wall-clock I/O.

use crate::bump::{ChangeClass, DeployKind, next_version, repo_bump};
use crate::grammar::{Sha, Slug, UnitName, UtcStamp};
use crate::plan::Refusal;
use crate::version::{BuildMeta, Core, Counter, PreRelease, Version};

/// Line key identifying a prerelease counter series (spec §7.2 R-PRE-2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PreLineKey {
    pub unit: UnitName,
    pub core: Core,
    pub ref_slug: Slug,
}

/// Compute the prerelease core for a unit (R-PRE-1).
pub fn prerelease_core_unit(
    last_clean: Option<Core>,
    class: ChangeClass,
    unit: &UnitName,
) -> Result<Core, Refusal> {
    next_version(last_clean, class, unit)
}

/// Compute the prerelease core for the repo line (R-PRE-1).
/// - On `main`: equals the repo clean version minted by the same deploy.
/// - On a feature branch: `bumpPatch(lastClean(repo))` (or `0.1.0` if `⊥`).
pub fn prerelease_core_repo(
    last_clean_repo: Option<Core>,
    kind: DeployKind,
) -> Result<Core, Refusal> {
    match kind {
        DeployKind::Feature => match last_clean_repo {
            None => Ok(Core::FIRST),
            Some(c) => c.bump_patch().ok_or_else(|| Refusal::VersionOverflow {
                unit: UnitName::REPO_STR.to_string(),
            }),
        },
        _ => repo_bump(last_clean_repo, kind),
    }
}

/// Compute the next prerelease build counter per R-PRE-2 (§13.6):
/// - `prev == None` -> `1`
/// - `prev == Some((c, prev_seq))` and `tip_seq > prev_seq` (intervening deploy) -> `c + 1`
/// - else (no intervening deploy — identical redeploy) -> `c`
pub fn next_counter(
    prev: Option<(Counter, u64)>,
    current_tip_seq: u64,
    unit: &UnitName,
) -> Result<Counter, Refusal> {
    match prev {
        None => Ok(Counter::ONE),
        Some((c, prev_seq)) if current_tip_seq > prev_seq => {
            c.checked_next().ok_or_else(|| Refusal::VersionOverflow {
                unit: unit.to_string(),
            })
        }
        Some((c, _)) => Ok(c),
    }
}

/// Construct a minted prerelease [`Version`] in canonical §7.3 form.
pub fn make_minted_prerelease(
    core: Core,
    counter: Counter,
    branch: Slug,
    sha: Sha,
    actor: Slug,
    datetime: UtcStamp,
    run: Option<(u64, u32)>,
) -> Version {
    Version::Pre {
        core,
        pre: PreRelease {
            counter,
            meta: BuildMeta {
                branch,
                sha,
                actor,
                datetime,
                run,
                dirty: false,
            },
        },
    }
}

/// Derived version class for §7.4 / #8566 descriptive builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeriveBranch {
    Tag,
    Main,
    Feature(Slug),
}

/// Derive the descriptive version string for a build per R-PRE-4 / R-PRE-5 (#8566).
///
/// Matches `crates/fleet/src/derived_version.rs` for `Tag` and `Main` classes
/// (and pre-first-tag `0.1.0-dev` fallback). For `Feature`, note the deliberate
/// spec divergence documented in the design handoff: legacy `derived_version.rs`
/// uses `+g<hash>.<slug>` (cap 32) while spec §7.3 minted tags use
/// `+<branch>.g<sha>.<actor>.dt…` (cap 39).
pub fn derive_version(
    last_clean: Option<Core>,
    distance: u64,
    hash: Option<&str>,
    branch: &DeriveBranch,
    dirty: bool,
) -> String {
    let mut meta: Vec<String> = Vec::new();
    if let Some(h) = hash.filter(|h| !h.is_empty()) {
        meta.push(format!("g{h}"));
    }
    if let DeriveBranch::Feature(slug) = branch {
        meta.push(slug.as_str().to_string());
    }
    if dirty {
        meta.push("dirty".to_string());
    }
    let meta_part = if meta.is_empty() {
        String::new()
    } else {
        format!("+{}", meta.join("."))
    };

    match last_clean {
        Some(core) if distance == 0 && !dirty && matches!(branch, DeriveBranch::Tag) => {
            core.bare_string()
        }
        Some(core) if distance == 0 && !dirty => core.bare_string(),
        Some(core) => {
            let next = core.bump_patch().unwrap_or(core);
            format!("{next}-dev.{distance}{meta_part}")
        }
        None => {
            let has_non_dirty_meta =
                hash.is_some_and(|h| !h.is_empty()) || matches!(branch, DeriveBranch::Feature(_));
            if distance == 0 && meta.is_empty() {
                format!("{}-dev", Core::FIRST)
            } else if distance == 0 && !has_non_dirty_meta {
                format!("{}-dev{meta_part}", Core::FIRST)
            } else {
                format!("{}-dev.{distance}{meta_part}", Core::FIRST)
            }
        }
    }
}

/// Check if a version/artifact string carries the `.dirty` marker (R-PRE-5).
pub fn is_dirty_version_string(s: &str) -> bool {
    if let Some((_, meta)) = s.split_once('+') {
        meta.split('.').any(|part| part == "dirty")
    } else {
        false
    }
}

/// Refuse if an artifact string carries `.dirty` (R-PRE-5, §11 item 7).
pub fn reject_dirty_artifact(
    unit: &UnitName,
    reported_version: Option<&str>,
) -> Result<(), Refusal> {
    if let Some(ver) = reported_version
        && is_dirty_version_string(ver)
    {
        return Err(Refusal::DirtyArtifact {
            unit: unit.to_string(),
        });
    }
    Ok(())
}
