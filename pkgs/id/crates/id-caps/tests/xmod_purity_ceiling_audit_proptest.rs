#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `world_caps::purity` and
//! `ceiling_audit`.
//!
//! Covers:
//! - `PurityLevel` lattice laws (`join` commutativity, associativity, idempotence, monotonicity)
//!   and `wire_name` / JSON serde round-trips.
//! - Monotonicity of `audit_default_registry_with_purity_ceiling` with respect to threshold.
//! - Exact agreement between `audit_declared_purity` and `PROVIDER_REGISTRY.min_purity_level_for_name`.
//! - Fail-closed behavior of `audit_declared_purity` for unknown/wildcard/probe provider names.
//! - Consistency of `CeilingAuditEntry::min_purity_level` with `to_legacy_class`.

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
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
    (0usize..ALL_PURITY_LEVELS.len()).prop_map(|i| ALL_PURITY_LEVELS[i])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_purity_level_lattice_laws_and_wire_round_trip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Lattice laws for join.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        // Ordinal monotonicity.
        prop_assert!(a.join(b).ordinal() >= a.ordinal());
        prop_assert!(a.join(b).ordinal() >= b.ordinal());
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);

        // Wire name and JSON round-trip.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        let encoded = serde_json::to_string(&a).unwrap();
        let decoded: PurityLevel = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn prop_ceiling_audit_monotone_in_purity_threshold(
        p1 in arb_purity_level(),
        p2 in arb_purity_level(),
    ) {
        let (low, high) = if p1 <= p2 { (p1, p2) } else { (p2, p1) };
        let audit_low = audit_default_registry_with_purity_ceiling(low);
        let audit_high = audit_default_registry_with_purity_ceiling(high);

        let breaks_low: Vec<&'static str> = audit_low
            .purity_findings()
            .filter_map(|f| match f {
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
                _ => None,
            })
            .collect();
        let breaks_high: Vec<&'static str> = audit_high
            .purity_findings()
            .filter_map(|f| match f {
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
                _ => None,
            })
            .collect();

        // Relaxing the ceiling threshold can never introduce new baseline-break findings.
        prop_assert!(breaks_high.len() <= breaks_low.len());
        for name in &breaks_high {
            prop_assert!(breaks_low.contains(name));
        }

        // At or above effective default purity, zero baseline-break findings remain.
        let effective = audit_low.effective_default_purity_level();
        if high >= effective {
            prop_assert!(breaks_high.is_empty());
        }
    }

    #[test]
    fn prop_audit_declared_purity_matches_registry_monotonicity(
        entry_idx in 0usize..PROVIDER_REGISTRY.entries().len(),
        declared in arb_purity_level(),
    ) {
        let entry = &PROVIDER_REGISTRY.entries()[entry_idx];
        let derived = PROVIDER_REGISTRY.min_purity_level_for_name(entry.name);
        prop_assert_eq!(derived, entry.min_purity_level());

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(entry.name, declared)]);
        if derived <= declared && derived.is_certified() {
            prop_assert!(findings.is_empty());
        } else {
            prop_assert_eq!(
                findings.clone(),
                vec![CeilingAuditFinding::PurityLevelExceedsDeclaration {
                    name: entry.name,
                    declared,
                    derived,
                }]
            );
            prop_assert!(findings[0].is_purity_finding());
            prop_assert_eq!(findings[0].provider_name(), entry.name);
        }
    }

    #[test]
    fn prop_audit_declared_purity_fails_closed_for_unknown_names(
        declared in arb_purity_level(),
        sentinel_idx in 0usize..4,
    ) {
        const SENTINELS: [&str; 4] = ["*", "<unknown>", "RegistryProbe", "unregistered.cap.v1"];
        let name = SENTINELS[sentinel_idx];
        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(name, declared)]);
        prop_assert_eq!(
            findings,
            vec![CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name,
                declared,
                derived: PurityLevel::UnscopedImpure,
            }]
        );
    }

    #[test]
    fn prop_audit_entry_min_purity_matches_registry_and_legacy_class(
        entry_idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        let audit = audit_default_registry();
        prop_assert_eq!(audit.entries.len(), PROVIDER_REGISTRY.entries().len());
        let entry = &audit.entries[entry_idx];
        prop_assert_eq!(
            entry.min_purity_level,
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name)
        );
        prop_assert_eq!(
            entry.min_purity_level.to_legacy_class().is_pure(),
            entry.min_purity_level == PurityLevel::L1Pure
        );
    }
}
