#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::ceiling_audit::{
    audit_declared_purity, audit_default_registry, audit_default_registry_with_purity_ceiling,
    audit_registry,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn default_registry_audit_populates_entries_and_matches_explicit_registry() {
    let default_audit = audit_default_registry();
    let explicit_audit = audit_registry(&PROVIDER_REGISTRY);
    assert_eq!(default_audit, explicit_audit);
    assert!(!default_audit.entries.is_empty());
}

#[test]
fn in_default_ceiling_iterator_only_yields_included_entries() {
    let audit = audit_default_registry();
    for entry in audit.in_default_ceiling() {
        assert!(entry.in_default_ceiling);
        assert!(!entry.name.is_empty());
        assert!(!entry.class.is_empty());
    }
}

#[test]
fn purity_ceiling_audit_and_empty_declared_purity_succeed() {
    let audit = audit_default_registry();
    let effective = audit.effective_default_purity_level();
    let bounded = audit_default_registry_with_purity_ceiling(effective);
    assert_eq!(bounded.entries.len(), audit.entries.len());

    let declared_findings = audit_declared_purity(&PROVIDER_REGISTRY, &[]);
    assert!(declared_findings.is_empty());
}
