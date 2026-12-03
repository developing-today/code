//! Pre-flight: the three-way pure checker of #18877 (IDEA-0525).
//!
//! An app's stated requirements (**declared**, from its manifest), the
//! capabilities its code actually reaches (**scanned**, a [`UsedCaps`]
//! record), and what a platform says it provides (**offered**, the
//! platform declaration of #18876 / IDEA-0524) are three separate
//! claims made by three separate parties. Pre-flight is the pure,
//! total function that compares them before anything executes and
//! answers: *will this app run on this platform, and where exactly do
//! the three disagree?*
//!
//! Every disagreement names the specific capability or component and
//! the sides involved. The checker never guesses: a name present on
//! one side and absent on another is reported, not resolved, and an
//! uncertified scan (a reachable capability position the scan could
//! not name) fails closed — pre-flight cannot certify what the scan
//! could not see.
//!
//! Slice 1 (#18877) is this pure core over synthetic inputs. The
//! offered record mirrors the field shape of #18876's
//! `PlatformDeclaration` (`components`, `offered_capabilities`) so a
//! conversion is a field copy when that artefact lands; the declared
//! record mirrors the app manifest's stated capability/component
//! requirements. The starter-library fixture acceptance (real apps
//! against the Roc platform declaration) waits on #18876 landing and
//! #18744's scan emitting [`UsedCaps`] for those apps.

use std::collections::BTreeSet;

use crate::used_caps::UsedCaps;

/// The declared side: what the app's manifest states it requires.
///
/// `capabilities` are capability names (the manifest's stated
/// capability requirements); `components` are platform components the
/// app requires the platform to provide.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeclaredSide {
    /// Capability names the app declares it needs.
    pub capabilities: BTreeSet<String>,
    /// Platform components the app declares it needs.
    pub components: BTreeSet<String>,
}

/// The scanned side: what the app's code actually reaches.
///
/// Built from a [`UsedCaps`] scan via [`ScannedSide::from_used_caps`],
/// or directly for synthetic fixtures. `certified` is the scan's own
/// certification bit: false when a reachable capability position was
/// filled by a computed name the scan could not resolve.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScannedSide {
    /// Capability names the scan found reachable.
    pub capabilities: BTreeSet<String>,
    /// Whether the scan certifies the set is complete.
    pub certified: bool,
}

impl ScannedSide {
    /// Take the scanned side from a finished [`UsedCaps`] scan: the
    /// used set verbatim, with the scan's certification bit.
    #[must_use]
    pub fn from_used_caps(scan: &UsedCaps) -> Self {
        Self {
            capabilities: scan.used().clone(),
            certified: scan.certified(),
        }
    }
}

/// The offered side: what the platform declares it provides.
///
/// Mirrors #18876's `PlatformDeclaration`: `components` is its
/// provided-components list and `capabilities` its
/// `offered_capabilities` list, as sets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfferedSide {
    /// Capability names the platform offers an app.
    pub capabilities: BTreeSet<String>,
    /// Components the platform provides.
    pub components: BTreeSet<String>,
}

/// Which side of the comparison a disagreement subject was expected
/// on, or found on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// The app's manifest.
    Declared,
    /// The used-capability scan.
    Scanned,
    /// The platform's declaration.
    Offered,
}

/// The kind of a single three-way disagreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DisagreementKind {
    /// Scanned but not declared: the code reaches a capability the
    /// manifest does not state. Blocking — the declared set is the
    /// contract a user approves.
    ScannedExceedsDeclared,
    /// Declared or scanned but not offered: the platform does not
    /// offer a capability the app needs. Blocking — the app cannot
    /// run here. `present_on` names the side(s) that need it.
    NotOffered,
    /// Declared but not scanned: the manifest states a capability the
    /// code never reaches. Not blocking — over-declaration is shown,
    /// not punished.
    DeclaredNotScanned,
    /// A component the app declares it needs is not among the
    /// platform's provided components. Blocking.
    ComponentNotOffered,
    /// The scan is not certified: a reachable capability position was
    /// filled by a computed name, so the scanned set may understate
    /// what the app reaches. Blocking (fail closed).
    ScanUncertified,
}

impl DisagreementKind {
    /// Whether this kind of disagreement stops the app running.
    #[must_use]
    pub const fn is_blocking(self) -> bool {
        !matches!(self, Self::DeclaredNotScanned)
    }
}

/// One named disagreement: the capability or component, the kind,
/// and the side that needed it (for [`DisagreementKind::NotOffered`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Disagreement {
    /// The capability or component name.
    pub subject: String,
    /// True when `subject` is a platform component, not a capability.
    pub is_component: bool,
    /// The kind of disagreement.
    pub kind: DisagreementKind,
    /// The side that needs the subject, for `NotOffered`; `None`
    /// otherwise.
    pub present_on: Option<Side>,
}

/// The outcome of a pre-flight check: every disagreement found, in
/// deterministic (sorted) order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreflightReport {
    /// All disagreements, sorted by (subject, kind).
    pub disagreements: Vec<Disagreement>,
}

impl PreflightReport {
    /// True iff no blocking disagreement exists: the app may run on
    /// this platform as declared and as scanned.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.disagreements.iter().all(|d| !d.kind.is_blocking())
    }

    /// The blocking disagreements only.
    pub fn blocking(&self) -> impl Iterator<Item = &Disagreement> {
        self.disagreements
            .iter()
            .filter(|d| d.kind.is_blocking())
    }
}

/// Run pre-flight: compare the three sides and report every
/// disagreement. Pure and total — any three inputs produce a report.
#[must_use]
pub fn preflight(
    declared: &DeclaredSide,
    scanned: &ScannedSide,
    offered: &OfferedSide,
) -> PreflightReport {
    let mut disagreements = Vec::new();

    if !scanned.certified {
        disagreements.push(Disagreement {
            subject: String::new(),
            is_component: false,
            kind: DisagreementKind::ScanUncertified,
            present_on: None,
        });
    }

    for name in &scanned.capabilities {
        if !declared.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: None,
            });
        }
        if !offered.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Scanned),
            });
        }
    }

    for name in &declared.capabilities {
        if !scanned.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            });
        }
        if !offered.capabilities.contains(name) && !scanned.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Declared),
            });
        }
    }

    for name in &declared.components {
        if !offered.components.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: true,
                kind: DisagreementKind::ComponentNotOffered,
                present_on: None,
            });
        }
    }

    disagreements.sort();
    disagreements.dedup();
    PreflightReport { disagreements }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(caps: &[&str], components: &[&str]) -> (BTreeSet<String>, BTreeSet<String>) {
        (
            caps.iter().map(|s| (*s).to_owned()).collect(),
            components.iter().map(|s| (*s).to_owned()).collect(),
        )
    }

    fn declared(caps: &[&str], components: &[&str]) -> DeclaredSide {
        let (capabilities, components) = side(caps, components);
        DeclaredSide {
            capabilities,
            components,
        }
    }

    fn scanned(caps: &[&str], certified: bool) -> ScannedSide {
        ScannedSide {
            capabilities: caps.iter().map(|s| (*s).to_owned()).collect(),
            certified,
        }
    }

    fn offered(caps: &[&str], components: &[&str]) -> OfferedSide {
        let (capabilities, components) = side(caps, components);
        OfferedSide {
            capabilities,
            components,
        }
    }

    #[test]
    fn matching_sides_pass_with_no_disagreements() {
        let report = preflight(
            &declared(&["chat.say"], &["tls-server"]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say", "chat.read"], &["tls-server"]),
        );
        assert!(report.passes());
        assert!(report.disagreements.is_empty());
    }

    #[test]
    fn declared_only_is_shown_but_does_not_block() {
        let report = preflight(
            &declared(&["chat.say", "chat.read"], &[]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say", "chat.read"], &[]),
        );
        assert!(report.passes());
        assert_eq!(report.disagreements.len(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::DeclaredNotScanned
        );
        assert_eq!(report.disagreements[0].subject, "chat.read");
    }

    #[test]
    fn scanned_exceeds_declared_blocks() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say", "net.out"], true),
            &offered(&["chat.say", "net.out"], &[]),
        );
        assert!(!report.passes());
        assert_eq!(report.blocking().count(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::ScannedExceedsDeclared
        );
        assert_eq!(report.disagreements[0].subject, "net.out");
    }

    #[test]
    fn offered_missing_capability_blocks_and_names_the_needing_side() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say"], true),
            &offered(&[], &[]),
        );
        assert!(!report.passes());
        let not_offered: Vec<_> = report
            .disagreements
            .iter()
            .filter(|d| d.kind == DisagreementKind::NotOffered)
            .collect();
        assert_eq!(not_offered.len(), 1);
        assert_eq!(not_offered[0].subject, "chat.say");
        assert_eq!(not_offered[0].present_on, Some(Side::Scanned));
    }

    #[test]
    fn offered_missing_component_blocks() {
        let report = preflight(
            &declared(&["chat.say"], &["tls-server"]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say"], &[]),
        );
        assert!(!report.passes());
        assert_eq!(report.disagreements.len(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::ComponentNotOffered
        );
        assert!(report.disagreements[0].is_component);
        assert_eq!(report.disagreements[0].subject, "tls-server");
    }

    #[test]
    fn uncertified_scan_fails_closed() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say"], false),
            &offered(&["chat.say"], &[]),
        );
        assert!(!report.passes());
        assert!(
            report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified)
        );
    }
}
