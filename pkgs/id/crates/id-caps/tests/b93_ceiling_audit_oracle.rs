#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

#[test]
fn audit_default_registry_covers_every_catalog_entry_with_no_side_violations() {
    let audit = audit_default_registry();
    assert_eq!(audit.entries.len(), PROVIDER_REGISTRY.entries().len());
    assert!(
        !audit
            .findings
            .iter()
            .any(|f| matches!(f, CeilingAuditFinding::SideContractViolation { .. }))
    );
    assert!(
        !audit
            .findings
            .iter()
            .any(|f| matches!(f, CeilingAuditFinding::UndescribableInDefaultCeiling { .. }))
    );
}

#[test]
fn audit_default_registry_with_purity_ceiling_reports_purity_findings() {
    let strict = audit_default_registry_with_purity_ceiling(PurityLevel::L1Pure);
    let effective = strict.effective_default_purity_level();
    assert_eq!(effective, PurityLevel::UnscopedImpure);
    assert!(strict.purity_findings().count() > 0);
    let relaxed = audit_default_registry_with_purity_ceiling(effective);
    assert!(relaxed.purity_findings().any(|f| matches!(
        f,
        CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
            name: "speech.synthesize"
        }
    )));
    assert!(
        !relaxed
            .purity_findings()
            .any(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
    );
}

#[test]
fn audit_declared_purity_fails_closed_for_unknown_and_wildcard_names() {
    let findings = audit_declared_purity(
        &PROVIDER_REGISTRY,
        &[
            ("*", PurityLevel::L6GathererPipeline),
            ("<unknown>", PurityLevel::L6GathererPipeline),
            ("nonexistent.provider", PurityLevel::L6GathererPipeline),
        ],
    );
    assert_eq!(findings.len(), 3);
    for finding in &findings {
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
