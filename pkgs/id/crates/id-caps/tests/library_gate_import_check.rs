#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn sample_record(req_name: &str) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "arena".to_owned(),
        library_name: "helper".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:111".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: vec![ClosureEntry {
            name: "helper".to_owned(),
            hash: "blake3:111".to_owned(),
        }],
        transitive_requirements: vec![PlatformRequirement {
            name: req_name.to_owned(),
            version_pin: None,
        }],
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn check_import_accepts_satisfied_and_refuses_unrequested_requirements() {
    let record = sample_record("time.now");
    let ok_inputs = GateInputs {
        platform_surface: BTreeSet::from(["time.now".to_owned()]),
        world_requested: BTreeSet::from(["time.now".to_owned()]),
        discovered_used: BTreeSet::from(["time.now".to_owned()]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let ok = check_import(&record, &PROVIDER_REGISTRY, &ok_inputs);
    assert_eq!(ok.outcome, GateOutcome::Accepted);
    assert!(ok.diagnostic.is_none());

    let missing_req_inputs = GateInputs {
        platform_surface: BTreeSet::from(["time.now".to_owned()]),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::from(["time.now".to_owned()]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let refused = check_import(&record, &PROVIDER_REGISTRY, &missing_req_inputs);
    match refused.outcome {
        GateOutcome::Refused(failures) => {
            assert!(
                failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::NotRequested)
            );
        }
        other => panic!("expected Refused, got {other:?}"),
    }
    let diag = refused.diagnostic.unwrap();
    assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
    assert!(!diag.to_string().is_empty());
}
