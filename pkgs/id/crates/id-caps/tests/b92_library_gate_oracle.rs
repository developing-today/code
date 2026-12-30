#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn resolved_record(reqs: Vec<&str>) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-gate".to_owned(),
        library_name: "greeter".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:abc".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: reqs
            .into_iter()
            .map(|name| PlatformRequirement {
                name: name.to_owned(),
                version_pin: None,
            })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn gate_accepts_when_platform_and_world_cover_requirements() {
    let record = resolved_record(vec!["time.now"]);
    let inputs = GateInputs {
        platform_surface: BTreeSet::from(["time.now".to_owned()]),
        world_requested: BTreeSet::from(["time.now".to_owned()]),
        discovered_used: BTreeSet::from(["time.now".to_owned()]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn gate_refuses_when_requirement_missing_from_platform_or_world() {
    let record = resolved_record(vec!["time.now"]);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: true,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    let diag = verdict.diagnostic.expect("refusal emits diagnostic");
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    assert!(
        diag.failures
            .iter()
            .any(|f| f.subreason == GateSubreason::NotOnPlatform)
    );
    assert!(
        diag.failures
            .iter()
            .any(|f| f.subreason == GateSubreason::NotRequested)
    );
}

#[test]
fn gate_refuses_discovered_capability_absent_from_declaration() {
    let record = resolved_record(vec!["time.now"]);
    let inputs = GateInputs {
        platform_surface: BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        world_requested: BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        discovered_used: BTreeSet::from(["time.now".to_owned(), "http.fetch".to_owned()]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    let diag = verdict.diagnostic.expect("undeclared use emits diagnostic");
    assert!(
        diag.failures
            .iter()
            .any(|f| f.subreason == GateSubreason::DeclarationMismatch)
    );
}
