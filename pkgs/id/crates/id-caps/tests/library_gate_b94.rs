#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::ProviderRegistry;

fn base_record(reqs: Vec<PlatformRequirement>, outcome: ResolutionOutcome) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-alpha".to_owned(),
        library_name: "math-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "h-math".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome,
    }
}

#[test]
fn pure_resolved_library_is_accepted_with_no_diagnostic() {
    let catalog = ProviderRegistry::with_built_ins();
    let record = base_record(Vec::new(), ResolutionOutcome::Resolved);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        require_checked: false,
    };
    let verdict = check_import(&record, &catalog, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn unknown_requirement_produces_diagnostic_with_unknown_subreason() {
    let catalog = ProviderRegistry::with_built_ins();
    let record = base_record(
        vec![PlatformRequirement {
            name: "nonexistent.cap.b94".to_owned(),
            version_pin: None,
        }],
        ResolutionOutcome::Resolved,
    );
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        require_checked: false,
    };
    let verdict = check_import(&record, &catalog, &inputs);
    assert_ne!(verdict.outcome, GateOutcome::Accepted);
    let diag = verdict.diagnostic.expect("diagnostic should be present");
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    assert!(
        diag.failures
            .iter()
            .any(|f| f.subreason == GateSubreason::UnknownRequirement)
    );
    assert!(!diag.to_string().is_empty());
}

#[test]
fn resolution_refusal_passes_through_without_gate_diagnostic() {
    let catalog = ProviderRegistry::with_built_ins();
    let refusal = ResolutionRefusal::UnknownManifest {
        hash: "missing-hash".to_owned(),
        referenced_from: None,
    };
    let record = base_record(Vec::new(), ResolutionOutcome::Refused(refusal));
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        require_checked: false,
    };
    let verdict = check_import(&record, &catalog, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::ResolutionRefused(_)));
    assert!(verdict.diagnostic.is_none());
}
