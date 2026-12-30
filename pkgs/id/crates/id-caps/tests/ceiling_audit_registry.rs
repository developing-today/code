#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::ceiling_audit::{
    audit_declared_purity, audit_default_registry, audit_default_registry_with_purity_ceiling,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

#[test]
fn default_registry_audit_covers_all_entries_and_default_ceiling() {
    let audit = audit_default_registry();
    assert_eq!(audit.entries.len(), PROVIDER_REGISTRY.entries().len());
    assert!(audit.in_default_ceiling().count() > 0);

    let level = audit.effective_default_purity_level();
    let strict = audit_default_registry_with_purity_ceiling(PurityLevel::L1Pure);
    assert_eq!(strict.entries.len(), audit.entries.len());
    if level > PurityLevel::L1Pure {
        assert!(strict.purity_findings().count() > 0);
    }
}

#[test]
fn audit_declared_purity_checks_provider_declarations() {
    let first = PROVIDER_REGISTRY.entries()[0].name;
    let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(first, PurityLevel::L1Pure)]);
    for finding in &findings {
        assert_eq!(finding.provider_name(), first);
        assert!(finding.is_purity_finding());
    }
}
