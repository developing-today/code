//! Integration tests for `id_caps::library_gate` (Refs #5956, #10027).

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn make_req(name: &str, version_pin: Option<u32>) -> PlatformRequirement {
    PlatformRequirement {
        name: name.to_owned(),
        version_pin,
    }
}

fn make_record(
    requirements: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world:roc-app".to_owned(),
        library_name: "std-ext".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:abc123".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface: Some(CheckedSurface {
            platform: "roc/desktop".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome,
    }
}

#[test]
fn certified_import_within_platform_and_world_sets_is_accepted() {
    let rec = make_record(
        vec![make_req("RocCap", None), make_req("records.read", None)],
        false,
        ResolutionOutcome::Resolved,
    );
    let inputs = GateInputs {
        platform_surface: cap_set(&["RocCap", "records.read"]),
        world_requested: cap_set(&["RocCap", "records.read"]),
        discovered_used: cap_set(&["records.read"]),
        discovered_used_certified: true,
        require_checked: true,
    };

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn resolution_refusal_passes_through_without_gate_diagnostic() {
    let refusal = ResolutionRefusal::UnknownManifest {
        hash: "h-missing".to_owned(),
    };
    let rec = make_record(
        Vec::new(),
        false,
        ResolutionOutcome::Refused(refusal.clone()),
    );
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: false,
    };

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::ResolutionRefused(refusal));
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn uncertified_used_set_and_unverified_provenance_refuse_with_structured_diagnostic() {
    let rec = make_record(Vec::new(), true, ResolutionOutcome::Resolved);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: false,
        require_checked: true,
    };

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
    if let GateOutcome::Refused(failures) = &verdict.outcome {
        let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
        assert!(subreasons.contains(&GateSubreason::UncertifiedUsedSet));
        assert!(subreasons.contains(&GateSubreason::UnverifiedProvenance));
    } else {
        assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    }

    assert!(verdict.diagnostic.is_some());
    if let Some(diag) = verdict.diagnostic {
        assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
        let rendered = diag.to_string();
        assert!(rendered.contains("uncertified_used_set"));
        assert!(rendered.contains("unverified_provenance"));
    }
}

#[test]
fn subset_and_declaration_mismatches_report_exhaustive_excess_sets() {
    let rec = make_record(
        vec![
            make_req("RocCap", None),
            make_req("records.read", None),
            make_req("nonexistent.cap", None),
        ],
        false,
        ResolutionOutcome::Resolved,
    );
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: cap_set(&["records.read", "RocCap"]),
        discovered_used_certified: true,
        require_checked: false,
    };

    let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
    if let GateOutcome::Refused(failures) = &verdict.outcome {
        let by_sub = |sub: GateSubreason| -> Vec<&str> {
            failures
                .iter()
                .find(|f| f.subreason == sub)
                .map_or_else(Vec::new, |f| {
                    f.excess.iter().map(|e| e.name.as_str()).collect()
                })
        };
        assert_eq!(
            by_sub(GateSubreason::UnknownRequirement),
            vec!["nonexistent.cap"]
        );
        assert_eq!(
            by_sub(GateSubreason::NotOnPlatform),
            vec!["RocCap", "records.read"]
        );
        assert_eq!(
            by_sub(GateSubreason::NotRequested),
            vec!["RocCap", "records.read"]
        );
    } else {
        assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    }

    assert_eq!(GateSubreason::NotOnPlatform.as_str(), "not_on_platform");
    assert_eq!(GateSubreason::NotRequested.as_str(), "not_requested");
    assert_eq!(
        GateSubreason::UnknownRequirement.as_str(),
        "unknown_requirement"
    );
    assert_eq!(GateSubreason::VersionMismatch.as_str(), "version_mismatch");
    assert_eq!(
        GateSubreason::DeclarationMismatch.as_str(),
        "declaration_mismatch"
    );
    assert_eq!(
        GateSubreason::UncertifiedUsedSet.as_str(),
        "uncertified_used_set"
    );
    assert_eq!(
        GateSubreason::UnverifiedProvenance.as_str(),
        "unverified_provenance"
    );
}
