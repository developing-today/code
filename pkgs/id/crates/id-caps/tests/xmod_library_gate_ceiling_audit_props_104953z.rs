//! Cross-module property-based tests for `library_gate` and `ceiling_audit`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T10:49:53Z
//! - Run timestamp (America/Chicago): 2026-12-27T04:49:53-06:00
//! - Randomization seed: Gemini|2026-12-27T10:49:53Z|2026-12-27T04:49:53-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn purity_level_strategy() -> impl Strategy<Value = PurityLevel> {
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

fn make_record(requirements: Vec<PlatformRequirement>) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_owned(),
        library_name: "audit-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:104953z".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/platform-audit".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn registered_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect()
}

fn name_subset_strategy() -> impl Strategy<Value = Vec<&'static str>> {
    let all = registered_names();
    let len = all.len().max(1);
    prop::collection::btree_set(0usize..len, 1..=6).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| all.get(i).copied())
            .collect()
    })
}

proptest! {
    #[test]
    fn ceiling_audit_purity_threshold_is_monotone(
        a in purity_level_strategy(),
        b in purity_level_strategy(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let base = audit_default_registry();
        prop_assert_eq!(base.entries.len(), PROVIDER_REGISTRY.entries().len());

        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);
        prop_assert_eq!(
            audit_lo.effective_default_purity_level(),
            audit_hi.effective_default_purity_level()
        );

        let breaks_lo = audit_lo
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .findings
            .iter()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_hi <= breaks_lo);
    }

    #[test]
    fn audit_declared_purity_fails_closed_on_sentinels(declared in purity_level_strategy()) {
        for sentinel in ["*", "<unknown>", "RegistryProbe"] {
            let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(sentinel, declared)]);
            prop_assert_eq!(findings.len(), 1);
            prop_assert!(matches!(
                findings[0],
                CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }
            ), "expected CeilingAuditFinding::PurityLevelExceedsDeclaration");
            prop_assert!(findings[0].is_purity_finding());
        }
    }

    #[test]
    fn library_gate_uncertified_used_set_always_refuses(
        req_names in name_subset_strategy(),
    ) {
        let reqs: Vec<PlatformRequirement> = req_names
            .iter()
            .map(|&name| PlatformRequirement {
                name: name.to_owned(),
                version_pin: None,
            })
            .collect();
        let set: BTreeSet<String> = req_names.iter().map(|&s| s.to_owned()).collect();
        let rec = make_record(reqs);
        let inputs = GateInputs {
            platform_surface: set.clone(),
            world_requested: set,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        match &verdict.outcome {
            GateOutcome::Refused(failures) => {
                prop_assert!(failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }
        let diag = verdict.diagnostic.expect("refused import must emit diagnostic");
        prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    }

    #[test]
    fn library_gate_exhaustive_missing_surface_and_request(
        req_names in name_subset_strategy(),
    ) {
        let reqs: Vec<PlatformRequirement> = req_names
            .iter()
            .map(|&name| PlatformRequirement {
                name: name.to_owned(),
                version_pin: None,
            })
            .collect();
        let rec = make_record(reqs);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let expected: BTreeSet<String> = req_names.iter().map(|&s| s.to_owned()).collect();
        match &verdict.outcome {
            GateOutcome::Refused(failures) => {
                let not_on_platform = failures
                    .iter()
                    .find(|f| f.subreason == GateSubreason::NotOnPlatform)
                    .expect("missing platform_surface must emit NotOnPlatform");
                let actual_platform: BTreeSet<String> =
                    not_on_platform.excess.iter().map(|e| e.name.clone()).collect();
                prop_assert_eq!(actual_platform, expected.clone());

                let not_requested = failures
                    .iter()
                    .find(|f| f.subreason == GateSubreason::NotRequested)
                    .expect("missing world_requested must emit NotRequested");
                let actual_req: BTreeSet<String> =
                    not_requested.excess.iter().map(|e| e.name.clone()).collect();
                prop_assert_eq!(actual_req, expected);
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }
    }

    #[test]
    fn cross_module_default_ceiling_subset_accepted_by_library_gate(
        pick_mask in prop::collection::vec(any::<bool>(), 1..=32),
    ) {
        let audit = audit_registry(&PROVIDER_REGISTRY);
        let default_names: Vec<&'static str> = audit
            .in_default_ceiling()
            .map(|entry| entry.name)
            .collect();
        prop_assume!(!default_names.is_empty());

        let mut selected: Vec<&'static str> = default_names
            .iter()
            .enumerate()
            .filter_map(|(i, &name)| pick_mask.get(i % pick_mask.len()).copied().unwrap_or(false).then_some(name))
            .collect();
        if selected.is_empty() {
            selected.push(default_names[0]);
        }

        let reqs: Vec<PlatformRequirement> = selected
            .iter()
            .map(|&name| PlatformRequirement {
                name: name.to_owned(),
                version_pin: None,
            })
            .collect();
        let default_set: BTreeSet<String> = default_names.iter().map(|&s| s.to_owned()).collect();
        let discovered: BTreeSet<String> = selected.iter().map(|&s| s.to_owned()).collect();

        let rec = make_record(reqs);
        let inputs = GateInputs {
            platform_surface: default_set.clone(),
            world_requested: default_set,
            discovered_used: discovered,
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());
    }
}
