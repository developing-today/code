//! Ceiling-composition audit — the registry leg of the #5905 D7
//! enumeration (#7944; this slice filed as #18318).
//!
//! Decision D7 of `doc/2026-11-09_decision_id5905_provider_security_model.md`
//! requires that a world's effective provider authority be enumerable
//! from three sources alone — the provider registry, the grant ledger,
//! and the journal — and that the enumeration raise standing audit
//! flags (findings for a human or a follow-on task, never
//! auto-remediations).
//!
//! Only the first source exists today. There are no #5900 grant
//! objects or grant ledger in `pkgs/id`, and no provider journal, so
//! the D7 flags that depend on them — any standing actuation grant,
//! any S3 capability present in a ceiling, any grant bound to a
//! superseded manifest version, any unresolved name-collision
//! refusal — cannot be computed yet and remain owed on #7944 until
//! the #5900 grant model lands. This module deliberately does not
//! invent substitute inputs for them.
//!
//! What the registry alone does determine is each admitted provider's
//! manifest-level authority: its (name, manifest version) instance
//! referent, kind, side, capability class, and whether it enters
//! every default ceiling. [`audit_registry`] enumerates exactly that,
//! and raises the D7 flags that are computable from it:
//!
//! - [`CeilingAuditFinding::IncludedAtEntry`] — D7 flags "any
//!   admitted provider not at `default_ceiling: excluded` that no
//!   ceiling act journaled". The static catalog keeps no ceiling-act
//!   journal, so every provider whose manifest default is
//!   [`DefaultCeiling::Included`] is that finding until one exists.
//! - [`CeilingAuditFinding::SideContractViolation`] — a manifest
//!   failing the F13.7 side contract
//!   ([`ProviderManifest::side_contract_violation`]): authority
//!   registered outside the contract the admission rules assume.
//! - [`CeilingAuditFinding::UndescribableInDefaultCeiling`] — a
//!   provider sitting in a default ceiling whose capability class is
//!   [`CLASS_UNKNOWN`]: fail-closed and always disclosing, i.e.
//!   authority no shipped class can describe to the person granting
//!   it.

use crate::cap_class::CLASS_UNKNOWN;
use crate::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderRegistry, ProviderSide, PurityLevel,
};

/// One provider's effective authority, as the registry leg of the D7
/// audit enumerates it. The instance referent is
/// `(name, manifest_version)`: the #5905 record binds registry
/// entries, ceilings, audit entries, and refusals to provider
/// instances, never to bare names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CeilingAuditEntry {
    /// Provider name (display and routing label).
    pub name: &'static str,
    /// Manifest version the name currently resolves to.
    pub manifest_version: u32,
    /// Provider kind (host request, subscription, event, platform module).
    pub kind: ProviderKind,
    /// Which side of the session boundary executes the provider.
    pub side: ProviderSide,
    /// Capability class id the manifest carries (`cap_class` table).
    pub class: &'static str,
    /// The manifest's default-ceiling declaration.
    pub default_ceiling: DefaultCeiling,
    /// Whether the provider sits in every default ceiling — the
    /// standing authority a new world starts with before anyone
    /// narrows or widens it.
    pub in_default_ceiling: bool,
    /// Minimum Track G [`PurityLevel`] required by this provider (`IDEA-0615`).
    pub min_purity_level: PurityLevel,
}

/// A standing D7 audit flag raised by the registry leg. Flags are
/// findings for a human or a follow-on task, never auto-remediations
/// (D7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CeilingAuditFinding {
    /// The provider was admitted with
    /// [`DefaultCeiling::Included`]: it stands in every default
    /// ceiling, and no ceiling act journaled its admission (the
    /// static catalog keeps no such journal).
    IncludedAtEntry {
        /// Provider name the finding is about.
        name: &'static str,
    },
    /// The manifest fails the F13.7 side contract; `violation` is
    /// the contract's own description of the failure.
    SideContractViolation {
        /// Provider name the finding is about.
        name: &'static str,
        /// The side contract's description of the violation.
        violation: &'static str,
    },
    /// The provider sits in a default ceiling while its capability
    /// class is [`CLASS_UNKNOWN`] — authority no shipped class can
    /// describe.
    UndescribableInDefaultCeiling {
        /// Provider name the finding is about.
        name: &'static str,
    },
    /// A provider standing in the default ceiling requires a purity level
    /// above the audited baseline ceiling (Track G §4.4, `IDEA-0615`).
    DefaultCeilingBreaksPureBaseline {
        /// Provider name the finding is about.
        name: &'static str,
        /// Minimum [`PurityLevel`] required by the provider.
        min_level: PurityLevel,
    },
    /// A provider standing in the default ceiling is fail-closed
    /// [`PurityLevel::UnscopedImpure`] (e.g. unscoped sensor/exec/speech or
    /// unclassified provider; Track G §4.4, `IDEA-0615`).
    UnscopedImpureInDefaultCeiling {
        /// Provider name the finding is about.
        name: &'static str,
    },
    /// A provider's derived minimum [`PurityLevel`] exceeds the level
    /// declared for it, or fails closed as [`PurityLevel::UnscopedImpure`]
    /// (Track G §4.4, `IDEA-0615`).
    PurityLevelExceedsDeclaration {
        /// Provider name the finding is about.
        name: &'static str,
        /// Purity level declared for the provider or world.
        declared: PurityLevel,
        /// Derived minimum purity level from the registry.
        derived: PurityLevel,
    },
}

impl CeilingAuditFinding {
    /// The provider name every finding variant is about.
    #[must_use]
    pub const fn provider_name(&self) -> &'static str {
        match self {
            Self::IncludedAtEntry { name }
            | Self::SideContractViolation { name, .. }
            | Self::UndescribableInDefaultCeiling { name }
            | Self::DefaultCeilingBreaksPureBaseline { name, .. }
            | Self::UnscopedImpureInDefaultCeiling { name }
            | Self::PurityLevelExceedsDeclaration { name, .. } => name,
        }
    }

    /// True iff this finding is a Track G purity audit finding (`IDEA-0615`).
    #[must_use]
    pub const fn is_purity_finding(&self) -> bool {
        matches!(
            self,
            Self::DefaultCeilingBreaksPureBaseline { .. }
                | Self::UnscopedImpureInDefaultCeiling { .. }
                | Self::PurityLevelExceedsDeclaration { .. }
        )
    }
}

/// The result of one audit enumeration: every provider's effective
/// authority, plus the standing findings against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CeilingAudit {
    /// One entry per registered provider, in registration order.
    pub entries: Vec<CeilingAuditEntry>,
    /// Standing findings, in registration order of the providers
    /// they flag.
    pub findings: Vec<CeilingAuditFinding>,
}

impl CeilingAudit {
    /// Every finding raised against one provider name.
    pub fn findings_for<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a CeilingAuditFinding> {
        self.findings
            .iter()
            .filter(move |finding| finding.provider_name() == name)
    }

    /// The entries standing in the default ceiling.
    pub fn in_default_ceiling(&self) -> impl Iterator<Item = &CeilingAuditEntry> {
        self.entries.iter().filter(|entry| entry.in_default_ceiling)
    }

    /// Lattice join of [`CeilingAuditEntry::min_purity_level`] across all
    /// providers standing in the default ceiling (`PurityLevel::L1Pure` when
    /// no provider stands in the default ceiling).
    #[must_use]
    pub fn effective_default_purity_level(&self) -> PurityLevel {
        self.in_default_ceiling()
            .fold(PurityLevel::L1Pure, |acc, entry| {
                acc.join(entry.min_purity_level)
            })
    }

    /// Every Track G purity audit finding raised by this enumeration.
    pub fn purity_findings(&self) -> impl Iterator<Item = &CeilingAuditFinding> {
        self.findings
            .iter()
            .filter(|finding| finding.is_purity_finding())
    }
}

/// Enumerate the effective provider authority in `registry` and
/// raise the registry-computable D7 standing flags. Pure: the same
/// registry always produces the same audit.
#[must_use]
pub fn audit_registry(registry: &ProviderRegistry) -> CeilingAudit {
    let mut entries = Vec::new();
    let mut findings = Vec::new();
    for manifest in registry.entries() {
        let in_default_ceiling = manifest.default_ceiling == DefaultCeiling::Included;
        let min_purity_level = manifest.min_purity_level();
        entries.push(CeilingAuditEntry {
            name: manifest.name,
            manifest_version: manifest.version,
            kind: manifest.kind,
            side: manifest.side,
            class: manifest.class,
            default_ceiling: manifest.default_ceiling,
            in_default_ceiling,
            min_purity_level,
        });
        if in_default_ceiling {
            findings.push(CeilingAuditFinding::IncludedAtEntry {
                name: manifest.name,
            });
            if manifest.class == CLASS_UNKNOWN {
                findings.push(CeilingAuditFinding::UndescribableInDefaultCeiling {
                    name: manifest.name,
                });
            }
        }
        if let Some(violation) = manifest.side_contract_violation() {
            findings.push(CeilingAuditFinding::SideContractViolation {
                name: manifest.name,
                violation,
            });
        }
    }
    CeilingAudit { entries, findings }
}

/// Audit the process-wide provider registry ([`PROVIDER_REGISTRY`]).
#[must_use]
pub fn audit_default_registry() -> CeilingAudit {
    audit_registry(&PROVIDER_REGISTRY)
}

/// Enumerate `registry` with standing D7 findings PLUS Track G purity-ceiling
/// findings against `max_default_purity` (`IDEA-0615`).
///
/// Any provider standing in [`DefaultCeiling::Included`] whose minimum purity
/// level is [`PurityLevel::UnscopedImpure`] ALWAYS raises
/// [`CeilingAuditFinding::UnscopedImpureInDefaultCeiling`] (fail-closed even
/// if `max_default_purity` is [`PurityLevel::UnscopedImpure`]). Any provider
/// in the default ceiling with `min_purity_level > max_default_purity` raises
/// [`CeilingAuditFinding::DefaultCeilingBreaksPureBaseline`].
#[must_use]
pub fn audit_registry_with_purity_ceiling(
    registry: &ProviderRegistry,
    max_default_purity: PurityLevel,
) -> CeilingAudit {
    let mut audit = audit_registry(registry);
    let mut purity_findings = Vec::new();
    for entry in audit.in_default_ceiling() {
        if entry.min_purity_level == PurityLevel::UnscopedImpure {
            purity_findings
                .push(CeilingAuditFinding::UnscopedImpureInDefaultCeiling { name: entry.name });
        }
        if entry.min_purity_level > max_default_purity {
            purity_findings.push(CeilingAuditFinding::DefaultCeilingBreaksPureBaseline {
                name: entry.name,
                min_level: entry.min_purity_level,
            });
        }
    }
    audit.findings.extend(purity_findings);
    audit
}

/// Audit [`PROVIDER_REGISTRY`] against a default-ceiling purity threshold.
#[must_use]
pub fn audit_default_registry_with_purity_ceiling(max_default_purity: PurityLevel) -> CeilingAudit {
    audit_registry_with_purity_ceiling(&PROVIDER_REGISTRY, max_default_purity)
}

/// Audit declared purity levels for a slice of `(provider_name, declared)`
/// pairs against `registry` (Track G §4.4, `IDEA-0615`).
///
/// Fails closed: any unregistered name, `"*"`, `"<unknown>"`, `"RegistryProbe"`,
/// or certified-lattice overflow (`derived > declared` or `!derived.is_certified()`)
/// emits [`CeilingAuditFinding::PurityLevelExceedsDeclaration`].
#[must_use]
pub fn audit_declared_purity(
    registry: &ProviderRegistry,
    declarations: &[(&'static str, PurityLevel)],
) -> Vec<CeilingAuditFinding> {
    let mut findings = Vec::new();
    for &(name, declared) in declarations {
        let derived = registry.min_purity_level_for_name(name);
        if derived > declared || !derived.is_certified() {
            findings.push(CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name,
                declared,
                derived,
            });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap_class::{CLASS_CHAT_WRITE, CLASS_WORLD_RECORDS};
    use crate::world_caps::{ArgumentSchema, ProviderManifest, RequiredScope};
    use std::collections::BTreeSet;

    const fn manifest(
        name: &'static str,
        default_ceiling: DefaultCeiling,
        side: ProviderSide,
        class: &'static str,
    ) -> ProviderManifest {
        ProviderManifest {
            name,
            version: 1,
            kind: ProviderKind::Request,
            argument_schema: ArgumentSchema::NotApplicable,
            bounds: &[],
            required_scope: RequiredScope::Join,
            default_ceiling,
            side,
            class,
        }
    }

    static EXCLUDED_HOST: &[ProviderManifest] = &[manifest(
        "records.read",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    )];
    static INCLUDED_HOST: &[ProviderManifest] = &[manifest(
        "chat.say",
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_CHAT_WRITE,
    )];
    static INCLUDED_CLIENT: &[ProviderManifest] = &[manifest(
        "client.notify",
        DefaultCeiling::Included,
        ProviderSide::Client,
        CLASS_WORLD_RECORDS,
    )];
    static SQUATTER_HOST: &[ProviderManifest] = &[manifest(
        "client.file.read",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    )];
    static UNKNOWN_INCLUDED: &[ProviderManifest] = &[manifest(
        "future.thing",
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    )];
    static UNKNOWN_EXCLUDED: &[ProviderManifest] = &[manifest(
        "future.thing",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    )];

    #[test]
    fn excluded_host_provider_is_enumerated_without_findings() {
        let audit = audit_registry(&ProviderRegistry::new(EXCLUDED_HOST));
        assert_eq!(audit.entries.len(), 1);
        let entry = audit.entries[0];
        assert_eq!(entry.name, "records.read");
        assert_eq!(entry.manifest_version, 1);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.side, ProviderSide::Host);
        assert_eq!(entry.class, CLASS_WORLD_RECORDS);
        assert!(!entry.in_default_ceiling);
        assert_eq!(audit.in_default_ceiling().count(), 0);
        assert!(audit.findings.is_empty());
    }

    #[test]
    fn included_host_provider_is_flagged_included_at_entry() {
        let audit = audit_registry(&ProviderRegistry::new(INCLUDED_HOST));
        assert_eq!(audit.entries.len(), 1);
        assert!(audit.entries[0].in_default_ceiling);
        assert_eq!(audit.in_default_ceiling().count(), 1);
        assert_eq!(
            audit.findings,
            vec![CeilingAuditFinding::IncludedAtEntry { name: "chat.say" }]
        );
    }

    #[test]
    fn included_client_provider_is_flagged_for_entry_and_side_contract() {
        let audit = audit_registry(&ProviderRegistry::new(INCLUDED_CLIENT));
        assert_eq!(audit.findings.len(), 2);
        assert!(
            audit
                .findings
                .contains(&CeilingAuditFinding::IncludedAtEntry {
                    name: "client.notify",
                })
        );
        assert!(matches!(
            audit.findings_for("client.notify").nth(1),
            Some(CeilingAuditFinding::SideContractViolation {
                name: "client.notify",
                ..
            })
        ));
    }

    #[test]
    fn host_squatter_in_the_client_namespace_is_flagged_without_entry_flag() {
        let audit = audit_registry(&ProviderRegistry::new(SQUATTER_HOST));
        assert_eq!(audit.findings.len(), 1);
        assert!(matches!(
            audit.findings[0],
            CeilingAuditFinding::SideContractViolation {
                name: "client.file.read",
                ..
            }
        ));
    }

    #[test]
    fn unknown_class_is_flagged_only_inside_a_default_ceiling() {
        let included = audit_registry(&ProviderRegistry::new(UNKNOWN_INCLUDED));
        assert!(
            included
                .findings
                .contains(&CeilingAuditFinding::UndescribableInDefaultCeiling {
                    name: "future.thing"
                })
        );
        let excluded = audit_registry(&ProviderRegistry::new(UNKNOWN_EXCLUDED));
        assert!(excluded.findings.is_empty());
    }

    #[test]
    fn shipped_catalog_audit_covers_every_entry_and_flags_exactly_the_default_ceiling() {
        let audit = audit_default_registry();
        assert_eq!(audit.entries.len(), PROVIDER_REGISTRY.entries().len());
        // Every Included-at-entry finding names a provider in the
        // default ceiling, and every provider in the default ceiling
        // is flagged: the finding set is exactly the default ceiling.
        let flagged: BTreeSet<String> = audit
            .findings
            .iter()
            .filter_map(|finding| match finding {
                CeilingAuditFinding::IncludedAtEntry { name } => Some((*name).to_owned()),
                _ => None,
            })
            .collect();
        assert_eq!(flagged, PROVIDER_REGISTRY.default_ceiling_names());
        assert_eq!(
            audit.in_default_ceiling().count(),
            PROVIDER_REGISTRY.default_ceiling_names().len()
        );
        // The shipped catalog satisfies the F13.7 side contract (the
        // world_caps conformance fixtures enforce the same fact), so
        // the audit raises no side-contract findings against it.
        assert!(
            !audit.findings.iter().any(|finding| matches!(
                finding,
                CeilingAuditFinding::SideContractViolation { .. }
            )),
            "shipped catalog must not carry side-contract findings: {:?}",
            audit.findings
        );
    }

    static PURE_INCLUDED: &[ProviderManifest] = &[manifest(
        "Screen",
        DefaultCeiling::Included,
        ProviderSide::Host,
        crate::cap_class::CLASS_NONE,
    )];

    #[test]
    fn pure_only_registry_passes_l1_purity_ceiling_without_purity_findings() {
        let audit = audit_registry_with_purity_ceiling(
            &ProviderRegistry::new(PURE_INCLUDED),
            PurityLevel::L1Pure,
        );
        assert_eq!(audit.entries[0].min_purity_level, PurityLevel::L1Pure);
        assert_eq!(audit.effective_default_purity_level(), PurityLevel::L1Pure);
        assert_eq!(audit.purity_findings().count(), 0);
    }

    #[test]
    fn shipped_catalog_purity_ceiling_flags_speech_synthesize_and_non_l1_defaults() {
        let audit_l4 = audit_default_registry_with_purity_ceiling(PurityLevel::L4GraphContained);
        assert_eq!(
            audit_l4.effective_default_purity_level(),
            PurityLevel::UnscopedImpure
        );
        let purity_l4: Vec<CeilingAuditFinding> = audit_l4.purity_findings().copied().collect();
        assert_eq!(
            purity_l4,
            vec![
                CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
                    name: "speech.synthesize",
                },
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline {
                    name: "speech.synthesize",
                    min_level: PurityLevel::UnscopedImpure,
                },
            ]
        );

        let audit_l1 = audit_default_registry_with_purity_ceiling(PurityLevel::L1Pure);
        let breaks_l1: Vec<&'static str> = audit_l1
            .purity_findings()
            .filter_map(|f| match f {
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
                _ => None,
            })
            .collect();
        assert_eq!(breaks_l1.len(), 23);
        assert!(breaks_l1.contains(&"chat.say"));
        assert!(breaks_l1.contains(&"time.now"));
        assert!(breaks_l1.contains(&"speech.synthesize"));
        assert!(breaks_l1.contains(&"terminal.sandboxed"));
        assert!(!breaks_l1.contains(&"Screen"));

        // Even when caller asks for UnscopedImpure ceiling, UnscopedImpureInDefaultCeiling still fires.
        let audit_top = audit_default_registry_with_purity_ceiling(PurityLevel::UnscopedImpure);
        assert!(audit_top.purity_findings().any(|f| matches!(
            f,
            CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
                name: "speech.synthesize"
            }
        )));
    }

    #[test]
    fn audit_declared_purity_enforces_lattice_and_fails_closed_on_unknowns() {
        let clean = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[
                ("Screen", PurityLevel::L1Pure),
                ("time.now", PurityLevel::L3JournalPure),
                ("chat.say", PurityLevel::L4GraphContained),
                ("http.fetch", PurityLevel::L5FetchImpure),
            ],
        );
        assert_eq!(clean, Vec::new());

        let violations = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[
                ("http.fetch", PurityLevel::L4GraphContained),
                ("*", PurityLevel::UnscopedImpure),
                ("<unknown>", PurityLevel::UnscopedImpure),
                ("RegistryProbe", PurityLevel::UnscopedImpure),
                ("unregistered.provider", PurityLevel::UnscopedImpure),
            ],
        );
        assert_eq!(violations.len(), 5);
        assert_eq!(
            violations[0],
            CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name: "http.fetch",
                declared: PurityLevel::L4GraphContained,
                derived: PurityLevel::L5FetchImpure,
            }
        );
        for finding in &violations[1..] {
            assert!(finding.is_purity_finding());
            assert!(matches!(
                finding,
                CeilingAuditFinding::PurityLevelExceedsDeclaration {
                    derived: PurityLevel::UnscopedImpure,
                    ..
                }
            ));
        }
    }
}
