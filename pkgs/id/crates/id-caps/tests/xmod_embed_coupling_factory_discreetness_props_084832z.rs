//! Cross-module property-based tests for `embed_coupling` and `factory_discreetness`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T08:48:32Z
//! - Run timestamp (America/Chicago): 2026-12-27T02:48:32-06:00
//! - Randomization seed: Gemini|2026-12-27T08:48:32Z|2026-12-27T02:48:32-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn to_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn profile_of(names: &BTreeSet<String>) -> CapabilityProfile {
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, names)
}

fn parse_used_caps_record(
    used: &BTreeSet<String>,
    certified: bool,
    partial: bool,
) -> Result<UsedCaps, String> {
    let used_json: Vec<serde_json::Value> = used
        .iter()
        .map(|s| serde_json::Value::String(s.clone()))
        .collect();
    let scope = if partial { "partial" } else { "whole-world" };
    let record = serde_json::json!({
        "v": 1,
        "subject": "prop-factory",
        "used": used_json,
        "certified": certified,
        "entry_points": ["main.init"],
        "scope": scope,
    });
    UsedCaps::parse_record(&record.to_string())
        .map(|(_, caps)| caps)
        .map_err(|e| format!("{e:?}"))
}

fn direction_strategy() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

proptest! {
    #[test]
    fn embed_viewport_vs_data_coupled_and_exfiltration_direction_invariants(
        include_channel in any::<bool>(),
        direction in direction_strategy(),
        child_fetches in any::<bool>(),
        include_unannotated in any::<bool>(),
        waive_unannotated in any::<bool>(),
        channel_name in "[a-z][a-z0-9_.]{1,14}",
    ) {
        let mut host_names = to_set(&["layout.self", "embed.slot"]);
        if include_unannotated {
            host_names.insert("custom.unannotated.cap".to_owned());
        }
        let mut child_names = to_set(&["Ui"]);
        if child_fetches {
            child_names.insert("http.fetch".to_owned());
        }

        let host = profile_of(&host_names);
        let child = profile_of(&child_names);

        let channels = if include_channel {
            vec![EmbedChannel::new(&channel_name, direction)]
        } else {
            Vec::new()
        };

        let mut waived = BTreeSet::new();
        if waive_unannotated {
            waived.insert("custom.unannotated.cap".to_owned());
        }

        let eval = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);

        // Unannotated detection matches unannotated_names union.
        let mut expected_unannotated = unannotated_names(&host, &PROVIDER_REGISTRY);
        expected_unannotated.extend(unannotated_names(&child, &PROVIDER_REGISTRY));
        prop_assert_eq!(&eval.unannotated, &expected_unannotated);

        // Coupling mode and disclosure shape stay consistent.
        if include_channel {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected Union disclosure");
        } else {
            prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
            prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate disclosure");
        }

        // Exfiltration warnings fire iff host data reaches a child with >= L5FetchImpure.
        let expect_warning = include_channel && direction.carries_host_data() && child_fetches;
        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warning);
        if expect_warning {
            prop_assert_eq!(eval.exfiltration_warnings[0].channel.as_str(), channel_name.as_str());
            prop_assert!(eval.exfiltration_warnings[0].egress_capabilities.contains("http.fetch"));
        }

        // Unannotated provider refusal is lifted iff waived.
        let has_unannotated_refusal = eval
            .refusals
            .iter()
            .any(|r| matches!(r, EmbedRefusal::UnannotatedProviders { .. }));
        prop_assert_eq!(has_unannotated_refusal, include_unannotated && !waive_unannotated);
    }

    #[test]
    fn factory_discreetness_fail_closed_and_sense_key_projection_agreement(
        use_ambient_read in any::<bool>(),
        certified in any::<bool>(),
        partial in any::<bool>(),
        omit_declared in any::<bool>(),
    ) {
        let mut used_set = to_set(&["layout.self"]);
        if use_ambient_read {
            used_set.insert("fs.sandbox.read".to_owned());
        }
        let mut declared = used_set.clone();
        if omit_declared {
            declared.remove("layout.self");
        }

        let parsed = parse_used_caps_record(&used_set, certified, partial);
        // Current record invariants: a partial-scope record cannot be
        // certified, so that combination is refused at parse time.
        if certified && partial {
            prop_assert!(parsed.is_err());
            return Ok(());
        }
        prop_assert!(parsed.is_ok());
        if let Ok(used_caps) = parsed {
            let res = verify_factory_discreetness(&used_caps, &declared);
            if !certified || partial {
                prop_assert_eq!(res, Err(DiscreetnessRefusal::UncertifiedScan));
            } else if omit_declared {
                prop_assert_eq!(
                    res,
                    Err(DiscreetnessRefusal::UndeclaredUse {
                        undeclared: to_set(&["layout.self"]),
                    })
                );
            } else {
                prop_assert!(res.is_ok());
                if let Ok(proof) = res {
                    prop_assert_eq!(proof.used, used_set);
                    prop_assert_eq!(proof.declared, declared);
                    prop_assert_eq!(proof.ambient_reads.contains("fs.sandbox.read"), use_ambient_read);
                }
            }

            // Sense-key projection agrees on pure + AmbientRead partitions.
            let partition = used_caps.partition_by_purity();
            let proj = sense_key_projection(&partition);
            prop_assert!(proj.is_ok());
            if let Ok(p) = proj {
                prop_assert!(p.read_only.contains("layout.self"));
                prop_assert_eq!(p.read_only.contains("fs.sandbox.read"), use_ambient_read);
            }
        }
    }

    #[test]
    fn sense_key_projection_rejects_non_ambient_impurities_and_unmapped_entries(
        cap_name in "[a-z][a-z0-9_.]{1,12}",
        reject_kind in prop_oneof![
            Just(ImpurityKind::StateWrite),
            Just(ImpurityKind::ExternalIo),
            Just(ImpurityKind::CrossAppBridge),
            Just(ImpurityKind::Unknown),
        ],
    ) {
        let mut impurities = BTreeMap::new();
        impurities.insert(cap_name.clone(), reject_kind);
        let partition = PurityPartition {
            used_pure: to_set(&["layout.self"]),
            used_impure: BTreeSet::from([cap_name.clone()]),
            impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L5FetchImpure,
        };
        let err = sense_key_projection(&partition);
        prop_assert!(err.is_err());
        if let Err(refusal) = err {
            prop_assert_eq!(refusal.capability, cap_name);
            prop_assert_eq!(refusal.kind, reject_kind);
        }

        // Unmapped used_impure entry fails closed as Unknown.
        let unmapped = PurityPartition {
            used_pure: BTreeSet::new(),
            used_impure: BTreeSet::from(["orphan.impure".to_owned()]),
            impurities: BTreeMap::new(),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L5FetchImpure,
        };
        let unmapped_err = sense_key_projection(&unmapped);
        prop_assert!(unmapped_err.is_err());
        if let Err(refusal) = unmapped_err {
            prop_assert_eq!(refusal.kind, ImpurityKind::Unknown);
        }
    }

    #[test]
    fn cross_module_discreet_child_embed_emits_no_exfiltration_warnings(
        use_ambient_read in any::<bool>(),
        direction in direction_strategy(),
        channel_name in "[a-z][a-z0-9_.]{1,12}",
    ) {
        let mut child_set = to_set(&["layout.self"]);
        if use_ambient_read {
            child_set.insert("fs.sandbox.read".to_owned());
        }
        let used_caps = parse_used_caps_record(&child_set, true, false);
        prop_assert!(used_caps.is_ok());
        if let Ok(caps) = used_caps {
            prop_assert!(verify_factory_discreetness(&caps, &child_set).is_ok());
            let host = profile_of(&to_set(&["layout.self", "embed.slot"]));
            let child = profile_of(&child_set);
            let channels = [EmbedChannel::new(&channel_name, direction)];
            let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);
            prop_assert!(eval.exfiltration_warnings.is_empty());
        }
    }
}
