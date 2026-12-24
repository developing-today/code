//! Property-based tests for `id_caps::ceiling_audit` default-ceiling auditing,
//! purity-ceiling monotonicity, declared-purity verification, and finding
//! filtering invariants.

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(ALL_PURITY_LEVELS.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_default_registry_audit_matches_explicit_and_computes_effective_purity(
        _unit in Just(()),
    ) {
        let default_audit = audit_default_registry();
        let explicit_audit = audit_registry(&PROVIDER_REGISTRY);
        prop_assert_eq!(&default_audit, &explicit_audit);
        prop_assert_eq!(default_audit.entries.len(), PROVIDER_REGISTRY.entries().len());

        let expected_effective = default_audit
            .in_default_ceiling()
            .map(|e| e.min_purity_level)
            .max()
            .unwrap_or(PurityLevel::L1Pure);
        prop_assert_eq!(default_audit.effective_default_purity_level(), expected_effective);

        for entry in default_audit.in_default_ceiling() {
            prop_assert!(entry.in_default_ceiling);
            prop_assert!(!entry.name.is_empty());
            prop_assert!(!entry.class.is_empty());
        }
    }

    #[test]
    fn prop_purity_ceiling_findings_are_monotonically_non_increasing(
        a in arb_purity_level(),
        b in arb_purity_level(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        prop_assert_eq!(audit_lo.entries.len(), audit_hi.entries.len());
        prop_assert!(audit_lo.purity_findings().count() >= audit_hi.purity_findings().count());

        for finding in audit_lo.purity_findings() {
            prop_assert!(finding.is_purity_finding());
            prop_assert!(!finding.provider_name().is_empty());
        }
    }

    #[test]
    fn prop_findings_for_matches_exact_provider_subset(
        ceiling in arb_purity_level(),
        idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        let audit = audit_default_registry_with_purity_ceiling(ceiling);
        let target_name = PROVIDER_REGISTRY.entries()[idx].name;
        let filtered: Vec<&CeilingAuditFinding> = audit.findings_for(target_name).collect();
        let expected: Vec<&CeilingAuditFinding> = audit
            .findings
            .iter()
            .filter(|f| f.provider_name() == target_name)
            .collect();
        prop_assert_eq!(filtered, expected);
    }

    #[test]
    fn prop_audit_declared_purity_flags_only_underdeclared_or_uncertified(
        idx in 0usize..PROVIDER_REGISTRY.entries().len(),
        declared in arb_purity_level(),
    ) {
        let name = PROVIDER_REGISTRY.entries()[idx].name;
        let derived = PROVIDER_REGISTRY.min_purity_level_for_name(name);
        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(name, declared)]);

        let should_flag = derived > declared || !derived.is_certified();
        prop_assert_eq!(!findings.is_empty(), should_flag);
        for f in &findings {
            prop_assert_eq!(f.provider_name(), name);
            prop_assert!(f.is_purity_finding());
        }
    }

    #[test]
    fn prop_audit_declared_purity_fails_closed_on_unknown_provider(
        declared in arb_purity_level(),
    ) {
        let findings = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("nonexistent.provider.135327z", declared)],
        );
        prop_assert_eq!(findings.len(), 1);
        prop_assert_eq!(findings[0].provider_name(), "nonexistent.provider.135327z");
        prop_assert!(findings[0].is_purity_finding());
    }
}
