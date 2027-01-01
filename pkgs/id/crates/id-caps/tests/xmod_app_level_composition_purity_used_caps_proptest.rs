//! Cross-module property-based invariants across `app_level`,
//! `composition_purity`, and `used_caps`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, derive_level,
    embed_levels, integrate_levels,
};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, PinnedPurityEnvelope,
    SlotCompositionSpec, check_cross_boundary_call, evaluate, evaluate_dual_vector,
    evaluate_purity_regression_gate, evaluate_workspace_purity, profile_purity_level,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const SAMPLE_CAPS: &[&str] = &[
    "Key",
    "Screen",
    "RocJson",
    "time.now",
    "kv.get",
    "kv.set",
    "device.info",
    "http.fetch",
    "ipc.call",
    "notify",
];

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        proptest::sample::select(SAMPLE_CAPS).prop_map(str::to_owned),
        0..=SAMPLE_CAPS.len(),
    )
}

fn build_used_caps(caps: &BTreeSet<String>, certified: bool) -> UsedCaps {
    if !certified {
        return UsedCaps::new(
            caps.clone(),
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .expect("uncertified UsedCaps::new must succeed");
    }
    let used_json: Vec<serde_json::Value> = caps
        .iter()
        .map(|s| serde_json::Value::String(s.clone()))
        .collect();
    let rec = serde_json::json!({
        "v": 1,
        "subject": "proptest-app",
        "used": used_json,
        "certified": true,
        "entry_points": ["main"],
        "scope": "whole-world",
    });
    let (_subject, parsed) =
        UsedCaps::parse_record(&rec.to_string()).expect("valid certified record must parse");
    parsed
}

proptest! {
    #[test]
    fn used_caps_record_roundtrip_agrees_with_app_level_and_profile(
        caps in arb_cap_set(),
        certified in any::<bool>(),
    ) {
        let used = build_used_caps(&caps, certified);
        let encoded = used.to_record_string("proptest-app");
        let (subject, decoded) = UsedCaps::parse_record(&encoded)
            .expect("to_record_string output must parse cleanly");
        prop_assert_eq!(subject, "proptest-app");
        prop_assert_eq!(&decoded, &used);

        let level = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert_eq!(level.certified, certified);

        let profile = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &used);
        prop_assert_eq!(profile.certified, certified);

        let partition = used.partition_by_purity_with(&PROVIDER_REGISTRY);
        let profile_level = profile_purity_level(&profile, &PROVIDER_REGISTRY);
        prop_assert_eq!(profile_level, partition.derived_level);
    }

    #[test]
    fn uncertified_used_caps_fails_closed_across_modules(caps in arb_cap_set()) {
        let used = build_used_caps(&caps, false);
        prop_assert!(!used.is_certified_pure_with(&PROVIDER_REGISTRY));

        let level = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(!level.certified);
        prop_assert_eq!(level.rank(), None);

        let declared = DeclaredLevel {
            classes: level.classes.clone(),
            outward: level.outward,
        };
        let refusal = check_declared(&declared, &level)
            .expect_err("uncertified derived level must always fail check_declared");
        prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
        prop_assert!(refusal.uncertified);

        let profile = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &used);
        prop_assert_eq!(
            profile_purity_level(&profile, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }

    #[test]
    fn certified_declared_level_coverage_and_missing_class_refusal(caps in arb_cap_set()) {
        let used = build_used_caps(&caps, true);
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(derived.certified);

        let exact = DeclaredLevel {
            classes: derived.classes.clone(),
            outward: derived.outward,
        };
        prop_assert!(check_declared(&exact, &derived).is_ok());
        prop_assert!(exact.as_level().covers(&derived));

        if let Some(&dropped) = derived.classes.iter().next() {
            let mut narrower = exact.classes.clone();
            narrower.remove(&dropped);
            let under = DeclaredLevel {
                classes: narrower,
                outward: derived.outward,
            };
            let refusal = check_declared(&under, &derived)
                .expect_err("dropping a derived InputClass must refuse");
            prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert!(!refusal.uncertified);
            prop_assert!(refusal.missing.contains(&dropped));
        }

        if derived.outward {
            let under_outward = DeclaredLevel {
                classes: derived.classes.clone(),
                outward: false,
            };
            let refusal = check_declared(&under_outward, &derived)
                .expect_err("omitting outward flag must refuse");
            prop_assert!(refusal.missing_outward);
        }
    }

    #[test]
    fn embed_vs_integrate_dual_vector_and_workspace_pin_invariants(
        parent_caps in arb_cap_set(),
        child_caps in arb_cap_set(),
    ) {
        let parent_used = build_used_caps(&parent_caps, true);
        let child_used = build_used_caps(&child_caps, true);

        let parent_level = derive_level(&parent_used, &PROVIDER_REGISTRY);
        let child_level = derive_level(&child_used, &PROVIDER_REGISTRY);
        let integrated_app = integrate_levels(&parent_level, &child_level);
        prop_assert_eq!(integrated_app, parent_level.union(&child_level));

        let embedded_app = embed_levels(parent_level.clone(), vec![child_level.clone()]);
        prop_assert!(embedded_app.all_certified());
        prop_assert_eq!(embedded_app.rank_vector().len(), 2);

        let parent_prof = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &parent_used);
        let child_prof = CapabilityProfile::from_used_caps(&PROVIDER_REGISTRY, &child_used);
        let p_purity = profile_purity_level(&parent_prof, &PROVIDER_REGISTRY);
        let c_purity = profile_purity_level(&child_prof, &PROVIDER_REGISTRY);

        let empty_channels = BTreeSet::new();
        let integrate_vec = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent_prof,
            &child_prof,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(integrate_vec.self_level, p_purity.join(c_purity));
        prop_assert_eq!(integrate_vec.envelope_level, p_purity.join(c_purity));
        prop_assert!(check_cross_boundary_call(
            CompositionMode::Integrate,
            "parent",
            "child",
            "ipc.call",
        ).is_ok());

        let embed_outcome = evaluate(
            CompositionMode::Embed,
            &parent_prof,
            &child_prof,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(!embed_outcome.allow_direct_ipc);
        prop_assert!(embed_outcome.unified.is_none());
        let embed_refusal = check_cross_boundary_call(
            CompositionMode::Embed,
            "parent",
            "child",
            "ipc.call",
        )
        .expect_err("embed mode must refuse direct cross-boundary calls");
        prop_assert_eq!(embed_refusal.code, ISOLATION_BOUNDARY_VIOLATION);

        let slot = SlotCompositionSpec {
            slot_id: "slot-0".to_owned(),
            app_id: "child-app".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: child_prof.clone(),
            shared_writable_channels: BTreeSet::new(),
        };
        let env = evaluate_workspace_purity(&parent_prof, &[slot.clone()], &PROVIDER_REGISTRY);
        let pinned = PinnedPurityEnvelope::from_workspace(&env, false);
        let verdict = evaluate_purity_regression_gate(
            &pinned,
            &parent_prof,
            &[slot],
            &PROVIDER_REGISTRY,
        );
        // Current contract: a parent holding bridge/introspection caps
        // (ipc.call, portal.send, layout.inspect.*, ...) is itself an
        // embed breach (B2/B3), and the pin disallows breaches — so the
        // gate passes exactly when the embed evaluation is breach-free.
        let env_breach_free = env.slots.values().all(|s| s.breaches.is_empty());
        prop_assert_eq!(verdict.passed, env_breach_free);
        prop_assert_eq!(verdict.regressions.is_empty(), env_breach_free);
    }
}

#[test]
fn pure_app_level_has_zero_rank_and_empty_classes() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(pure.classes.is_empty());
    assert!(!pure.outward);
    assert_eq!(pure.rank(), Some(0));
    assert_eq!(InputClass::Declared.rank(), 1);
}
