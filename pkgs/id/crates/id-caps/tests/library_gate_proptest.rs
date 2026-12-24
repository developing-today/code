#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::library_gate` (`#5956`, `#5958`, `#10027`).

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn catalog_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn arb_subset(universe: Vec<String>) -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::vec(proptest::sample::select(universe), 0..=8)
        .prop_map(|v| v.into_iter().collect())
}

fn arb_refusal() -> impl Strategy<Value = ResolutionRefusal> {
    prop_oneof![
        proptest::collection::vec("[a-z]{3,8}", 2..=4)
            .prop_map(|cycle| ResolutionRefusal::Cycle { cycle }),
        "[a-f0-9]{8,16}".prop_map(|hash| ResolutionRefusal::UnknownManifest { hash }),
        ("[a-z]{3,8}", proptest::collection::vec(1u32..=10, 2..=3))
            .prop_map(|(name, pins)| ResolutionRefusal::PinConflict { name, pins }),
    ]
}

fn make_record(
    reqs: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_owned(),
        library_name: "audit-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:0123456789abcdef".to_owned(),
        source: if declared_only {
            ImportSource::Url {
                url: "https://example.com/lib.tar.gz".to_owned(),
            }
        } else {
            ImportSource::Registry
        },
        declared_only,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/platform-full".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Resolution refusals always short-circuit the gate with `diagnostic: None`,
    /// regardless of `GateInputs` flags or sets.
    #[test]
    fn resolution_refusal_short_circuits_with_no_diagnostic(
        refusal in arb_refusal(),
        declared_only in any::<bool>(),
        certified in any::<bool>(),
        require_checked in any::<bool>(),
        platform_surface in arb_subset(catalog_names()),
        world_requested in arb_subset(catalog_names()),
        discovered_used in arb_subset(catalog_names()),
    ) {
        let record = make_record(
            Vec::new(),
            declared_only,
            ResolutionOutcome::Refused(refusal.clone()),
        );
        let inputs = GateInputs {
            platform_surface,
            world_requested,
            discovered_used,
            discovered_used_certified: certified,
            require_checked,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::ResolutionRefused(refusal));
        prop_assert!(verdict.diagnostic.is_none());
    }

    /// Exact acceptance iff characterization for known, version-matching requirements.
    #[test]
    fn accepted_iff_all_subset_and_certification_invariants_hold(
        declared_set in arb_subset(catalog_names()),
        platform_surface in arb_subset(catalog_names()),
        world_requested in arb_subset(catalog_names()),
        discovered_used in arb_subset(catalog_names()),
        certified in any::<bool>(),
        declared_only in any::<bool>(),
        require_checked in any::<bool>(),
    ) {
        let reqs: Vec<PlatformRequirement> = declared_set
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let record = make_record(reqs, declared_only, ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: platform_surface.clone(),
            world_requested: world_requested.clone(),
            discovered_used: discovered_used.clone(),
            discovered_used_certified: certified,
            require_checked,
        };

        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);

        let should_accept = certified
            && !(declared_only && require_checked)
            && declared_set.is_subset(&platform_surface)
            && declared_set.is_subset(&world_requested)
            && discovered_used.is_subset(&world_requested)
            && discovered_used.is_subset(&declared_set);

        if should_accept {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            let GateOutcome::Refused(failures) = verdict.outcome else {
                prop_assert!(false, "expected GateOutcome::Refused");
                unreachable!();
            };
            prop_assert!(!failures.is_empty());
            let diag = verdict.diagnostic.expect("refused verdict must carry diagnostic");
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            prop_assert_eq!(&diag.failures, &failures);

            let rendered = diag.to_string();
            prop_assert!(rendered.contains(IMPORT_REQUIREMENT_UNMET));

            for f in &failures {
                // Every excess list must be sorted lexicographically by name.
                for pair in f.excess.windows(2) {
                    if let [a, b] = pair {
                        prop_assert!(a.name <= b.name);
                    }
                }
                prop_assert!(rendered.contains(f.subreason.as_str()));
                for entry in &f.excess {
                    prop_assert!(rendered.contains(&entry.name));
                }
            }

            let has = |sr: GateSubreason| failures.iter().any(|f| f.subreason == sr);
            prop_assert_eq!(has(GateSubreason::UncertifiedUsedSet), !certified);
            prop_assert_eq!(
                has(GateSubreason::UnverifiedProvenance),
                declared_only && require_checked
            );
            prop_assert_eq!(
                has(GateSubreason::NotOnPlatform),
                !declared_set.is_subset(&platform_surface)
            );
            prop_assert_eq!(
                has(GateSubreason::NotRequested),
                !(declared_set.is_subset(&world_requested) && discovered_used.is_subset(&world_requested))
            );
            prop_assert_eq!(
                has(GateSubreason::DeclarationMismatch),
                !discovered_used.is_subset(&declared_set)
            );
        }
    }

    /// Unknown catalog names and mismatched version pins are partitioned into
    /// their own subreasons and not double-reported under NotOnPlatform or
    /// NotRequested when absent from `discovered_used`.
    #[test]
    fn unknown_and_version_mismatch_are_partitioned_from_subset_checks(
        unknown_names in proptest::collection::btree_set("unknown\\.cap\\.[a-z0-9]{2,8}", 0..=4),
        mismatch_names in arb_subset(catalog_names()),
        version_offset in 1u32..=100u32,
    ) {
        prop_assume!(!unknown_names.is_empty() || !mismatch_names.is_empty());

        let mut reqs = Vec::new();
        for name in &unknown_names {
            reqs.push(PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            });
        }
        for name in &mismatch_names {
            let entry = PROVIDER_REGISTRY.get(name).expect("known catalog name");
            reqs.push(PlatformRequirement {
                name: name.clone(),
                version_pin: Some(entry.version.wrapping_add(version_offset)),
            });
        }

        let record = make_record(reqs, false, ResolutionOutcome::Resolved);
        // Empty platform & world sets ensure any leaked eligible item would trigger subset checks.
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: true,
        };

        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(failures) = verdict.outcome else {
            prop_assert!(false, "expected GateOutcome::Refused");
            unreachable!();
        };

        let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
        prop_assert!(!subreasons.contains(&GateSubreason::NotOnPlatform));
        prop_assert!(!subreasons.contains(&GateSubreason::NotRequested));
        prop_assert_eq!(
            subreasons.contains(&GateSubreason::UnknownRequirement),
            !unknown_names.is_empty()
        );
        prop_assert_eq!(
            subreasons.contains(&GateSubreason::VersionMismatch),
            !mismatch_names.is_empty()
        );
    }

    /// Uncertified analysis always refuses even when requirements and used sets are empty.
    #[test]
    fn uncertified_empty_import_still_fails_closed(require_checked in any::<bool>()) {
        let record = make_record(Vec::new(), false, ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked,
        };
        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(failures) = verdict.outcome else {
            prop_assert!(false, "expected refusal on uncertified analysis");
            unreachable!();
        };
        prop_assert_eq!(failures.len(), 1);
        prop_assert_eq!(failures[0].subreason, GateSubreason::UncertifiedUsedSet);
        prop_assert!(failures[0].excess.is_empty());
    }
}
