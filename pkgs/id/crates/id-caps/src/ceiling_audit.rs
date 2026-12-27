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
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderManifest, ProviderRegistry,
    ProviderSide,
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
}

impl CeilingAuditFinding {
    /// The provider name every finding variant is about.
    #[must_use]
    pub const fn provider_name(&self) -> &'static str {
        match self {
            Self::IncludedAtEntry { name }
            | Self::SideContractViolation { name, .. }
            | Self::UndescribableInDefaultCeiling { name } => name,
        }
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
        entries.push(CeilingAuditEntry {
            name: manifest.name,
            manifest_version: manifest.version,
            kind: manifest.kind,
            side: manifest.side,
            class: manifest.class,
            default_ceiling: manifest.default_ceiling,
            in_default_ceiling,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap_class::{CLASS_CHAT_WRITE, CLASS_WORLD_RECORDS};
    use crate::world_caps::{ArgumentSchema, RequiredScope};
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
}
