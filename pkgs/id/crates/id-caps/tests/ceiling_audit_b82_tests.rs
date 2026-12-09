#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::ceiling_audit::{
    audit_default_registry, audit_registry,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn default_registry_audit_matches_explicit_provider_registry() {
    let a = audit_default_registry();
    let b = audit_registry(&PROVIDER_REGISTRY);
    assert_eq!(a.entries.len(), b.entries.len());
    assert_eq!(a.findings.len(), b.findings.len());
    assert!(!a.entries.is_empty());
}

#[test]
fn in_default_ceiling_subset_and_effective_purity() {
    let audit = audit_default_registry();
    let default_count = audit.in_default_ceiling().count();
    assert!(default_count <= audit.entries.len());
    let _level = audit.effective_default_purity_level();
}

#[test]
fn findings_accessors_are_consistent() {
    let audit = audit_default_registry();
    for finding in &audit.findings {
        let name = finding.provider_name();
        assert!(!name.is_empty());
        assert!(audit.findings_for(name).next().is_some());
    }
    let purity_count = audit.purity_findings().count();
    let manual_count = audit
        .findings
        .iter()
        .filter(|f| f.is_purity_finding())
        .count();
    assert_eq!(purity_count, manual_count);
}
