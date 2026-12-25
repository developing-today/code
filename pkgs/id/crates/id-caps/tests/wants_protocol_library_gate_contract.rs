//! Contract and property tests pinning `id_caps::library_gate` against
//! `WANTS_PROTOCOL.md` (`IMPORT_REQUIREMENT_UNMET`, all 7 `GateSubreason`
//! wire codes, subset checks 1–3, exhaustive sorted excess sets,
//! `UncertifiedUsedSet` fail-closed policy, `UnverifiedProvenance` gating,
//! `ResolutionRefused` passthrough, and `ImportDiagnostic` rendering).

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateFailure, GateInputs, GateOutcome, GateSubreason, GateVerdict, IMPORT_REQUIREMENT_UNMET,
    check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn req(name: &str, version_pin: Option<u32>) -> PlatformRequirement {
    PlatformRequirement {
        name: name.to_owned(),
        version_pin,
    }
}

fn make_record(
    requirements: Vec<PlatformRequirement>,
    declared_only: bool,
    checked_surface: Option<CheckedSurface>,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-alpha".to_owned(),
        library_name: "demo-lib".to_owned(),
        library_version: "1.2.0".to_owned(),
        manifest_hash: "blake3:deadbeef".to_owned(),
        source: if declared_only {
            ImportSource::Url {
                url: "https://example.invalid/demo-lib".to_owned(),
            }
        } else {
            ImportSource::Registry
        },
        declared_only,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface,
        outcome: ResolutionOutcome::Resolved,
    }
}

fn default_surface() -> Option<CheckedSurface> {
    Some(CheckedSurface {
        platform: "roc-world/platform-standard".to_owned(),
        catalog_version: "2026-12".to_owned(),
    })
}

fn make_inputs(platform: &[&str], requested: &[&str], discovered: &[&str]) -> GateInputs {
    GateInputs {
        platform_surface: platform.iter().map(|s| (*s).to_owned()).collect(),
        world_requested: requested.iter().map(|s| (*s).to_owned()).collect(),
        discovered_used: discovered.iter().map(|s| (*s).to_owned()).collect(),
        discovered_used_certified: true,
        require_checked: false,
    }
}

fn find_failure(verdict: &GateVerdict, subreason: GateSubreason) -> Option<&GateFailure> {
    match &verdict.outcome {
        GateOutcome::Refused(failures) => failures.iter().find(|f| f.subreason == subreason),
        GateOutcome::Accepted | GateOutcome::ResolutionRefused(_) => None,
    }
}

#[test]
fn diagnostic_code_and_all_seven_subreason_wire_names_are_stable_and_distinct() {
    assert_eq!(IMPORT_REQUIREMENT_UNMET, "import_requirement_unmet");

    let all_subreasons = [
        (GateSubreason::NotOnPlatform, "not_on_platform"),
        (GateSubreason::NotRequested, "not_requested"),
        (GateSubreason::UnknownRequirement, "unknown_requirement"),
        (GateSubreason::VersionMismatch, "version_mismatch"),
        (GateSubreason::DeclarationMismatch, "declaration_mismatch"),
        (GateSubreason::UncertifiedUsedSet, "uncertified_used_set"),
        (GateSubreason::UnverifiedProvenance, "unverified_provenance"),
    ];

    let mut seen = BTreeSet::new();
    for (subreason, expected) in all_subreasons {
        assert_eq!(subreason.as_str(), expected);
        assert!(seen.insert(expected));
    }
    assert_eq!(seen.len(), 7);
}

#[test]
fn resolution_refusal_short_circuits_with_no_import_diagnostic() {
    let mut rec = make_record(vec![req("nonexistent.cap", None)], true, default_surface());
    rec.outcome = ResolutionOutcome::Refused(ResolutionRefusal::Cycle {
        cycle: vec!["demo-lib".to_owned()],
    });
    let mut gate = make_inputs(&[], &[], &[]);
    gate.discovered_used_certified = false;
    gate.require_checked = true;

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);
    assert!(matches!(
        verdict.outcome,
        GateOutcome::ResolutionRefused(ResolutionRefusal::Cycle { .. })
    ));
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn unknown_and_version_mismatched_requirements_are_partitioned_from_subset_checks() {
    let rec = make_record(
        vec![
            req("no.such.cap", None),
            req("time.now", Some(999)),
            req("records.read", None),
        ],
        false,
        default_surface(),
    );
    let gate = make_inputs(&[], &[], &[]);
    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);

    let Some(unknown) = find_failure(&verdict, GateSubreason::UnknownRequirement) else {
        assert!(find_failure(&verdict, GateSubreason::UnknownRequirement).is_some());
        return;
    };
    assert_eq!(unknown.excess.len(), 1);
    assert_eq!(unknown.excess[0].name, "no.such.cap");

    let Some(mismatched) = find_failure(&verdict, GateSubreason::VersionMismatch) else {
        assert!(find_failure(&verdict, GateSubreason::VersionMismatch).is_some());
        return;
    };
    assert_eq!(mismatched.excess.len(), 1);
    assert_eq!(mismatched.excess[0].name, "time.now");
    assert!(mismatched.excess[0].detail.contains("999"));

    // Only eligible requirements participate in NotOnPlatform and NotRequested.
    let Some(not_on_platform) = find_failure(&verdict, GateSubreason::NotOnPlatform) else {
        assert!(find_failure(&verdict, GateSubreason::NotOnPlatform).is_some());
        return;
    };
    assert_eq!(not_on_platform.excess.len(), 1);
    assert_eq!(not_on_platform.excess[0].name, "records.read");

    let Some(not_requested) = find_failure(&verdict, GateSubreason::NotRequested) else {
        assert!(find_failure(&verdict, GateSubreason::NotRequested).is_some());
        return;
    };
    assert_eq!(not_requested.excess.len(), 1);
    assert_eq!(not_requested.excess[0].name, "records.read");
}

#[test]
fn diagnostic_display_handles_unspecified_surface_empty_requested_and_multiple_failures() {
    let rec = make_record(
        vec![req("time.now", None), req("chat.say", None)],
        true,
        None,
    );
    let mut gate = make_inputs(&[], &[], &["records.read"]);
    gate.discovered_used_certified = false;
    gate.require_checked = true;

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);
    let Some(diag) = &verdict.diagnostic else {
        assert!(verdict.diagnostic.is_some());
        return;
    };
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    assert!(diag.platform.is_none());
    assert!(diag.catalog_version.is_none());
    assert!(diag.world_requested.is_empty());

    let rendered = format!("{diag}");
    assert!(rendered.contains("<unspecified platform>"));
    assert!(rendered.contains("<unspecified catalog>"));
    assert!(rendered.contains("world requested: <none>"));
    assert!(rendered.contains("import_requirement_unmet / uncertified_used_set:"));
    assert!(rendered.contains("import_requirement_unmet / not_on_platform:"));
    assert!(rendered.contains("import_requirement_unmet / not_requested:"));
    assert!(rendered.contains("import_requirement_unmet / declaration_mismatch:"));
    assert!(rendered.contains("import_requirement_unmet / unverified_provenance:"));
}

#[test]
fn failure_order_and_verdict_diagnostic_invariants_hold() {
    let rec = make_record(
        vec![
            req("no.such.cap", None),
            req("time.now", Some(42)),
            req("chat.say", None),
        ],
        true,
        default_surface(),
    );
    let mut gate = make_inputs(&[], &[], &["records.read"]);
    gate.discovered_used_certified = false;
    gate.require_checked = true;

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);
    let GateOutcome::Refused(failures) = &verdict.outcome else {
        assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
        return;
    };
    let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
    assert_eq!(
        subreasons,
        vec![
            GateSubreason::UncertifiedUsedSet,
            GateSubreason::UnknownRequirement,
            GateSubreason::VersionMismatch,
            GateSubreason::NotOnPlatform,
            GateSubreason::NotRequested,
            GateSubreason::DeclarationMismatch,
            GateSubreason::UnverifiedProvenance,
        ]
    );
    let Some(diag) = &verdict.diagnostic else {
        assert!(verdict.diagnostic.is_some());
        return;
    };
    assert_eq!(diag.failures, *failures);
}

proptest! {
    #[test]
    fn prop_covered_certified_registry_subsets_are_accepted(
        decl_mask in 0u8..16,
        used_mask in 0u8..16,
        require_checked in any::<bool>(),
    ) {
        let catalog_names = ["records.read", "time.now", "chat.say", "RocCap"];
        let declared: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (decl_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();
        // Restrict discovered-used to a subset of declared
        let used: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (decl_mask & used_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();

        let rec = make_record(
            declared.iter().map(|n| req(n, None)).collect(),
            false,
            default_surface(),
        );
        let mut gate = make_inputs(&declared, &declared, &used);
        gate.require_checked = require_checked;
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());
    }

    #[test]
    fn prop_declared_only_with_require_checked_always_refuses_unverified_provenance(
        decl_mask in 0u8..8,
    ) {
        let catalog_names = ["records.read", "time.now", "chat.say"];
        let declared: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (decl_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();
        let rec = make_record(
            declared.iter().map(|n| req(n, None)).collect(),
            true,
            default_surface(),
        );
        let mut gate = make_inputs(&declared, &declared, &[]);
        gate.require_checked = true;

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);
        let f = find_failure(&verdict, GateSubreason::UnverifiedProvenance);
        prop_assert!(f.is_some());
        if let Some(failure) = f {
            prop_assert_eq!(failure.excess.len(), declared.len());
            for pair in failure.excess.windows(2) {
                prop_assert!(pair[0].name <= pair[1].name);
            }
        }
    }

    #[test]
    fn prop_not_on_platform_and_not_requested_excess_sets_are_sorted_and_exhaustive(
        decl_mask in 1u8..16,
        plat_mask in 0u8..16,
        req_mask in 0u8..16,
    ) {
        let catalog_names = ["RocCap", "chat.say", "records.read", "time.now"];
        let declared: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (decl_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();
        let platform: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (plat_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();
        let requested: Vec<&str> = catalog_names
            .iter()
            .enumerate()
            .filter(|(i, _)| (req_mask & (1u8 << i)) != 0)
            .map(|(_, n)| *n)
            .collect();

        let rec = make_record(
            declared.iter().map(|n| req(n, None)).collect(),
            false,
            default_surface(),
        );
        let gate = make_inputs(&platform, &requested, &[]);
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate);

        let expected_missing_plat: Vec<&str> = declared
            .iter()
            .copied()
            .filter(|n| !platform.contains(n))
            .collect();
        let expected_missing_req: Vec<&str> = declared
            .iter()
            .copied()
            .filter(|n| !requested.contains(n))
            .collect();

        if expected_missing_plat.is_empty() {
            prop_assert!(find_failure(&verdict, GateSubreason::NotOnPlatform).is_none());
        } else {
            let f = find_failure(&verdict, GateSubreason::NotOnPlatform);
            prop_assert!(f.is_some());
            if let Some(failure) = f {
                let got: Vec<&str> = failure.excess.iter().map(|e| e.name.as_str()).collect();
                prop_assert_eq!(got, expected_missing_plat);
            }
        }

        if expected_missing_req.is_empty() {
            prop_assert!(find_failure(&verdict, GateSubreason::NotRequested).is_none());
        } else {
            let f = find_failure(&verdict, GateSubreason::NotRequested);
            prop_assert!(f.is_some());
            if let Some(failure) = f {
                let got: Vec<&str> = failure.excess.iter().map(|e| e.name.as_str()).collect();
                prop_assert_eq!(got, expected_missing_req);
            }
        }
    }
}
