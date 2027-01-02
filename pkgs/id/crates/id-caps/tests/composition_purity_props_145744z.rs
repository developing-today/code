//! Property-based tests for `id_caps::composition_purity` (Run `145744z`).
//!
//! Covers `CompositionMode` serde/wire labels, `CapabilityProfile` classification
//! (`from_names`, wildcard `"*"` fail-closed impurity, `<unknown>` uncertified
//! fail-closed), `upsert` commutativity/associativity/idempotence, `evaluate`
//! `Embed` isolation vs. `Integrate` unification, `check_cross_boundary_call`
//! refusal and `CapError` mapping, `build_ledgers` topology, and
//! `evaluate_dual_vector` / `profile_purity_level` lattice monotonicity
//! (`self_level <= envelope_level`) including B1/B2/B3 embed breach escalation.
//!
//! Refs #5994.

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, EmbedBreach,
    ISOLATION_BOUNDARY_VIOLATION, build_ledgers, check_cross_boundary_call, evaluate,
    evaluate_dual_vector, profile_purity_level,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;

const PURE_POOL: &[&str] = &["Ui", "Line", "RocJson", "RocText", "layout.self"];
const IMPURE_POOL: &[&str] = &[
    "time.now",
    "http.fetch",
    "fs.sandbox.read",
    "kv.get",
    "clipboard.read",
    "clipboard.write",
    "layout.inspect.page",
    "ipc.call",
    "portal.send",
];

fn subset_from(pool: &'static [&'static str]) -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(0..pool.len(), 0..=pool.len()).prop_map(move |indices| {
        indices
            .into_iter()
            .map(|idx| pool[idx].to_owned())
            .collect()
    })
}

fn arb_cap_names() -> impl Strategy<Value = BTreeSet<String>> {
    (subset_from(PURE_POOL), subset_from(IMPURE_POOL), any::<bool>()).prop_map(
        |(mut pure, impure, add_unknown)| {
            pure.extend(impure);
            if add_unknown {
                pure.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
            }
            pure
        },
    )
}

proptest! {
    #[test]
    fn prop_capability_profile_from_names_partitions_cleanly_and_fails_closed_on_unknown(
        names in arb_cap_names(),
    ) {
        let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
        prop_assert!(profile.pure.is_disjoint(&profile.impure));
        prop_assert_eq!(profile.all(), names);
        prop_assert_eq!(profile.total_count(), profile.pure_count() + profile.impure_count());
        prop_assert_eq!(profile.is_empty(), profile.total_count() == 0);
        prop_assert_eq!(profile.certified, !profile.contains(UNKNOWN_CAP_USAGE_KEY));
        prop_assert_eq!(profile.is_pure(), profile.certified && profile.impure.is_empty());

        for name in &profile.pure {
            prop_assert!(profile.contains(name));
        }
        for name in &profile.impure {
            prop_assert!(profile.contains(name));
        }
    }

    #[test]
    fn prop_capability_profile_upsert_is_commutative_associative_and_idempotent(
        a_names in arb_cap_names(),
        b_names in arb_cap_names(),
        c_names in arb_cap_names(),
    ) {
        let a = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &a_names);
        let b = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &b_names);
        let c = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_names);

        // Idempotence & empty identity
        prop_assert_eq!(a.upsert(&a), a.clone());
        let empty = CapabilityProfile::empty_pure();
        prop_assert_eq!(a.upsert(&empty), a.clone());
        prop_assert_eq!(empty.upsert(&a), a.clone());

        // Commutativity
        prop_assert_eq!(a.upsert(&b), b.upsert(&a));

        // Associativity
        prop_assert_eq!(a.upsert(&b).upsert(&c), a.upsert(&b.upsert(&c)));

        // Purity preservation iff both pure
        let ab = a.upsert(&b);
        prop_assert_eq!(ab.is_pure(), a.is_pure() && b.is_pure());
    }

    #[test]
    fn prop_evaluate_embed_isolates_and_integrate_unifies(
        parent_names in arb_cap_names(),
        child_names in arb_cap_names(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embed.is_isolated());
        prop_assert!(!embed.is_unified());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(&embed.parent_effective, &parent);
        prop_assert_eq!(&embed.child_effective, &child);
        prop_assert!(embed.unified.is_none());
        prop_assert!(embed.unified_disclosure.is_none());

        let integrate = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!integrate.is_isolated());
        prop_assert!(integrate.is_unified());
        prop_assert!(integrate.allow_direct_ipc);
        let expected_merged = parent.upsert(&child);
        prop_assert_eq!(&integrate.parent_effective, &expected_merged);
        prop_assert_eq!(&integrate.child_effective, &expected_merged);
        prop_assert_eq!(integrate.unified.as_ref(), Some(&expected_merged));
        prop_assert_eq!(&integrate.parent_disclosure, &integrate.child_disclosure);
        prop_assert_eq!(integrate.unified_disclosure.as_ref(), Some(&integrate.parent_disclosure));
    }

    #[test]
    fn prop_cross_boundary_call_refused_in_embed_and_allowed_in_integrate(
        source in "[a-z0-9_-]{1,16}",
        target in "[a-z0-9_-]{1,16}",
        cap in "[a-z0-9_.]{1,20}",
    ) {
        prop_assert!(check_cross_boundary_call(CompositionMode::Integrate, &source, &target, &cap).is_ok());

        let err = check_cross_boundary_call(CompositionMode::Embed, &source, &target, &cap);
        prop_assert!(err.is_err());
        if let Err(refusal) = err {
            prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
            prop_assert_eq!(&refusal.source_app, &source);
            prop_assert_eq!(&refusal.target_app, &target);
            prop_assert_eq!(&refusal.capability, &cap);
            let rendered = format!("{refusal}");
            prop_assert!(rendered.contains(ISOLATION_BOUNDARY_VIOLATION));
            prop_assert!(rendered.contains(&source));
            prop_assert!(rendered.contains(&target));
            let _wire_err = refusal.to_cap_error();
        }
    }

    #[test]
    fn prop_dual_vector_always_satisfies_lattice_invariant_and_breach_escalation(
        parent_names in arb_cap_names(),
        child_names in arb_cap_names(),
        shared_channel in prop::option::of("[a-z]{3,10}"),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let mut channels = BTreeSet::new();
        if let Some(ch) = shared_channel.clone() {
            channels.insert(ch);
        }

        let vec_embed = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_embed.self_level <= vec_embed.envelope_level);
        if shared_channel.is_some() {
            prop_assert!(vec_embed.escalated_to_integrate);
            prop_assert_eq!(vec_embed.self_level, vec_embed.envelope_level);
            prop_assert!(vec_embed
                .breaches
                .iter()
                .any(|b| matches!(b, EmbedBreach::SharedWritableChannel { .. })));
        }
        if vec_embed.escalated_to_integrate {
            prop_assert_eq!(vec_embed.self_level, vec_embed.envelope_level);
        }

        let vec_int = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent,
            &child,
            &channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(vec_int.self_level, vec_int.envelope_level);
        prop_assert!(vec_int.breaches.is_empty());
        prop_assert!(!vec_int.escalated_to_integrate);
    }

    #[test]
    fn prop_build_ledgers_preserves_mode_topology(
        parent_grants in subset_from(PURE_POOL),
        child_grants in subset_from(IMPURE_POOL),
        ceiling in subset_from(PURE_POOL),
    ) {
        let iso = build_ledgers(CompositionMode::Embed, &parent_grants, &child_grants, &ceiling);
        prop_assert!(matches!(iso, CompositionLedgers::Isolated { .. }));

        let uni = build_ledgers(CompositionMode::Integrate, &parent_grants, &child_grants, &ceiling);
        prop_assert!(matches!(uni, CompositionLedgers::Unified(_)));
    }
}

#[test]
fn wildcard_fails_closed_impure_and_pure_embed_preserves_l1_self_level() {
    let mut wild = BTreeSet::new();
    wild.insert(String::from("*"));
    let wild_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &wild);
    assert!(!wild_profile.is_pure());
    assert!(!wild_profile.impure.is_empty());

    let mut parent_names = BTreeSet::new();
    parent_names.insert(String::from("Ui"));
    parent_names.insert(String::from("layout.self"));
    let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
    assert_eq!(
        profile_purity_level(&parent, &PROVIDER_REGISTRY),
        PurityLevel::L1Pure
    );

    let mut child_names = BTreeSet::new();
    child_names.insert(String::from("http.fetch"));
    let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

    let vec = evaluate_dual_vector(
        CompositionMode::Embed,
        &parent,
        &child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(vec.self_level, PurityLevel::L1Pure);
    assert!(vec.envelope_level > PurityLevel::L1Pure);
    assert!(vec.breaches.is_empty());
    assert!(!vec.escalated_to_integrate);
}

#[test]
fn composition_mode_labels_and_serde_roundtrip() {
    for (mode, expected) in [
        (CompositionMode::Embed, "embed"),
        (CompositionMode::Integrate, "integrate"),
    ] {
        assert_eq!(mode.as_str(), expected);
        assert_eq!(mode.is_embed(), mode == CompositionMode::Embed);
        assert_eq!(mode.is_integrate(), mode == CompositionMode::Integrate);
        let encoded = serde_json::to_string(&mode);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            assert_eq!(json, format!("\"{expected}\""));
            let decoded: Result<CompositionMode, _> = serde_json::from_str(&json);
            assert_eq!(decoded.ok(), Some(mode));
        }
    }
}
