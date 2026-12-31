//! Cross-module property-based tests for `library_gate`, `mcp_attach`, and
//! `specialization` invariants (`id-caps` audit 2026-12-24T15:00:49Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    evaluate_specializations, validate_specializations,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderRegistry};
use proptest::prelude::*;

fn catalog() -> ProviderRegistry {
    ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES)
}

fn catalog_names() -> Vec<String> {
    catalog()
        .ordered_names()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn make_resolved_record(reqs: &[String], declared_only: bool, platform: &str) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-alpha".to_owned(),
        library_name: "lib-example".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:0123456789abcdef".to_owned(),
        source: if declared_only {
            ImportSource::Url {
                url: "https://example.invalid/lib.tar.gz".to_owned(),
            }
        } else {
            ImportSource::Registry
        },
        declared_only,
        closure: vec![ClosureEntry {
            name: "lib-example".to_owned(),
            hash: "blake3:0123456789abcdef".to_owned(),
        }],
        transitive_requirements: reqs
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: platform.to_owned(),
            catalog_version: "1".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

struct MapResolver {
    outcomes: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.outcomes
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: "not found".to_owned(),
            })
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

proptest! {
    #[test]
    fn library_gate_accepts_certified_covered_closure(
        subset_mask in prop::collection::vec(any::<bool>(), 1..=8),
    ) {
        let names = catalog_names();
        let selected: Vec<String> = subset_mask
            .iter()
            .enumerate()
            .filter_map(|(idx, keep)| keep.then(|| names[idx % names.len()].clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let req_set: BTreeSet<String> = selected.iter().cloned().collect();
        let record = make_resolved_record(&selected, false, "roc-world");
        let inputs = GateInputs {
            platform_surface: req_set.clone(),
            world_requested: req_set.clone(),
            discovered_used: req_set,
            discovered_used_certified: true,
            require_checked: true,
        };

        let verdict = check_import(&record, &catalog(), &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        prop_assert!(verdict.diagnostic.is_none());
    }

    #[test]
    fn library_gate_refuses_uncertified_or_unverified_or_excess_sets(
        cap_idx in 0usize..16,
        certified in any::<bool>(),
        declared_only in any::<bool>(),
        omit_from_world in any::<bool>(),
        omit_from_platform in any::<bool>(),
    ) {
        prop_assume!(!certified || declared_only || omit_from_world || omit_from_platform);
        let names = catalog_names();
        let cap = names[cap_idx % names.len()].clone();
        let mut req_set = BTreeSet::new();
        req_set.insert(cap.clone());

        let record = make_resolved_record(std::slice::from_ref(&cap), declared_only, "roc-world");
        let inputs = GateInputs {
            platform_surface: if omit_from_platform { BTreeSet::new() } else { req_set.clone() },
            world_requested: if omit_from_world { BTreeSet::new() } else { req_set.clone() },
            discovered_used: req_set,
            discovered_used_certified: certified,
            require_checked: true,
        };

        let verdict = check_import(&record, &catalog(), &inputs);
        match verdict.outcome {
            GateOutcome::Refused(ref failures) => {
                let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
                if !certified {
                    prop_assert!(subreasons.contains(&GateSubreason::UncertifiedUsedSet));
                }
                if declared_only {
                    prop_assert!(subreasons.contains(&GateSubreason::UnverifiedProvenance));
                }
                if omit_from_world {
                    prop_assert!(subreasons.contains(&GateSubreason::NotRequested));
                }
                if omit_from_platform {
                    prop_assert!(subreasons.contains(&GateSubreason::NotOnPlatform));
                }
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }
        let diag = verdict.diagnostic.expect("refusal must carry diagnostic");
        prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
        prop_assert!(!diag.to_string().is_empty());
    }

    #[test]
    fn mcp_attach_partitions_targets_and_enforces_removability_policy(
        origin in arb_origin(),
        allow_origin_detach in any::<bool>(),
        target_suffix in "[a-z0-9]{1,8}",
    ) {
        let policy = RemovabilityPolicy::default().with(origin, allow_origin_detach);
        let mut reg = McpAttachRegistry::new(policy);

        let valid_target = format!("mcp-{target_suffix}");
        let not_mcp_target = format!("plain-{target_suffix}");
        let missing_target = format!("missing-{target_suffix}");

        let mut outcomes = BTreeMap::new();
        outcomes.insert(
            valid_target.clone(),
            McpResolution::Mcp {
                endpoint: format!("unix:///tmp/{target_suffix}.sock"),
            },
        );
        outcomes.insert(not_mcp_target.clone(), McpResolution::NotMcp);
        let resolver = MapResolver { outcomes };

        let report = reg.attach(
            [
                valid_target.as_str(),
                not_mcp_target.as_str(),
                missing_target.as_str(),
                "   ",
                valid_target.as_str(),
            ],
            origin,
            &resolver,
        );
        prop_assert_eq!(report.staged, vec![valid_target.clone()]);
        prop_assert_eq!(report.not_mcp, vec![not_mcp_target]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert_eq!(report.invalid, vec!["   ".to_owned()]);
        prop_assert_eq!(report.already_attached, vec![valid_target.clone()]);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&valid_target).is_some());

        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        let detach_res = reg.detach(&valid_target);
        if allow_origin_detach {
            prop_assert!(detach_res.is_ok());
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&valid_target).is_none());
            prop_assert_eq!(reg.detach(&valid_target), Err(McpDetachRefusal::NotAttached));
        } else {
            prop_assert_eq!(
                detach_res,
                Err(McpDetachRefusal::NotRemovable { origin })
            );
        }
    }

    #[test]
    fn specialization_manifest_canonical_bytes_are_order_invariant(
        kind_a in arb_kind(),
        kind_b in arb_kind(),
        sev_a in arb_severity(),
        sev_b in arb_severity(),
    ) {
        let names = catalog_names();
        let cap_a = names[0].clone();
        let cap_b = names[1 % names.len()].clone();

        let entry_a = SpecializationEntry {
            id: "spec-a".to_owned(),
            platform: "roc-world".to_owned(),
            kind: kind_a,
            divergence: sev_a,
            summary: "alpha specialization".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "standard fallback".to_owned(),
            requires_capabilities: vec![cap_a],
            params: BTreeMap::new(),
        };
        let entry_b = SpecializationEntry {
            id: "spec-b".to_owned(),
            platform: "roc-web-wasm".to_owned(),
            kind: kind_b,
            divergence: sev_b,
            summary: "beta specialization".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "standard fallback".to_owned(),
            requires_capabilities: vec![cap_b],
            params: BTreeMap::new(),
        };

        let mode = if sev_a == DivergenceSeverity::RulesDivergent
            || sev_b == DivergenceSeverity::RulesDivergent
        {
            EquivalenceMode::PlatformDivergent
        } else {
            EquivalenceMode::IdenticalRules
        };

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![entry_a.clone(), entry_b.clone()],
        };
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![entry_b, entry_a],
        };

        prop_assert!(validate_specializations(&m1, None, &catalog()).is_ok());
        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());
        prop_assert_eq!(m1.has_blocking_divergence(), m2.has_blocking_divergence());

        let bad_schema = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION + 1,
            ..m1
        };
        prop_assert_eq!(
            validate_specializations(&bad_schema, None, &catalog()),
            Err(SpecializationError::UnsupportedSchemaVersion(
                SPECIALIZATION_SCHEMA_VERSION + 1
            ))
        );
    }

    #[test]
    fn specialization_preflight_and_library_gate_agree_on_platform_surface(
        cap_idx in 0usize..16,
        offer_cap in any::<bool>(),
    ) {
        let names = catalog_names();
        let cap = names[cap_idx % names.len()].clone();
        let mut surface = BTreeSet::new();
        if offer_cap {
            surface.insert(cap.clone());
        }

        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![SpecializationEntry {
                id: "cap-backed".to_owned(),
                platform: "roc-world".to_owned(),
                kind: SpecializationKind::KittyGraphics,
                divergence: DivergenceSeverity::CosmeticOnly,
                summary: "uses one catalog cap".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "text fallback".to_owned(),
                requires_capabilities: vec![cap.clone()],
                params: BTreeMap::new(),
            }],
        };

        prop_assert!(validate_specializations(&manifest, None, &catalog()).is_ok());
        let preflight = evaluate_specializations(&manifest, "roc-world", &surface);

        let mut req_set = BTreeSet::new();
        req_set.insert(cap.clone());
        let record = make_resolved_record(std::slice::from_ref(&cap), false, "roc-world");
        let gate_inputs = GateInputs {
            platform_surface: surface,
            world_requested: req_set.clone(),
            discovered_used: req_set,
            discovered_used_certified: true,
            require_checked: true,
        };
        let verdict = check_import(&record, &catalog(), &gate_inputs);

        prop_assert_eq!(preflight.passes(), offer_cap);
        prop_assert_eq!(verdict.outcome == GateOutcome::Accepted, offer_cap);
    }
}
