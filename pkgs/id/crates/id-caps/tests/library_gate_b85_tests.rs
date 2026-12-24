#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn resolved_record(reqs: Vec<PlatformRequirement>) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-1".to_owned(),
        library_name: "demo-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:aaa".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: vec![ClosureEntry {
            name: "demo-lib".to_owned(),
            hash: "blake3:aaa".to_owned(),
        }],
        transitive_requirements: reqs,
        checked_surface: None,
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn pure_resolved_library_is_accepted_without_diagnostic() {
    let record = resolved_record(Vec::new());
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: false,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert!(verdict.diagnostic.is_none());
}

#[test]
fn unknown_requirement_is_refused_with_diagnostic() {
    let record = resolved_record(vec![PlatformRequirement {
        name: "nonexistent.cap.999".to_owned(),
        version_pin: None,
    }]);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: false,
    };
    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert!(matches!(verdict.outcome, GateOutcome::Refused(_)));
    let diag = verdict.diagnostic.expect("refusal must emit diagnostic");
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    assert!(
        diag.failures
            .iter()
            .any(|f| f.subreason == GateSubreason::UnknownRequirement)
    );
}

#[test]
fn subreason_labels_are_non_empty_and_distinct() {
    let labels = BTreeSet::from([
        GateSubreason::NotOnPlatform.as_str(),
        GateSubreason::NotRequested.as_str(),
        GateSubreason::UnknownRequirement.as_str(),
        GateSubreason::VersionMismatch.as_str(),
        GateSubreason::DeclarationMismatch.as_str(),
        GateSubreason::UnverifiedProvenance.as_str(),
    ]);
    assert_eq!(labels.len(), 6);
}
