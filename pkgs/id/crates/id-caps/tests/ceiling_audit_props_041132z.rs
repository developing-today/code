#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_caps::ceiling_audit`.
//!
//! Verifies monotonicity/antitonicity of purity-ceiling findings across the
//! 7-level `PurityLevel` lattice, fail-closed `UnscopedImpure` enforcement,
//! `audit_declared_purity` lattice and sentinel handling, and sub-registry
//! enumeration / `effective_default_purity_level` join invariants.

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
    audit_registry_with_purity_ceiling,
};
use id_caps::world_caps::{DefaultCeiling, PROVIDER_REGISTRY, ProviderRegistry, PurityLevel};
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_sentinel_name() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("*"),
        Just("<unknown>"),
        Just("RegistryProbe"),
        Just("unregistered.provider.probe"),
    ]
}

proptest! {
    #[test]
    fn purity_ceiling_findings_are_antitone_and_fail_closed_on_unscoped(
        a in arb_purity_level(),
        b in arb_purity_level(),
    ) {
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        let base = audit_default_registry();
        let audit_low = audit_default_registry_with_purity_ceiling(low);
        let audit_high = audit_default_registry_with_purity_ceiling(high);

        // Entries and base non-purity findings are preserved identically.
        prop_assert_eq!(&audit_low.entries, &base.entries);
        prop_assert_eq!(&audit_high.entries, &base.entries);
        prop_assert_eq!(&audit_low.findings[..base.findings.len()], base.findings.as_slice());
        prop_assert_eq!(&audit_high.findings[..base.findings.len()], base.findings.as_slice());

        // Raising the allowed ceiling never increases purity findings.
        prop_assert!(audit_high.purity_findings().count() <= audit_low.purity_findings().count());

        // Every baseline-break finding strictly exceeds the chosen threshold.
        for finding in audit_low.purity_findings() {
            prop_assert!(finding.is_purity_finding());
            if let CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { min_level, .. } = finding {
                prop_assert!(*min_level > low);
            }
        }

        // Every default-ceiling UnscopedImpure entry is ALWAYS flagged even at high == UnscopedImpure.
        let expected_unscoped = base
            .in_default_ceiling()
            .filter(|e| e.min_purity_level == PurityLevel::UnscopedImpure)
            .count();
        let actual_unscoped = audit_high
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }))
            .count();
        prop_assert_eq!(actual_unscoped, expected_unscoped);
    }

    #[test]
    fn declared_purity_matches_lattice_order_for_registered_providers(
        pairs in prop::collection::vec((0usize..200, arb_purity_level()), 0..=12),
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        let declarations: Vec<(&'static str, PurityLevel)> = pairs
            .into_iter()
            .map(|(idx, declared)| (entries[idx % entries.len()].name, declared))
            .collect();

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &declarations);
        let expected: Vec<CeilingAuditFinding> = declarations
            .iter()
            .filter_map(|&(name, declared)| {
                let derived = PROVIDER_REGISTRY.min_purity_level_for_name(name);
                if derived > declared || !derived.is_certified() {
                    Some(CeilingAuditFinding::PurityLevelExceedsDeclaration {
                        name,
                        declared,
                        derived,
                    })
                } else {
                    None
                }
            })
            .collect();

        prop_assert_eq!(findings, expected);
    }

    #[test]
    fn declared_purity_fails_closed_for_sentinel_and_unregistered_names(
        name in arb_sentinel_name(),
        declared in arb_purity_level(),
    ) {
        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(name, declared)]);
        prop_assert_eq!(findings.len(), 1);
        let finding = findings[0];
        prop_assert!(finding.is_purity_finding());
        prop_assert_eq!(finding.provider_name(), name);
        prop_assert_eq!(
            finding,
            CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name,
                declared,
                derived: PurityLevel::UnscopedImpure,
            }
        );
    }

    #[test]
    fn sub_registry_audit_preserves_counts_effective_purity_and_filtering(
        raw_a in 0usize..200,
        raw_b in 0usize..200,
        threshold in arb_purity_level(),
    ) {
        let all = PROVIDER_REGISTRY.entries();
        let len = all.len();
        let i = raw_a % (len + 1);
        let j = raw_b % (len + 1);
        let (start, end) = if i <= j { (i, j) } else { (j, i) };
        let slice = &all[start..end];
        let sub_reg = ProviderRegistry::new(slice);

        let audit = audit_registry(&sub_reg);
        prop_assert_eq!(audit.entries.len(), slice.len());
        prop_assert_eq!(audit.purity_findings().count(), 0);

        let expected_included = slice
            .iter()
            .filter(|m| m.default_ceiling == DefaultCeiling::Included)
            .count();
        prop_assert_eq!(audit.in_default_ceiling().count(), expected_included);

        let expected_join = slice
            .iter()
            .filter(|m| m.default_ceiling == DefaultCeiling::Included)
            .fold(PurityLevel::L1Pure, |acc, m| acc.join(m.min_purity_level()));
        prop_assert_eq!(audit.effective_default_purity_level(), expected_join);

        let with_purity = audit_registry_with_purity_ceiling(&sub_reg, threshold);
        for entry in &with_purity.entries {
            let direct: Vec<CeilingAuditFinding> =
                with_purity.findings_for(entry.name).copied().collect();
            let filtered: Vec<CeilingAuditFinding> = with_purity
                .findings
                .iter()
                .copied()
                .filter(|f| f.provider_name() == entry.name)
                .collect();
            prop_assert_eq!(direct, filtered);
        }
    }
}
