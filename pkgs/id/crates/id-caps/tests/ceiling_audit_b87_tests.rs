#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::ceiling_audit::{
    audit_default_registry, audit_default_registry_with_purity_ceiling,
};

#[test]
fn default_registry_audit_populates_entries_and_ceiling_subset() {
    let audit = audit_default_registry();
    assert!(!audit.entries.is_empty());

    let ceiling_count = audit.in_default_ceiling().count();
    assert!(ceiling_count <= audit.entries.len());
    for entry in audit.in_default_ceiling() {
        assert!(entry.in_default_ceiling);
        assert!(!entry.name.is_empty());
    }
}

#[test]
fn findings_for_unknown_provider_is_empty() {
    let audit = audit_default_registry();
    assert_eq!(audit.findings_for("nonexistent.provider.b87").count(), 0);
    for finding in &audit.findings {
        assert!(!finding.provider_name().is_empty());
    }
}

#[test]
fn purity_ceiling_audit_matches_effective_default_purity_level() {
    let base = audit_default_registry();
    let effective = base.effective_default_purity_level();
    let checked = audit_default_registry_with_purity_ceiling(effective);
    assert_eq!(checked.entries.len(), base.entries.len());
    assert_eq!(checked.purity_findings().count(), 0);
}
