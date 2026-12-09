#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::ceiling_audit::{
    audit_default_registry, audit_default_registry_with_purity_ceiling,
};
use id_caps::composition_purity::PurityLevel;

#[test]
fn default_registry_audit_populates_entries_and_has_no_findings() {
    let audit = audit_default_registry();
    assert!(!audit.entries.is_empty());
    assert!(
        audit.findings.is_empty(),
        "default registry should have zero audit findings: {:?}",
        audit.findings
    );
}

#[test]
fn default_ceiling_iterator_only_yields_in_default_ceiling_entries() {
    let audit = audit_default_registry();
    let in_ceiling: Vec<_> = audit.in_default_ceiling().collect();
    assert!(!in_ceiling.is_empty());
    assert!(in_ceiling.iter().all(|e| e.in_default_ceiling));
}

#[test]
fn purity_ceiling_audit_matches_effective_default_purity_level() {
    let base = audit_default_registry();
    let effective = base.effective_default_purity_level();
    let matching = audit_default_registry_with_purity_ceiling(effective);
    assert_eq!(matching.purity_findings().count(), 0);
    // Checking with Purest exercises the purity ceiling comparison deterministically.
    let strictest = audit_default_registry_with_purity_ceiling(PurityLevel::Pure);
    assert_eq!(strictest.entries.len(), base.entries.len());
}
