#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_known_cap() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("layout.self".to_owned()),
        Just("embed.slot".to_owned()),
        Just("kv.get".to_owned()),
        Just("time.tick".to_owned()),
        Just("http.fetch".to_owned()),
        Just("Ui".to_owned()),
    ]
}

fn arb_unknown_cap() -> impl Strategy<Value = String> {
    r"[a-z]{3,6}\.unregistered_[a-z]{3,6}"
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
    fn viewport_only_embed_preserves_host_level_and_separates_disclosure(
        host_caps in prop::collection::btree_set(arb_known_cap(), 0..4),
        child_caps in prop::collection::btree_set(arb_known_cap(), 0..4),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert!(eval.unannotated.is_empty());
        prop_assert!(eval.admitted());
        prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        prop_assert_eq!(eval.envelope_level, eval.host_reducer_level.max(eval.child_level));
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate");
        prop_assert!(eval.exfiltration_warnings.is_empty());
    }

    #[test]
    fn declared_channel_forces_data_coupled_and_warns_iff_host_data_reaches_egress(
        host_caps in prop::collection::btree_set(arb_known_cap(), 0..4),
        mut child_caps in prop::collection::btree_set(arb_known_cap(), 0..3),
        has_egress in any::<bool>(),
        direction in arb_direction(),
        chan_name in "[a-z][a-z0-9_]{1,12}",
    ) {
        if has_egress {
            child_caps.insert("http.fetch".to_owned());
        } else {
            child_caps.remove("http.fetch");
        }
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let channels = [EmbedChannel::new(&chan_name, direction)];
        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        prop_assert_eq!(eval.host_reducer_level, eval.envelope_level);
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected Union");

        let expected_warn = direction.carries_host_data() && has_egress;
        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expected_warn);
    }

    #[test]
    fn unannotated_providers_fail_closed_unless_explicitly_waived(
        unknown_host in prop::collection::btree_set(arb_unknown_cap(), 1..3),
        unknown_child in prop::collection::btree_set(arb_unknown_cap(), 0..2),
        waive_all in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &unknown_host);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &unknown_child);

        prop_assert_eq!(unannotated_names(&host, &PROVIDER_REGISTRY), unknown_host.clone());

        let mut all_unknown = unknown_host.clone();
        all_unknown.extend(unknown_child);
        let waived = if waive_all {
            all_unknown.clone()
        } else {
            BTreeSet::new()
        };

        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(&eval.unannotated, &all_unknown);
        // Unannotated providers stay at fail-closed top even when waived
        prop_assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);

        if waive_all {
            prop_assert!(eval.admitted());
        } else {
            prop_assert!(!eval.admitted());
            prop_assert!(eval.refusals.iter().any(|r| matches!(
                r,
                EmbedRefusal::UnannotatedProviders { names } if *names == all_unknown
            )), "expected UnannotatedProviders");
        }
    }

    #[test]
    fn empty_channel_name_does_not_escalate_viewport_embed(
        direction in arb_direction(),
    ) {
        let host = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["layout.self".to_owned()]),
        );
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["http.fetch".to_owned()]),
        );
        let channels = [EmbedChannel::new("", direction)];
        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);
        prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        prop_assert!(eval.exfiltration_warnings.is_empty());
    }
}
