#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn pure_record() -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-b82".to_owned(),
        library_name: "pure-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:pure".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        transitive_requirements: Vec::new(),
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "2026-11".to_owned(),
        }),
        closure: vec![],
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn gate_subreason_wire_names_and_constant() {
    assert_eq!(IMPORT_REQUIREMENT_UNMET, "import_requirement_unmet");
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
        GateSubreason::UnverifiedProvenance.as_str(),
        "unverified_provenance"
    );
}

#[test]
fn pure_resolved_import_is_accepted_by_gate() {
    let record = pure_record();
    let inputs = GateInputs {
        discovered_used_certified: true,
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        require_checked: true,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn undeclared_discovered_usage_triggers_declaration_mismatch() {
    let record = pure_record();
    let inputs = GateInputs {
        discovered_used_certified: true,
        platform_surface: BTreeSet::from(["Screen".to_owned()]),
        world_requested: BTreeSet::from(["Screen".to_owned()]),
        discovered_used: BTreeSet::from(["Screen".to_owned()]),
        require_checked: true,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    match verdict.outcome {
        GateOutcome::Refused(failures) => {
            assert!(
                failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::DeclarationMismatch)
            );
        }
        other => assert!(matches!(other, GateOutcome::Refused(_))),
    }
}
