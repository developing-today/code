//! Cross-module property-based tests for `library_gate` and `cap_diff`
//! (`Refs #4403`, `Refs #25105`).
//!
//! Verifies subsumption lattice axioms, `maximal_classes` idempotence and
//! anti-chain invariants, compile-time import gate acceptance parity with
//! `cap_diff` silence, exhaustive refusal diagnostics, and fail-closed
//! `unknown` propagation.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, is_sensor_cap};
use proptest::prelude::*;

fn known_non_sensor_caps() -> Vec<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .filter(|name| !is_sensor_cap(name) && *name != "RegistryProbe")
        .collect()
}

fn make_record(reqs: Vec<PlatformRequirement>, declared_only: bool) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_owned(),
        library_name: "audit-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:070800z".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "world_session".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn valid_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}\\.[a-z]{2,5}".prop_map(|s| s)
}

const KNOWN_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
    "chat.read",
    "chat.write",
    "device.keyboard",
    "device.screen",
];

proptest! {
    #[test]
    fn subsumption_reflexive_bottom_and_maximal_antichain(
        indices in prop::collection::vec(0usize..KNOWN_CLASSES.len(), 0..10),
        host in valid_host_label(),
    ) {
        let net_host = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &net_host));
        prop_assert!(!subsumes(&net_host, CLASS_NET_OUT));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.*.example.com"));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host.bad host"));

        // 4-tier layout ladder transitivity & anti-symmetry.
        prop_assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
        prop_assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
        prop_assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));

        // Fail-closed unknown isolation.
        prop_assert!(subsumes(CLASS_UNKNOWN, CLASS_UNKNOWN));
        prop_assert!(!subsumes(CLASS_NET_OUT, CLASS_UNKNOWN));
        prop_assert!(!subsumes(CLASS_UNKNOWN, CLASS_NET_OUT));

        let mut classes: BTreeSet<&str> = indices
            .iter()
            .map(|&idx| KNOWN_CLASSES[idx])
            .collect();
        classes.insert(&net_host);

        for &c in &classes {
            prop_assert!(subsumes(c, c));
            prop_assert!(subsumes(c, CLASS_NONE));
        }

        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);

        // Every original element is covered by the maximal set, and no two
        // distinct maximal elements subsume each other.
        for &c in &classes {
            prop_assert!(covered_by(&max1, c));
        }
        for &a in &max1 {
            for &b in &max1 {
                if a != b {
                    prop_assert!(!subsumes(a, b));
                }
            }
        }
    }

    #[test]
    fn accepted_import_implies_silent_cap_diff_against_world_requested(
        req_picks in prop::collection::vec(0usize..64, 0..8),
        extra_picks in prop::collection::vec(0usize..64, 0..6),
        used_mask in prop::collection::vec(any::<bool>(), 0..8),
    ) {
        let catalog_caps = known_non_sensor_caps();
        prop_assume!(!catalog_caps.is_empty());

        let mut req_names: BTreeSet<String> = BTreeSet::new();
        for pick in req_picks {
            req_names.insert(catalog_caps[pick % catalog_caps.len()].to_owned());
        }

        let mut world_requested = req_names.clone();
        for pick in extra_picks {
            world_requested.insert(catalog_caps[pick % catalog_caps.len()].to_owned());
        }

        let mut discovered_used: BTreeSet<String> = BTreeSet::new();
        for (idx, name) in req_names.iter().enumerate() {
            if used_mask.get(idx).copied().unwrap_or(false) {
                discovered_used.insert(name.clone());
            }
        }

        let reqs: Vec<PlatformRequirement> = req_names
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();

        let rec = make_record(reqs, false);
        let inputs = GateInputs {
            platform_surface: world_requested.clone(),
            world_requested: world_requested.clone(),
            discovered_used,
            discovered_used_certified: true,
            require_checked: true,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());

        let empty: BTreeSet<String> = BTreeSet::new();
        let baseline = message_set(&PROVIDER_REGISTRY, &world_requested, &empty);
        let new_set = message_set(&PROVIDER_REGISTRY, &req_names, &empty);
        let diff = compare(&baseline, &new_set);
        prop_assert!(diff.is_silent());
        prop_assert!(!diff.triggers());
        prop_assert_eq!(diff.len(), 0);
    }

    #[test]
    fn unknown_requirement_fails_closed_in_both_gate_and_cap_diff(
        unknown_suffix in "[a-z0-9_]{1,12}",
        base_picks in prop::collection::vec(0usize..64, 0..5),
    ) {
        let catalog_caps = known_non_sensor_caps();
        prop_assume!(!catalog_caps.is_empty());

        let unknown_name = format!("nonexistent.cap.{unknown_suffix}");
        let mut baseline_names: BTreeSet<String> = BTreeSet::new();
        for pick in base_picks {
            baseline_names.insert(catalog_caps[pick % catalog_caps.len()].to_owned());
        }

        let rec = make_record(
            vec![PlatformRequirement {
                name: unknown_name.clone(),
                version_pin: None,
            }],
            false,
        );
        let inputs = GateInputs {
            platform_surface: baseline_names.clone(),
            world_requested: baseline_names.clone(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: false,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        match verdict.outcome {
            GateOutcome::Refused(ref failures) => {
                let unknown_failure = failures
                    .iter()
                    .find(|f| f.subreason == GateSubreason::UnknownRequirement);
                prop_assert!(unknown_failure.is_some());
                if let Some(f) = unknown_failure {
                    prop_assert_eq!(f.excess.len(), 1);
                    prop_assert_eq!(&f.excess[0].name, &unknown_name);
                }
            }
            other => prop_assert!(false, "expected GateOutcome::Refused, got {:?}", other),
        }
        prop_assert!(verdict.diagnostic.is_some());
        if let Some(diag) = verdict.diagnostic {
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            let rendered = diag.to_string();
            prop_assert!(rendered.contains(GateSubreason::UnknownRequirement.as_str()));
            prop_assert!(rendered.contains(&unknown_name));
        }

        let empty: BTreeSet<String> = BTreeSet::new();
        let baseline = message_set(&PROVIDER_REGISTRY, &baseline_names, &empty);
        let mut with_unknown = baseline_names;
        with_unknown.insert(unknown_name);
        let new_set = message_set(&PROVIDER_REGISTRY, &with_unknown, &empty);
        let diff = compare(&baseline, &new_set);
        prop_assert!(diff.triggers());
        prop_assert!(diff.has_unknown());
        prop_assert!(diff.contains(CLASS_UNKNOWN));

        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn gate_refuses_uncertified_unverified_and_undeclared_while_diff_excludes_optional(
        req_picks in prop::collection::vec(0usize..64, 1..5),
        declared_only in any::<bool>(),
        require_checked in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let catalog_caps = known_non_sensor_caps();
        prop_assume!(catalog_caps.len() >= 2);

        let mut req_names: BTreeSet<String> = BTreeSet::new();
        for pick in req_picks {
            req_names.insert(catalog_caps[pick % catalog_caps.len()].to_owned());
        }

        // Optional capabilities are excluded from cap_diff::message_set.
        let optional_only_set = message_set(&PROVIDER_REGISTRY, &req_names, &req_names);
        prop_assert!(optional_only_set.is_empty());

        let reqs: Vec<PlatformRequirement> = req_names
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let rec = make_record(reqs, declared_only);
        let inputs = GateInputs {
            platform_surface: req_names.clone(),
            world_requested: req_names,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: certified,
            require_checked,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let expect_uncertified = !certified;
        let expect_unverified = declared_only && require_checked;

        if !expect_uncertified && !expect_unverified {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            match verdict.outcome {
                GateOutcome::Refused(ref failures) => {
                    let has_uncertified = failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet);
                    let has_unverified = failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UnverifiedProvenance);
                    prop_assert_eq!(has_uncertified, expect_uncertified);
                    prop_assert_eq!(has_unverified, expect_unverified);
                }
                other => prop_assert!(false, "expected refusal, got {:?}", other),
            }
        }
    }
}
