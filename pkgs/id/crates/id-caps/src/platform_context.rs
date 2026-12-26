//! Explicit platform contexts for pure libraries (IDEA-0405, refs #23139).
//!
//! A pure library must not reach for ambient authority. It gets platform capabilities only as an
//! explicit context argument, and the caps in that context are checked mechanically against what
//! the platform version it runs on allows:
//!
//! - **Per-version ceilings.** A [`CeilingTable`] maps a platform and contract version to the
//!   capability names that version offers. [`CeilingTable::from_declaration`] fills it from a
//!   [`PlatformDeclaration`], so the ceiling is the signed artefact's own list.
//! - **A subset check before any call.** [`check_library`] holds a [`LibraryManifest`]'s required
//!   capabilities against the ceiling of every platform version it targets, and lists each
//!   capability a ceiling does not cover, and each target the table does not know. A library is
//!   admissible for a target only with no violations there.
//! - **Contexts as the only channel.** A [`PlatformContext`] is made only by
//!   [`PlatformContext::grant`], which refuses any capability outside the ceiling. It has no
//!   `Default` and no global, so library code can hold a capability only if a caller passed one in.
//!   [`PlatformContext::require`] is the check at use, and [`PlatformContext::narrow`] hands a
//!   callee a strict subset and never widens.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::declaration::ContractVersion;
use crate::platform_declaration::PlatformDeclaration;

/// A platform and contract version a library can target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlatformTarget {
    /// The platform's name.
    pub platform: String,
    /// The contract major version.
    pub major: u32,
    /// The contract minor version.
    pub minor: u32,
}

impl PlatformTarget {
    /// A target for `platform` at `version`.
    pub fn new(platform: impl Into<String>, version: ContractVersion) -> Self {
        Self {
            platform: platform.into(),
            major: version.major,
            minor: version.minor,
        }
    }
}

impl fmt::Display for PlatformTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}.{}", self.platform, self.major, self.minor)
    }
}

/// The capabilities each platform version offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CeilingTable {
    ceilings: BTreeMap<PlatformTarget, BTreeSet<String>>,
}

impl CeilingTable {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the ceiling of `target` to `capabilities`, replacing any earlier one.
    pub fn set(
        &mut self,
        target: PlatformTarget,
        capabilities: impl IntoIterator<Item = impl Into<String>>,
    ) {
        self.ceilings
            .insert(target, capabilities.into_iter().map(Into::into).collect());
    }

    /// Adds the ceiling a platform declaration offers, at its own version.
    pub fn from_declaration(&mut self, declaration: &PlatformDeclaration) {
        self.set(
            PlatformTarget::new(declaration.platform.clone(), declaration.version),
            declaration.offered_capabilities.iter().cloned(),
        );
    }

    /// The ceiling of `target`, if the table has one.
    #[must_use]
    pub fn ceiling(&self, target: &PlatformTarget) -> Option<&BTreeSet<String>> {
        self.ceilings.get(target)
    }
}

/// What a pure library needs and where it means to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryManifest {
    /// The library's name.
    pub name: String,
    /// The capabilities its code takes through a context.
    pub requires: BTreeSet<String>,
    /// The platform versions it targets.
    pub targets: Vec<PlatformTarget>,
}

/// One reason a library is not admissible for a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CeilingViolation {
    /// The table has no ceiling for the target.
    UnknownTarget(PlatformTarget),
    /// The target's ceiling does not cover a capability the library requires.
    AboveCeiling {
        /// The target.
        target: PlatformTarget,
        /// The capability.
        capability: String,
    },
}

impl fmt::Display for CeilingViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTarget(target) => write!(f, "no capability ceiling for {target}"),
            Self::AboveCeiling { target, capability } => {
                write!(f, "{target} does not offer {capability}")
            }
        }
    }
}

/// Holds `manifest`'s requirements against the ceiling of each target, in target order.
#[must_use]
pub fn check_library(manifest: &LibraryManifest, table: &CeilingTable) -> Vec<CeilingViolation> {
    let mut violations = Vec::new();
    for target in &manifest.targets {
        let Some(ceiling) = table.ceiling(target) else {
            violations.push(CeilingViolation::UnknownTarget(target.clone()));
            continue;
        };
        for capability in manifest.requires.difference(ceiling) {
            violations.push(CeilingViolation::AboveCeiling {
                target: target.clone(),
                capability: capability.clone(),
            });
        }
    }
    violations
}

/// Why a context was not made, or a capability not available through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextError {
    /// The ceiling check failed; every violation is listed.
    Ceiling(Vec<CeilingViolation>),
    /// A narrowing asked for a capability the parent context does not hold.
    Widening(String),
    /// Library code asked for a capability its context does not hold.
    NotGranted(String),
}

impl fmt::Display for ContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ceiling(violations) => {
                f.write_str("capability ceiling: ")?;
                for (index, violation) in violations.iter().enumerate() {
                    if index > 0 {
                        f.write_str("; ")?;
                    }
                    write!(f, "{violation}")?;
                }
                Ok(())
            }
            Self::Widening(capability) => {
                write!(f, "a narrowed context cannot add {capability}")
            }
            Self::NotGranted(capability) => {
                write!(f, "{capability} was not passed in this context")
            }
        }
    }
}

impl std::error::Error for ContextError {}

/// The capabilities a caller explicitly passes to pure library code on one platform version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformContext {
    target: PlatformTarget,
    granted: BTreeSet<String>,
}

impl PlatformContext {
    /// A context on `target` holding `capabilities`, after checking them against its ceiling.
    ///
    /// # Errors
    ///
    /// [`ContextError::Ceiling`] listing every capability above the ceiling, or the unknown
    /// target.
    pub fn grant(
        table: &CeilingTable,
        target: PlatformTarget,
        capabilities: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, ContextError> {
        let granted: BTreeSet<String> = capabilities.into_iter().map(Into::into).collect();
        let manifest = LibraryManifest {
            name: String::new(),
            requires: granted.clone(),
            targets: vec![target.clone()],
        };
        let violations = check_library(&manifest, table);
        if !violations.is_empty() {
            return Err(ContextError::Ceiling(violations));
        }
        Ok(Self { target, granted })
    }

    /// The platform version this context runs on.
    #[must_use]
    pub const fn target(&self) -> &PlatformTarget {
        &self.target
    }

    /// The capabilities passed in.
    #[must_use]
    pub const fn granted(&self) -> &BTreeSet<String> {
        &self.granted
    }

    /// The check at use: `capability` is available only if it was passed in.
    ///
    /// # Errors
    ///
    /// [`ContextError::NotGranted`] otherwise.
    pub fn require(&self, capability: &str) -> Result<(), ContextError> {
        if self.granted.contains(capability) {
            Ok(())
        } else {
            Err(ContextError::NotGranted(capability.to_owned()))
        }
    }

    /// A context for a callee holding only `capabilities`, each of which this one must hold.
    ///
    /// # Errors
    ///
    /// [`ContextError::Widening`] naming the first capability this context does not hold.
    pub fn narrow(
        &self,
        capabilities: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, ContextError> {
        let mut granted = BTreeSet::new();
        for capability in capabilities {
            let capability = capability.into();
            if !self.granted.contains(&capability) {
                return Err(ContextError::Widening(capability));
            }
            granted.insert(capability);
        }
        Ok(Self {
            target: self.target.clone(),
            granted,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32) -> ContractVersion {
        ContractVersion { major, minor }
    }

    fn table() -> CeilingTable {
        let mut table = CeilingTable::new();
        table.set(
            PlatformTarget::new("gemini", v(1, 0)),
            ["net.fetch", "kv.read"],
        );
        table.set(
            PlatformTarget::new("gemini", v(1, 1)),
            ["net.fetch", "kv.read", "kv.write"],
        );
        table
    }

    fn manifest(requires: &[&str], targets: &[(u32, u32)]) -> LibraryManifest {
        LibraryManifest {
            name: "markdown".to_owned(),
            requires: requires.iter().map(|c| (*c).to_owned()).collect(),
            targets: targets
                .iter()
                .map(|(major, minor)| PlatformTarget::new("gemini", v(*major, *minor)))
                .collect(),
        }
    }

    #[test]
    fn a_library_within_every_ceiling_has_no_violations() {
        let violations = check_library(&manifest(&["kv.read"], &[(1, 0), (1, 1)]), &table());
        assert_eq!(violations, Vec::new());
    }

    #[test]
    fn each_capability_above_a_ceiling_and_each_unknown_target_is_listed() {
        let violations = check_library(
            &manifest(
                &["kv.write", "kv.read", "gpu.compute"],
                &[(1, 0), (1, 1), (2, 0)],
            ),
            &table(),
        );
        let text: Vec<String> = violations.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            vec![
                "gemini@1.0 does not offer gpu.compute",
                "gemini@1.0 does not offer kv.write",
                "gemini@1.1 does not offer gpu.compute",
                "no capability ceiling for gemini@2.0",
            ]
        );
    }

    #[test]
    fn a_context_is_granted_only_within_the_ceiling() {
        let table = table();
        let context =
            PlatformContext::grant(&table, PlatformTarget::new("gemini", v(1, 1)), ["kv.write"])
                .unwrap();
        assert_eq!(context.require("kv.write"), Ok(()));
        assert_eq!(
            context.require("kv.read"),
            Err(ContextError::NotGranted("kv.read".to_owned())),
            "the ceiling allows it, but nobody passed it in"
        );
        let refused =
            PlatformContext::grant(&table, PlatformTarget::new("gemini", v(1, 0)), ["kv.write"]);
        assert!(matches!(refused, Err(ContextError::Ceiling(ref list)) if list.len() == 1));
    }

    #[test]
    fn narrowing_passes_a_subset_and_never_widens() {
        let table = table();
        let context = PlatformContext::grant(
            &table,
            PlatformTarget::new("gemini", v(1, 1)),
            ["net.fetch", "kv.read"],
        )
        .unwrap();
        let child = context.narrow(["kv.read"]).unwrap();
        assert_eq!(child.granted().len(), 1);
        assert_eq!(child.target(), context.target());
        assert_eq!(
            child.narrow(["net.fetch"]),
            Err(ContextError::Widening("net.fetch".to_owned()))
        );
        let empty = context.narrow(Vec::<String>::new()).unwrap();
        assert!(empty.require("kv.read").is_err());
    }

    #[test]
    fn a_declaration_sets_the_ceiling_at_its_own_version() {
        use crate::declaration::ProviderIdentity;
        let declaration = PlatformDeclaration {
            format_version: crate::platform_declaration::PLATFORM_FORMAT_VERSION,
            platform: "roc".to_owned(),
            identity: ProviderIdentity([3; 32]),
            epoch: 1,
            version: v(2, 3),
            issued_at: 0,
            expires_at: None,
            components: vec!["host".to_owned()],
            offered_capabilities: vec!["clock.read".to_owned()],
            reserved_extensions: Vec::new(),
        };
        let mut table = CeilingTable::new();
        table.from_declaration(&declaration);
        let target = PlatformTarget::new("roc", v(2, 3));
        assert_eq!(
            table.ceiling(&target).map(|set| set.contains("clock.read")),
            Some(true)
        );
        assert!(
            table
                .ceiling(&PlatformTarget::new("roc", v(2, 2)))
                .is_none()
        );
    }
}
