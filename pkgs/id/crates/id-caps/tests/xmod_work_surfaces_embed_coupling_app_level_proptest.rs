#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `work_surfaces`, `embed_coupling`,
//! and `app_level`.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DeclaredLevel, InputClass, check_declared, derive_level, embed_levels,
    integrate_levels,
};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{CouplingDirection, EmbedChannel, EmbedKind, evaluate_embed};
use id_caps::role_config::RoleRegistry;
use id_caps::used_caps::UsedCaps;
use id_caps::work_surfaces::{
    BoardDefinition, ItemDraft, Priority, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const INPUT_CLASSES: [InputClass; 5] = [
    InputClass::Declared,
    InputClass::Journal,
    InputClass::GraphSnapshot,
    InputClass::ExternalCaptures,
    InputClass::PhaseRecords,
];

const SAMPLE_CAPS: [&str; 6] = [
    "time.now",
    "random.u64",
    "kv.get",
    "kv.set",
    "http.fetch",
    "chat.say",
];

fn arb_classes() -> impl Strategy<Value = BTreeSet<InputClass>> {
    proptest::collection::btree_set(0usize..INPUT_CLASSES.len(), 0..=5)
        .prop_map(|idxs| idxs.into_iter().map(|i| INPUT_CLASSES[i]).collect())
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (arb_classes(), any::<bool>(), any::<bool>()).prop_map(|(classes, outward, certified)| {
        AppLevel {
            classes,
            outward,
            certified,
        }
    })
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(0usize..SAMPLE_CAPS.len(), 0..=5).prop_map(|idxs| {
        idxs.into_iter()
            .map(|i| SAMPLE_CAPS[i].to_owned())
            .collect()
    })
}

proptest! {
    #[test]
    fn app_level_union_cover_and_declared_check_invariants(
        a in arb_app_level(),
        b in arb_app_level(),
        decl_classes in arb_classes(),
        decl_outward in any::<bool>(),
    ) {
        // Union is commutative, idempotent, and monotone in classes/outward.
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&a), a.clone());
        let integrated = integrate_levels(&a, &b);
        prop_assert_eq!(&integrated, &a.union(&b));
        prop_assert_eq!(integrated.certified, a.certified && b.certified);

        // Embed levels preserve host & slot certification independently.
        let embedded = embed_levels(a.clone(), vec![b.clone()]);
        prop_assert_eq!(embedded.rank_vector(), vec![a.rank(), b.rank()]);
        prop_assert_eq!(embedded.all_certified(), a.certified && b.certified);

        // Declared level check agrees with AppLevel::covers.
        let declared = DeclaredLevel {
            classes: decl_classes,
            outward: decl_outward,
        };
        let check = check_declared(&declared, &a);
        prop_assert_eq!(check.is_ok(), declared.as_level().covers(&a));
    }

    #[test]
    fn embed_coupling_evaluates_viewport_vs_data_coupled_and_derives_consistent_levels(
        host_caps in arb_cap_subset(),
        child_caps in arb_cap_subset(),
        has_channel in any::<bool>(),
        host_to_child in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let dir = if host_to_child {
            CouplingDirection::HostToChild
        } else {
            CouplingDirection::ChildToHost
        };
        let channels = if has_channel {
            vec![EmbedChannel::new("chan-1", dir)]
        } else {
            Vec::new()
        };
        let eval = evaluate_embed(&host, &child, &channels, &BTreeSet::new(), &PROVIDER_REGISTRY);

        prop_assert!(eval.host_reducer_level <= eval.envelope_level);
        prop_assert!(eval.child_level <= eval.envelope_level);
        if has_channel {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
        } else if eval.vector.breaches.is_empty() {
            prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        }

        // Cross-check UsedCaps -> AppLevel derivation on the same child set.
        // Contract #25003: certified records are sealed by the analyzer, so
        // the cross-check runs on the uncertified record the public
        // constructor can mint and asserts it is not certified.
        let used = UsedCaps::new(
            child_caps,
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(!derived.certified);
    }

    #[test]
    fn work_surfaces_board_claim_lease_and_expiry_invariants(
        title in "[A-Za-z0-9 ]{3,24}",
        t0 in 100u64..10_000,
        lease_secs in 5u64..300,
    ) {
        let mut surfaces = WorkSurfaces::new("world-audit");
        let owner = SurfaceActor::owner("alice");
        let registry = RoleRegistry::new("world-audit");

        let mut def = BoardDefinition::starter("sprint");
        def.claim_lease_secs = lease_secs;
        let ver = surfaces.define_board(&owner, def, t0).unwrap();
        prop_assert_eq!(ver, 1);

        let item_id = surfaces
            .create_item(
                &registry,
                &owner,
                "sprint",
                ItemDraft {
                    title: title.trim().to_owned() + "x",
                    description: String::new(),
                    priority: Priority::Normal,
                    blocked_by: BTreeSet::new(),
                    artifacts: Vec::new(),
                },
                t0 + 1,
            )
            .unwrap();

        let claim = surfaces
            .claim(&registry, &owner, "sprint", item_id, 1, t0 + 2)
            .unwrap();
        prop_assert_eq!(claim.expires_at, t0 + 2 + lease_secs);

        // Before expiry nothing expires; at expiry the claim is reclaimed.
        prop_assert!(surfaces.expire_claims(t0 + 2 + lease_secs - 1).is_empty());
        let expired = surfaces.expire_claims(t0 + 2 + lease_secs);
        prop_assert_eq!(expired, vec![("sprint".to_owned(), item_id)]);
    }
}
