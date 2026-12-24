//! Property-based tests for `id_caps::embed_coupling` viewport vs data-coupled
//! classification, exfiltration warning generation, unannotated-provider
//! refusals/waivers, and uncertified-scan fail-closed invariants.

use std::collections::BTreeSet;

use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop::sample::select(vec![
        CouplingDirection::HostToChild,
        CouplingDirection::ChildToHost,
        CouplingDirection::Bidirectional,
    ])
}

fn pure_profile(certified: bool) -> CapabilityProfile {
    CapabilityProfile {
        pure: BTreeSet::from(["Screen".to_owned(), "Key".to_owned()]),
        impure: BTreeSet::new(),
        certified,
    }
}

fn egress_profile(certified: bool) -> CapabilityProfile {
    CapabilityProfile {
        pure: BTreeSet::from(["Screen".to_owned()]),
        impure: BTreeSet::from(["http.fetch".to_owned()]),
        certified,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_viewport_only_embed_has_separate_disclosure_and_no_exfiltration_warning(
        host_cert in any::<bool>(),
        child_cert in any::<bool>(),
        child_has_egress in any::<bool>(),
    ) {
        let host = pure_profile(host_cert);
        let child = if child_has_egress {
            egress_profile(child_cert)
        } else {
            pure_profile(child_cert)
        };
        let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Separate { .. }), "expected EmbedDisclosure");
        prop_assert!(eval.exfiltration_warnings.is_empty());
        prop_assert!(eval.unannotated.is_empty());
        prop_assert_eq!(eval.admitted(), host_cert && child_cert);
    }

    #[test]
    fn prop_coupled_channel_with_egress_child_warns_iff_channel_carries_host_data(
        channel_name in "[a-z][a-z0-9_\\-]{1,12}",
        direction in arb_direction(),
    ) {
        let host = pure_profile(true);
        let child = egress_profile(true);
        let ch = EmbedChannel::new(&channel_name, direction);
        let eval = evaluate_embed(&host, &child, &[ch], &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        prop_assert!(matches!(eval.disclosure, EmbedDisclosure::Union { .. }), "expected EmbedDisclosure");
        prop_assert!(eval.admitted());

        if direction.carries_host_data() {
            prop_assert_eq!(eval.exfiltration_warnings.len(), 1);
            prop_assert_eq!(eval.exfiltration_warnings[0].channel.as_str(), channel_name.as_str());
            prop_assert!(eval.exfiltration_warnings[0].egress_capabilities.contains("http.fetch"));
        } else {
            prop_assert!(eval.exfiltration_warnings.is_empty());
        }
    }

    #[test]
    fn prop_unannotated_providers_are_refused_unless_waived(
        unknown_cap in "[a-z]{3,8}\\.unannotated_150544z",
        waive_it in any::<bool>(),
    ) {
        let host = pure_profile(true);
        let child = CapabilityProfile {
            pure: BTreeSet::new(),
            impure: BTreeSet::from([unknown_cap.clone()]),
            certified: true,
        };
        prop_assert!(unannotated_names(&child, &PROVIDER_REGISTRY).contains(&unknown_cap));

        let waived = if waive_it {
            BTreeSet::from([unknown_cap.clone()])
        } else {
            BTreeSet::new()
        };
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert!(eval.unannotated.contains(&unknown_cap));

        if waive_it {
            prop_assert!(eval.admitted());
        } else {
            prop_assert!(!eval.admitted());
            prop_assert!(eval.refusals.iter().any(|r| matches!(
                r,
                EmbedRefusal::UnannotatedProviders { names } if names.contains(&unknown_cap)
            )), "expected EmbedRefusal");
        }
    }

    #[test]
    fn prop_uncertified_side_always_produces_uncertified_refusal(
        host_cert in any::<bool>(),
        child_cert in any::<bool>(),
    ) {
        let host = pure_profile(host_cert);
        let child = pure_profile(child_cert);
        let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);

        let has_host_refusal = eval.refusals.iter().any(|r| {
            matches!(r, EmbedRefusal::UncertifiedScan { side } if side == "host")
        });
        let has_child_refusal = eval.refusals.iter().any(|r| {
            matches!(r, EmbedRefusal::UncertifiedScan { side } if side == "child")
        });
        prop_assert_eq!(has_host_refusal, !host_cert);
        prop_assert_eq!(has_child_refusal, !child_cert);
        prop_assert_eq!(eval.admitted(), host_cert && child_cert);
    }
}
