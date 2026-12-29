//! Cross-module property-based tests for `app_level`, `library_gate`,
//! and `world_scopes` (`20261225-031209z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:12:09Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:12:09-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:12:09Z|2026-12-24T21:12:09-06:00`

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, embed_levels,
    integrate_levels,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn classes_from_mask(mask: u8) -> BTreeSet<InputClass> {
    let all = [
        InputClass::Declared,
        InputClass::Journal,
        InputClass::GraphSnapshot,
        InputClass::ExternalCaptures,
        InputClass::PhaseRecords,
    ];
    let mut set = BTreeSet::new();
    for (idx, cls) in all.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            set.insert(*cls);
        }
    }
    set
}

fn level_from_bits(mask: u8, outward: bool, certified: bool) -> AppLevel {
    AppLevel {
        classes: classes_from_mask(mask),
        outward,
        certified,
    }
}

fn sample_record(req_names: &[&str]) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "arena".to_owned(),
        library_name: "helper".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:031209z".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: vec![ClosureEntry {
            name: "helper".to_owned(),
            hash: "blake3:031209z".to_owned(),
        }],
        transitive_requirements: req_names
            .iter()
            .map(|name| PlatformRequirement {
                name: (*name).to_owned(),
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_app_level_union_semilattice_and_declared_coverage(
        m1 in 0_u8..32_u8,
        o1 in any::<bool>(),
        c1 in any::<bool>(),
        m2 in 0_u8..32_u8,
        o2 in any::<bool>(),
        c2 in any::<bool>(),
        m3 in 0_u8..32_u8,
        o3 in any::<bool>(),
        c3 in any::<bool>(),
    ) {
        let a = level_from_bits(m1, o1, c1);
        let b = level_from_bits(m2, o2, c2);
        let c = level_from_bits(m3, o3, c3);

        // Commutativity, idempotence, associativity, and integration equivalence.
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&b).union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));

        // Pure is the identity for certified levels.
        let pure = AppLevel::pure();
        prop_assert_eq!(pure.union(&a), a.clone());

        // Declared coverage check matches exact subset + outward + certification rules.
        let declared = DeclaredLevel {
            classes: a.classes.clone(),
            outward: a.outward,
        };
        let check = check_declared(&declared, &b);
        let expected_ok =
            b.certified && b.classes.is_subset(&declared.classes) && (!b.outward || declared.outward);
        prop_assert_eq!(check.is_ok(), expected_ok);
        if let Err(refusal) = check {
            prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert_eq!(refusal.uncertified, !b.certified);
            prop_assert_eq!(refusal.missing_outward, b.outward && !declared.outward);
            let expected_missing: BTreeSet<InputClass> =
                b.classes.difference(&declared.classes).copied().collect();
            prop_assert_eq!(refusal.missing, expected_missing);
        }
    }

    #[test]
    fn prop_embed_levels_rank_vector_and_certification_conjunction(
        host_m in 0_u8..32_u8,
        host_o in any::<bool>(),
        host_c in any::<bool>(),
        slot_specs in proptest::collection::vec((0_u8..32_u8, any::<bool>(), any::<bool>()), 0..6),
    ) {
        let host = level_from_bits(host_m, host_o, host_c);
        let slots: Vec<AppLevel> = slot_specs
            .iter()
            .map(|(m, o, c)| level_from_bits(*m, *o, *c))
            .collect();
        let all_cert = host.certified && slots.iter().all(|s| s.certified);
        let expected_len = slots.len() + 1;

        let embedded = embed_levels(host, slots);
        prop_assert_eq!(embedded.rank_vector().len(), expected_len);
        prop_assert_eq!(embedded.all_certified(), all_cert);
    }

    #[test]
    fn prop_library_gate_accepts_certified_subset_and_refuses_uncertified_or_unrequested(
        include_time_req in any::<bool>(),
        world_requests_time in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let reqs: Vec<&str> = if include_time_req {
            vec!["time.now"]
        } else {
            vec![]
        };
        let record = sample_record(&reqs);

        let mut world_requested = BTreeSet::new();
        if world_requests_time {
            world_requested.insert("time.now".to_owned());
        }
        let discovered_used: BTreeSet<String> = reqs.iter().map(|s| (*s).to_owned()).collect();

        let inputs = GateInputs {
            platform_surface: BTreeSet::from(["time.now".to_owned()]),
            world_requested,
            discovered_used,
            discovered_used_certified: certified,
            require_checked: true,
        };

        let verdict = check_import(&record, &PROVIDER_REGISTRY, &inputs);
        let missing_request = include_time_req && !world_requests_time;

        if certified && !missing_request {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            let GateOutcome::Refused(failures) = verdict.outcome else {
                prop_assert!(false, "uncertified or unrequested import must be refused");
                return Ok(());
            };
            if !certified {
                prop_assert!(
                    failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet)
                );
            }
            if missing_request {
                prop_assert!(
                    failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::NotRequested)
                );
            }
            let Some(diag) = verdict.diagnostic else {
                prop_assert!(false, "refused gate verdict must include diagnostic");
                return Ok(());
            };
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            prop_assert!(!diag.to_string().is_empty());
        }
    }

    #[test]
    fn prop_world_scopes_boolean_lattice_attenuation_and_named_roundtrip(
        raw_a in 0_u8..=127_u8,
        raw_b in 0_u8..=127_u8,
    ) {
        let Some(a) = WorldScopes::from_bits(raw_a) else {
            prop_assert!(false, "7-bit mask must decode to WorldScopes");
            return Ok(());
        };
        let Some(b) = WorldScopes::from_bits(raw_b) else {
            prop_assert!(false, "7-bit mask must decode to WorldScopes");
            return Ok(());
        };

        prop_assert_eq!(WorldScopes::from_bits(a.bits()), Some(a));
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());

        // Attenuation succeeds iff the holder may delegate at all, the
        // request keeps `JOIN`, and the holder's implied set covers it
        // (world_scopes.rs `WorldScopes::attenuate`).
        let expected_attenuate = if a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b)
        {
            Some(b)
        } else {
            None
        };
        prop_assert_eq!(a.attenuate(b), expected_attenuate);

        // Named round-trip preserves exact scope bits.
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(a));

        // Admin authority matches builder OR moderator.
        prop_assert_eq!(
            a.has_admin_authority(),
            a.is_builder() || a.is_moderator()
        );
    }
}
