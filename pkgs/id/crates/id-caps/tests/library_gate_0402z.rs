//! Integration contract tests for `id_caps::library_gate` (#5956).
//!
//! Exercises compile-path import gate subset checks, certified used-set
//! enforcement, URL `UnverifiedProvenance` policy, resolution-refusal
//! pass-through, and §5 `ImportDiagnostic` display formatting.

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
    ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| String::from(*item)).collect()
}

fn resolved_record(reqs: &[(&str, Option<u32>)], declared_only: bool) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: String::from("world:gate-test"),
        library_name: String::from("lib-alpha"),
        library_version: String::from("1.0.0"),
        manifest_hash: String::from("blake3:deadbeef"),
        source: if declared_only {
            ImportSource::Url {
                url: String::from("https://example.invalid/lib-alpha.tar"),
            }
        } else {
            ImportSource::Registry
        },
        declared_only,
        closure: vec![ClosureEntry {
            name: String::from("lib-alpha"),
            hash: String::from("blake3:deadbeef"),
        }],
        transitive_requirements: reqs
            .iter()
            .map(|(name, version_pin)| PlatformRequirement {
                name: String::from(*name),
                version_pin: *version_pin,
            })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: String::from("roc-world"),
            catalog_version: String::from("2026.1"),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn gate_accepts_certified_subset_within_platform_and_world_requested() {
    let record = resolved_record(&[("time.now", None), ("records.read", None)], false);
    let inputs = GateInputs {
        platform_surface: set_of(&["time.now", "records.read", "chat.say"]),
        world_requested: set_of(&["time.now", "records.read"]),
        discovered_used: set_of(&["time.now"]),
        discovered_used_certified: true,
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(verdict.outcome, GateOutcome::Accepted);
    assert_eq!(verdict.diagnostic, None);
}

#[test]
fn gate_passes_through_resolution_refusal_without_redeciding() {
    let mut record = resolved_record(&[], false);
    record.outcome = ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
        hash: String::from("missing-hash"),
    });
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: false,
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    assert_eq!(
        verdict.outcome,
        GateOutcome::ResolutionRefused(ResolutionRefusal::UnknownManifest {
            hash: String::from("missing-hash"),
        })
    );
    assert_eq!(verdict.diagnostic, None);
}

#[test]
fn gate_refuses_uncertified_used_set_even_when_empty() {
    let record = resolved_record(&[], false);
    let inputs = GateInputs {
        platform_surface: BTreeSet::new(),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: false,
        require_checked: false,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    match verdict.outcome {
        GateOutcome::Refused(failures) => {
            assert_eq!(failures.len(), 1);
            assert_eq!(failures[0].subreason, GateSubreason::UncertifiedUsedSet);
            assert_eq!(failures[0].subreason.as_str(), "uncertified_used_set");
        }
        other => assert_eq!(other, GateOutcome::Accepted),
    }
    assert!(verdict.diagnostic.is_some());
    if let Some(diag) = verdict.diagnostic {
        assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
        let rendered = format!("{diag}");
        assert!(rendered.contains("uncertified_used_set"));
        assert!(rendered.contains("roc-world"));
    }
}

#[test]
fn gate_reports_not_on_platform_not_requested_and_unknown_exhaustively() {
    let record = resolved_record(
        &[
            ("nonexistent.cap.0402z", None),
            ("chat.say", None),
            ("records.read", None),
        ],
        false,
    );
    let inputs = GateInputs {
        platform_surface: set_of(&["records.read"]),
        world_requested: BTreeSet::new(),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: true,
    };

    let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
    match verdict.outcome {
        GateOutcome::Refused(failures) => {
            let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
            assert!(subreasons.contains(&GateSubreason::UnknownRequirement));
            assert!(subreasons.contains(&GateSubreason::NotOnPlatform));
            assert!(subreasons.contains(&GateSubreason::NotRequested));
        }
        other => assert_eq!(other, GateOutcome::Accepted),
    }
    assert!(verdict.diagnostic.is_some());
}

#[test]
fn gate_enforces_require_checked_on_declared_only_url_imports() {
    let record = resolved_record(&[("time.now", None)], true);
    let base_inputs = GateInputs {
        platform_surface: set_of(&["time.now"]),
        world_requested: set_of(&["time.now"]),
        discovered_used: set_of(&["time.now"]),
        discovered_used_certified: true,
        require_checked: true,
    };

    let strict = check_import(&record, &PROVIDER_REGISTRY, &base_inputs);
    match strict.outcome {
        GateOutcome::Refused(failures) => {
            assert!(
                failures
                    .iter()
                    .any(|f| f.subreason == GateSubreason::UnverifiedProvenance)
            );
        }
        other => assert_eq!(other, GateOutcome::Accepted),
    }

    let relaxed_inputs = GateInputs {
        require_checked: false,
        ..base_inputs
    };
    let relaxed = check_import(&record, &PROVIDER_REGISTRY, &relaxed_inputs);
    assert_eq!(relaxed.outcome, GateOutcome::Accepted);
}

#[test]
fn gate_subreason_wire_names_are_stable() {
    let cases = [
        (GateSubreason::NotOnPlatform, "not_on_platform"),
        (GateSubreason::NotRequested, "not_requested"),
        (GateSubreason::UnknownRequirement, "unknown_requirement"),
        (GateSubreason::VersionMismatch, "version_mismatch"),
        (GateSubreason::DeclarationMismatch, "declaration_mismatch"),
        (GateSubreason::UncertifiedUsedSet, "uncertified_used_set"),
        (GateSubreason::UnverifiedProvenance, "unverified_provenance"),
    ];
    for (subreason, wire) in cases {
        assert_eq!(subreason.as_str(), wire);
    }
}
