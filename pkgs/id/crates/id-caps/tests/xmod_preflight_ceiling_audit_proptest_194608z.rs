//! Cross-module property tests for `preflight` and `ceiling_audit`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T19:46:08Z (America/Chicago: 2026-12-25T13:46:08-06:00)
//! - Seed: Gemini|2026-12-25T19:46:08Z|2026-12-25T13:46:08-06:00
//! - Slice: `preflight.rs` (#02) x `ceiling_audit.rs` (#03)

use std::collections::BTreeSet;

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const ALL_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop::sample::select(ALL_LEVELS.to_vec())
}

fn arb_unregistered_name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "*",
        "<unknown>",
        "RegistryProbe",
        "unregistered.cap.alpha",
        "unregistered.cap.beta",
        "custom.vendor.sensor",
    ])
}

proptest! {
    #[test]
    fn default_ceiling_entries_pass_matching_preflight_and_purity_ceiling_is_monotone(
        level_a in arb_purity_level(),
        level_b in arb_purity_level(),
    ) {
        let audit = audit_default_registry();
        let default_names: BTreeSet<String> = audit
            .in_default_ceiling()
            .map(|entry| entry.name.to_owned())
            .collect();

        let declared = DeclaredSide {
            capabilities: default_names.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: default_names.clone(),
            certified: true,
        };
        let offered = OfferedSide {
            capabilities: default_names,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(report.passes());
        prop_assert_eq!(report.blocking().count(), 0);

        let expected_join = audit
            .in_default_ceiling()
            .fold(PurityLevel::L1Pure, |acc, entry| acc.join(entry.min_purity_level));
        prop_assert_eq!(audit.effective_default_purity_level(), expected_join);

        let (lo, hi) = if level_a <= level_b {
            (level_a, level_b)
        } else {
            (level_b, level_a)
        };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo = audit_lo
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_hi <= breaks_lo);
    }

    #[test]
    fn uncertified_scan_and_unregistered_purity_declarations_fail_closed(
        unknown_name in arb_unregistered_name(),
        declared_level in arb_purity_level(),
    ) {
        let mut caps = BTreeSet::new();
        caps.insert("Key".to_owned());

        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: caps.clone(),
            certified: false,
        };
        let offered = OfferedSide {
            capabilities: caps,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(!report.passes());
        prop_assert!(
            report
                .blocking()
                .any(|d| d.kind == DisagreementKind::ScanUncertified)
        );

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(unknown_name, declared_level)]);
        prop_assert_eq!(findings.len(), 1);
        prop_assert!(findings[0].is_purity_finding());
        prop_assert_eq!(findings[0].provider_name(), unknown_name);
    }

    #[test]
    fn over_declaration_is_non_blocking_and_compound_disclosure_is_advisory(
        include_fs in any::<bool>(),
        include_http in any::<bool>(),
        extra_declared_idx in 0usize..8,
    ) {
        let audit = audit_default_registry();
        let extra_cap = audit
            .entries
            .get(extra_declared_idx % audit.entries.len().max(1))
            .map_or("Key", |entry| entry.name)
            .to_owned();

        let mut offered_caps = BTreeSet::new();
        offered_caps.insert(extra_cap.clone());
        let mut declared_caps = BTreeSet::new();
        declared_caps.insert(extra_cap);
        let mut scanned_caps = BTreeSet::new();

        if include_fs {
            offered_caps.insert("fs.scoped".to_owned());
            declared_caps.insert("fs.scoped".to_owned());
            scanned_caps.insert("fs.scoped".to_owned());
        }
        if include_http {
            offered_caps.insert("http.fetch".to_owned());
            declared_caps.insert("http.fetch".to_owned());
            scanned_caps.insert("http.fetch".to_owned());
        }

        let report = preflight(
            &DeclaredSide {
                capabilities: declared_caps,
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: scanned_caps,
                certified: true,
            },
            &OfferedSide {
                capabilities: offered_caps,
                components: BTreeSet::new(),
            },
        );

        prop_assert!(report.passes());
        let has_compound = report
            .disclosures
            .contains(&CompoundDisclosure::ScopedFsPlusHttp);
        prop_assert_eq!(has_compound, include_fs && include_http);
    }

    #[test]
    fn certified_registry_entries_pass_audit_when_declared_at_or_above_min_level(
        idx in 0usize..64,
        declared_level in arb_purity_level(),
    ) {
        let audit = audit_default_registry();
        if let Some(entry) = audit.entries.get(idx % audit.entries.len().max(1)) {
            let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(entry.name, declared_level)]);
            let should_flag = entry.min_purity_level > declared_level || !entry.min_purity_level.is_certified();
            prop_assert_eq!(!findings.is_empty(), should_flag);
        }
    }
}
