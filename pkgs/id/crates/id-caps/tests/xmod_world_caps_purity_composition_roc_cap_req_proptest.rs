#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `world_caps::purity`,
//! `composition_purity`, and `roc_cap_req`.

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, PinnedPurityEnvelope, SlotCompositionSpec,
    evaluate_dual_vector, evaluate_purity_regression_gate, evaluate_workspace_purity,
    profile_purity_level,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

const SCALAR_REQUEST_CAPS: [&str; 5] = [
    "time.now",
    "random.u64",
    "http.fetch",
    "client.notify",
    "client.file.read",
];

const SAMPLE_REGISTRY_CAPS: [&str; 10] = [
    "time.now",
    "random.u64",
    "http.fetch",
    "client.notify",
    "client.file.read",
    "kv.get",
    "kv.set",
    "chat.say",
    "notify",
    "device.info",
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    (0usize..ALL_PURITY_LEVELS.len()).prop_map(|i| ALL_PURITY_LEVELS[i])
}

fn arb_mode() -> impl Strategy<Value = CompositionMode> {
    prop_oneof![
        Just(CompositionMode::Embed),
        Just(CompositionMode::Integrate)
    ]
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(0usize..SAMPLE_REGISTRY_CAPS.len(), 0..=6).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| SAMPLE_REGISTRY_CAPS[i].to_owned())
            .collect()
    })
}

fn arb_scalar_cap_vec() -> impl Strategy<Value = Vec<&'static str>> {
    proptest::collection::vec(0usize..SCALAR_REQUEST_CAPS.len(), 0..=5)
        .prop_map(|idxs| idxs.into_iter().map(|i| SCALAR_REQUEST_CAPS[i]).collect())
}

fn doc_from_caps(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: Vec::new(),
    }
}

proptest! {
    #[test]
    fn purity_level_lattice_and_wire_round_trip(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        // Lattice algebra: commutative, associative, idempotent, bounded.
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);

        // Ordinal strictly tracks ordering and stays in 1..=7.
        prop_assert!((1..=7).contains(&a.ordinal()));
        prop_assert_eq!(a < b, a.ordinal() < b.ordinal());
        prop_assert_eq!(a.is_certified(), a < PurityLevel::UnscopedImpure);

        // Wire name round-trip is lossless.
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
    }

    #[test]
    fn dual_vector_composition_respects_lattice_and_isolation(
        mode in arb_mode(),
        parent_caps in arb_cap_subset(),
        child_caps in arb_cap_subset(),
        shared_channel in proptest::option::of("[a-z]{3,8}"),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let parent_level = profile_purity_level(&parent, &PROVIDER_REGISTRY);
        let child_level = profile_purity_level(&child, &PROVIDER_REGISTRY);
        let joined = parent_level.join(child_level);

        let mut shared = BTreeSet::new();
        if let Some(ch) = shared_channel {
            shared.insert(ch);
        }

        let vec = evaluate_dual_vector(mode, &parent, &child, &shared, &PROVIDER_REGISTRY);

        // Fundamental dual-vector lattice invariant.
        prop_assert!(vec.self_level <= vec.envelope_level);
        prop_assert_eq!(vec.envelope_level, joined);

        match mode {
            CompositionMode::Integrate => {
                prop_assert_eq!(vec.self_level, joined);
                prop_assert!(vec.breaches.is_empty());
                prop_assert!(!vec.escalated_to_integrate);
            }
            CompositionMode::Embed => {
                if !shared.is_empty() {
                    prop_assert!(vec.escalated_to_integrate);
                    prop_assert_eq!(vec.self_level, joined);
                } else if vec.breaches.is_empty() {
                    prop_assert_eq!(vec.self_level, parent_level);
                    prop_assert!(!vec.escalated_to_integrate);
                }
            }
        }
    }

    #[test]
    fn uncertified_profile_fails_closed_to_unscoped_impure(
        caps in arb_cap_subset(),
    ) {
        let mut profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &caps);
        profile.certified = false;
        prop_assert_eq!(
            profile_purity_level(&profile, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }

    #[test]
    fn workspace_purity_self_pin_always_passes_regression_gate(
        host_caps in arb_cap_subset(),
        slot_a_caps in arb_cap_subset(),
        slot_b_caps in arb_cap_subset(),
        mode_a in arb_mode(),
        mode_b in arb_mode(),
        same_slot_id in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_caps);
        let slots = vec![
            SlotCompositionSpec {
                slot_id: "slot-a".to_owned(),
                app_id: "app-a".to_owned(),
                mode: mode_a,
                child_profile: CapabilityProfile::from_names(&PROVIDER_REGISTRY, &slot_a_caps),
                shared_writable_channels: BTreeSet::new(),
            },
            SlotCompositionSpec {
                slot_id: if same_slot_id { "slot-a" } else { "slot-b" }.to_owned(),
                app_id: "app-b".to_owned(),
                mode: mode_b,
                child_profile: CapabilityProfile::from_names(&PROVIDER_REGISTRY, &slot_b_caps),
                shared_writable_channels: BTreeSet::new(),
            },
        ];

        let observed = evaluate_workspace_purity(&host, &slots, &PROVIDER_REGISTRY);
        prop_assert!(observed.self_level <= observed.envelope_level);

        let pinned = PinnedPurityEnvelope::from_workspace(&observed, false);
        let verdict =
            evaluate_purity_regression_gate(&pinned, &host, &slots, &PROVIDER_REGISTRY);
        prop_assert!(verdict.passed);
        prop_assert!(verdict.regressions.is_empty());
        prop_assert_eq!(verdict.observed, observed);
    }

    #[test]
    fn roc_cap_req_and_compose_enforce_purity_and_order_independence(
        caps in arb_scalar_cap_vec(),
        purity in arb_purity_level(),
    ) {
        let doc = doc_from_caps(&caps);
        let mut reversed_caps = caps.clone();
        reversed_caps.reverse();
        let reversed_doc = doc_from_caps(&reversed_caps);

        if caps.is_empty() {
            let req = generate_cap_req(&doc, purity);
            let res = generate_cap_result(&doc, purity);
            let composed = compose_capability_declarations(&doc, purity);
            if purity == PurityLevel::L1Pure {
                prop_assert_eq!(req.unwrap(), "");
                prop_assert_eq!(res.unwrap(), "");
                prop_assert_eq!(composed.unwrap(), None);
            } else {
                prop_assert!(req.is_err());
                prop_assert!(res.is_err());
                prop_assert!(composed.is_err());
            }
            return Ok(());
        }

        let max_needed = caps
            .iter()
            .fold(PurityLevel::L1Pure, |acc, name| {
                acc.join(PROVIDER_REGISTRY.min_purity_level_for_name(name))
            });
        let req = generate_cap_req(&doc, purity);
        let req_rev = generate_cap_req(&reversed_doc, purity);

        if max_needed <= purity {
            let src = req.unwrap();
            let src_rev = req_rev.unwrap();
            prop_assert_eq!(&src, &src_rev);
            prop_assert!(src.contains("CapReq := ["));
        } else {
            prop_assert!(req.is_err());
            prop_assert!(req_rev.is_err());
        }

        // Compose never returns a partial pair: succeeds iff both req and result succeed.
        let res = generate_cap_result(&doc, purity);
        let composed = compose_capability_declarations(&doc, purity);
        prop_assert_eq!(composed.is_ok(), res.is_ok());
        if let Ok(Some(decls)) = composed {
            prop_assert!(decls.cap_req.contains("CapReq := ["));
            prop_assert!(decls.cap_result.contains("Refused({ code : Str })"), "condition must hold");
        }
    }
}
