//! Additive cross-module property tests for `id_caps::cap_class` and
//! `id_caps::embed_coupling` (Run 157, 220423z; Refs #20785, #4403, #25105).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT,
    CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedEvaluation, EmbedKind, EmbedRefusal,
    ExfiltrationWarning, evaluate_embed, unannotated_names,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn make_profile(names: &[&str]) -> CapabilityProfile {
    let set: BTreeSet<String> = names.iter().map(|n| (*n).to_owned()).collect();
    CapabilityProfile::from_names(&PROVIDER_REGISTRY, &set)
}

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

proptest! {
    #[test]
    fn cap_class_table_uniqueness_and_predicate_consistency(
        idx in 0usize..CAP_CLASSES.len(),
    ) {
        let mut seen = BTreeSet::new();
        for entry in CAP_CLASSES {
            prop_assert!(!entry.id.is_empty());
            prop_assert!(seen.insert(entry.id));
            prop_assert_eq!(cap_class(entry.id), Some(entry));
            prop_assert_eq!(resolve_cap_class(entry.id), entry);
            prop_assert!(is_known_cap_class(entry.id));
            prop_assert_eq!(entry.disclosing(), !entry.is_none());
            prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
            prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
            if entry.is_reserved() {
                prop_assert!(entry.disclosing());
                prop_assert!(!entry.is_none());
                prop_assert!(!entry.is_unknown());
            }
        }

        let selected = &CAP_CLASSES[idx];
        let resolved_once = resolve_cap_class(selected.id);
        let resolved_twice = resolve_cap_class(resolved_once.id);
        prop_assert_eq!(resolved_once, resolved_twice);

        prop_assert!(CAP_CLASS_TABLE_VERSION >= 3);
        prop_assert!(UNKNOWN_CAP_CLASS.disclosing());
        prop_assert!(UNKNOWN_CAP_CLASS.is_unknown());
        prop_assert!(!UNKNOWN_CAP_CLASS.is_none());
        prop_assert!(!UNKNOWN_CAP_CLASS.is_reserved());

        for reserved_id in [CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY, CLASS_NET_OUT] {
            let Some(entry) = cap_class(reserved_id) else {
                return Err(TestCaseError::fail("reserved class id must exist in CAP_CLASSES"));
            };
            prop_assert!(entry.is_reserved());
            prop_assert!(entry.disclosing());
        }
    }

    #[test]
    fn cap_class_unknown_ids_fail_closed_to_unknown_cap_class(
        suffix in "[a-z0-9._-]{1,24}",
    ) {
        let bogus = format!("unregistered.class.{suffix}");
        prop_assume!(!is_known_cap_class(&bogus));

        prop_assert!(cap_class(&bogus).is_none());
        prop_assert!(!is_known_cap_class(&bogus));

        let resolved = resolve_cap_class(&bogus);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
        prop_assert!(resolved.is_unknown());
        prop_assert!(!resolved.is_none());
    }

    #[test]
    fn provider_registry_class_for_name_fail_closed_and_catalog_aligned(
        unknown_suffix in "[a-z0-9._-]{1,24}",
    ) {
        for entry in PROVIDER_REGISTRY.entries() {
            let via_registry = PROVIDER_REGISTRY.class_for_name(entry.name);
            let via_manifest = entry.cap_class();
            let via_table = resolve_cap_class(entry.class);
            prop_assert_eq!(via_registry, via_manifest);
            prop_assert_eq!(via_manifest, via_table);
        }

        let unknown_provider = format!("x.unregistered.provider.{unknown_suffix}");
        prop_assume!(PROVIDER_REGISTRY.get(&unknown_provider).is_none());
        prop_assert_eq!(
            PROVIDER_REGISTRY.class_for_name(&unknown_provider),
            &UNKNOWN_CAP_CLASS
        );
    }

    #[test]
    fn embed_viewport_only_preserves_host_purity_and_separate_disclosure(
        host_reads_kv in any::<bool>(),
        child_fetches in any::<bool>(),
    ) {
        let host = if host_reads_kv {
            make_profile(&["layout.self", "embed.slot", "kv.get"])
        } else {
            make_profile(&["layout.self", "embed.slot"])
        };
        let child = if child_fetches {
            make_profile(&["Ui", "http.fetch"])
        } else {
            make_profile(&["Ui", "kv.set"])
        };
        let empty_waived = BTreeSet::new();

        let eval = evaluate_embed(&host, &child, &[], &empty_waived, &PROVIDER_REGISTRY);
        let expected_host_level = profile_purity_level(&host, &PROVIDER_REGISTRY);
        let expected_child_level = profile_purity_level(&child, &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        prop_assert_eq!(eval.host_reducer_level, expected_host_level);
        prop_assert_eq!(eval.child_level, expected_child_level);
        prop_assert!(eval.envelope_level >= eval.host_reducer_level);
        prop_assert!(eval.envelope_level >= eval.child_level);
        prop_assert_eq!(
            &eval.disclosure,
            &EmbedDisclosure::Separate { host, child }
        );
        prop_assert!(eval.exfiltration_warnings.is_empty());
        prop_assert!(eval.unannotated.is_empty());
        prop_assert!(eval.admitted());
    }

    #[test]
    fn embed_declared_channel_escalates_to_data_coupled_and_empty_name_ignored(
        channel_suffix in "[a-z0-9._-]{1,20}",
        direction in arb_direction(),
    ) {
        let host = make_profile(&["layout.self", "kv.get"]);
        let child = make_profile(&["Ui", "http.fetch"]);
        let empty_waived = BTreeSet::new();

        // Empty-named channels must not escalate an otherwise viewport-only embed.
        let empty_channels = [EmbedChannel::new("", direction)];
        let eval_empty = evaluate_embed(&host, &child, &empty_channels, &empty_waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(eval_empty.kind, EmbedKind::ViewportOnly);
        prop_assert!(eval_empty.exfiltration_warnings.is_empty());

        // Non-empty channel escalates to DataCoupled with Union disclosure.
        let ch_name = format!("ch.{channel_suffix}");
        let channels = [EmbedChannel::new(&ch_name, direction)];
        let eval = evaluate_embed(&host, &child, &channels, &empty_waived, &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        prop_assert_eq!(eval.host_reducer_level, eval.envelope_level);
        prop_assert!(eval.host_reducer_level >= profile_purity_level(&host, &PROVIDER_REGISTRY));
        prop_assert!(eval.host_reducer_level >= eval.child_level);
        prop_assert_eq!(
            &eval.disclosure,
            &EmbedDisclosure::Union {
                merged: host.upsert(&child),
            }
        );
        prop_assert!(eval.admitted());
    }

    #[test]
    fn embed_exfiltration_warning_iff_host_data_reaches_egress_child(
        channel_suffix in "[a-z0-9._-]{1,20}",
        direction in arb_direction(),
        child_has_egress in any::<bool>(),
    ) {
        let host = make_profile(&["layout.self"]);
        let child = if child_has_egress {
            make_profile(&["Ui", "http.fetch"])
        } else {
            make_profile(&["Ui", "kv.set"])
        };
        let ch_name = format!("props.{channel_suffix}");
        let channels = [
            EmbedChannel::new(&ch_name, direction),
            EmbedChannel::new(&ch_name, direction),
        ];
        let empty_waived = BTreeSet::new();

        let eval = evaluate_embed(&host, &child, &channels, &empty_waived, &PROVIDER_REGISTRY);
        let expect_warning = direction.carries_host_data() && child_has_egress;

        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warning);
        if expect_warning {
            // Duplicate channel declarations deduplicate to one warning.
            prop_assert_eq!(eval.exfiltration_warnings.len(), 1);
            let warning = &eval.exfiltration_warnings[0];
            prop_assert_eq!(warning.channel.as_str(), ch_name.as_str());
            prop_assert_eq!(warning.child_level, eval.child_level);
            prop_assert!(!warning.egress_capabilities.is_empty());
            for cap in &warning.egress_capabilities {
                prop_assert!(
                    PROVIDER_REGISTRY.min_purity_level_for_name(cap) >= PurityLevel::L5FetchImpure
                );
            }
        }
    }

    #[test]
    fn embed_unannotated_providers_fail_closed_and_waiver_never_lowers_purity(
        s1 in "[a-z0-9]{1,12}",
        s2 in "[a-z0-9]{1,12}",
    ) {
        prop_assume!(s1 != s2);
        let u1 = format!("x.unknown.cap.{s1}");
        let u2 = format!("x.unknown.cap.{s2}");
        prop_assume!(PROVIDER_REGISTRY.get(&u1).is_none());
        prop_assume!(PROVIDER_REGISTRY.get(&u2).is_none());

        // Cross-module fail-closed parity: unannotated names also resolve to UNKNOWN_CAP_CLASS.
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&u1), &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&u2), &UNKNOWN_CAP_CLASS);

        let host = make_profile(&["layout.self"]);
        let child_names = BTreeSet::from(["Ui".to_owned(), u1.clone(), u2.clone()]);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let expected_unannotated = BTreeSet::from([u1.clone(), u2.clone()]);
        prop_assert_eq!(unannotated_names(&child, &PROVIDER_REGISTRY), expected_unannotated.clone());

        // No waiver -> refused with both unannotated names.
        let empty = BTreeSet::new();
        let eval_none = evaluate_embed(&host, &child, &[], &empty, &PROVIDER_REGISTRY);
        prop_assert!(!eval_none.admitted());
        prop_assert_eq!(eval_none.child_level, PurityLevel::UnscopedImpure);
        prop_assert_eq!(eval_none.unannotated, expected_unannotated.clone());
        prop_assert_eq!(
            eval_none.refusals,
            vec![EmbedRefusal::UnannotatedProviders {
                names: expected_unannotated.clone(),
            }]
        );

        // Partial waiver -> still refused with remaining unwaived name.
        let partial = BTreeSet::from([u1]);
        let eval_partial = evaluate_embed(&host, &child, &[], &partial, &PROVIDER_REGISTRY);
        prop_assert!(!eval_partial.admitted());
        prop_assert_eq!(
            eval_partial.refusals,
            vec![EmbedRefusal::UnannotatedProviders {
                names: BTreeSet::from([u2]),
            }]
        );

        // Full waiver -> admitted, but unannotated list and UnscopedImpure level stay intact.
        let eval_full = evaluate_embed(&host, &child, &[], &expected_unannotated, &PROVIDER_REGISTRY);
        prop_assert!(eval_full.admitted());
        prop_assert_eq!(eval_full.unannotated, expected_unannotated);
        prop_assert_eq!(eval_full.child_level, PurityLevel::UnscopedImpure);
    }

    #[test]
    fn embed_uncertified_scan_refused_regardless_of_waivers(
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
    ) {
        prop_assume!(!host_certified || !child_certified);
        let mut host = make_profile(&["layout.self"]);
        let mut child = make_profile(&["Ui"]);
        host.certified = host_certified;
        child.certified = child_certified;

        let empty = BTreeSet::new();
        let eval = evaluate_embed(&host, &child, &[], &empty, &PROVIDER_REGISTRY);
        prop_assert!(!eval.admitted());

        if !host_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }), "expected EmbedRefusal::UncertifiedScan for host side");
        }
        if !child_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            }), "expected EmbedRefusal::UncertifiedScan for child side");
        }
    }

    #[test]
    fn embed_serde_json_roundtrip_and_deny_unknown_fields(
        channel_suffix in "[a-z0-9._-]{1,16}",
        direction in arb_direction(),
    ) {
        let host = make_profile(&["layout.self"]);
        let child = make_profile(&["Ui", "http.fetch"]);
        let ch = EmbedChannel::new(&format!("wire.{channel_suffix}"), direction);
        let empty = BTreeSet::new();

        // Channel roundtrip + deny_unknown_fields.
        let Ok(mut ch_val) = serde_json::to_value(&ch) else {
            return Err(TestCaseError::fail("EmbedChannel must serialize to JSON"));
        };
        let Ok(ch_rt) = serde_json::from_value::<EmbedChannel>(ch_val.clone()) else {
            return Err(TestCaseError::fail("EmbedChannel must deserialize cleanly"));
        };
        prop_assert_eq!(ch_rt, ch.clone());

        if let Some(obj) = ch_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<EmbedChannel>(ch_val).is_err());

        // Full EmbedEvaluation roundtrip.
        let eval = evaluate_embed(&host, &child, &[ch], &empty, &PROVIDER_REGISTRY);
        let Ok(json_str) = serde_json::to_string(&eval) else {
            return Err(TestCaseError::fail("EmbedEvaluation must serialize to JSON"));
        };
        let Ok(eval_rt) = serde_json::from_str::<EmbedEvaluation>(&json_str) else {
            return Err(TestCaseError::fail("EmbedEvaluation must deserialize cleanly"));
        };
        prop_assert_eq!(eval_rt, eval.clone());

        // ExfiltrationWarning deny_unknown_fields check when present.
        if let Some(warning) = eval.exfiltration_warnings.first() {
            let Ok(mut w_val) = serde_json::to_value(warning) else {
                return Err(TestCaseError::fail("ExfiltrationWarning must serialize"));
            };
            if let Some(obj) = w_val.as_object_mut() {
                obj.insert("rogue_field".to_owned(), serde_json::json!(123));
            }
            prop_assert!(serde_json::from_value::<ExfiltrationWarning>(w_val).is_err());
        }
    }
}
