//! Cross-module property-based tests for `composition_purity`, `ceiling_audit`,
//! and `cap_baseline` (audit batch `2026-12-24T23:51:28Z`).
//!
//! Covers:
//! - Embed isolation vs. Integrate unification and profile algebra in
//!   `composition_purity`
//! - Default registry ceiling audit completeness and purity-ceiling invariants
//!   in `ceiling_audit`
//! - Baseline key sensitivity, silent-on-self diffing, narrowing, and class
//!   revocation in `cap_baseline`
//!
//! ## ABI.md Boundary Note
//! Cross-module `composition_purity`, `ceiling_audit`, and `cap_baseline` property tests in `id-caps` run purely in Rust and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `3a42257d52938d89f62d5ef79c20d48e9a4a3d51` (Refs #20792, Refs #20785).

use std::collections::BTreeSet;

use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION,
    CLASS_NET_OUT,
};
use id_caps::ceiling_audit::{audit_default_registry, audit_default_registry_with_purity_ceiling};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, evaluate as evaluate_composition,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let choices = vec![
        "time.now",
        "random.u64",
        "http.fetch",
        "fs.sandbox.write",
        "LayoutPure",
        "Ui",
    ];
    prop::collection::btree_set(prop::sample::select(choices), 0..=6)
        .prop_map(|s| s.into_iter().map(ToOwned::to_owned).collect())
}

fn arb_class_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let classes = vec![
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
        CLASS_DEVICE_LOCATION,
        CLASS_NET_OUT,
    ];
    prop::collection::btree_set(prop::sample::select(classes), 0..=4)
        .prop_map(|s| s.into_iter().map(ToOwned::to_owned).collect())
}

proptest! {
    #[test]
    fn composition_embed_isolates_and_integrate_unifies(
        parent_names in arb_cap_subset(),
        child_names in arb_cap_subset(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        prop_assert_eq!(parent.total_count(), parent.pure_count() + parent.impure_count());
        prop_assert_eq!(parent.all().len(), parent.total_count());
        prop_assert_eq!(parent.is_empty(), parent.total_count() == 0);

        // Embed keeps parent and child strictly isolated without direct IPC.
        let embed = evaluate_composition(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embed.is_isolated());
        prop_assert!(!embed.is_unified());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(&embed.parent_effective, &parent);
        prop_assert_eq!(&embed.child_effective, &child);
        prop_assert!(embed.unified.is_none());
        prop_assert!(embed.unified_disclosure.is_none());

        // Integrate unifies both profiles via upsert and enables direct IPC.
        let integ = evaluate_composition(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!integ.is_isolated());
        prop_assert!(integ.is_unified());
        prop_assert!(integ.allow_direct_ipc);
        let expected_merged = parent.upsert(&child);
        prop_assert_eq!(&integ.parent_effective, &expected_merged);
        prop_assert_eq!(&integ.child_effective, &expected_merged);
        prop_assert_eq!(integ.unified.as_ref(), Some(&expected_merged));
        prop_assert_eq!(integ.parent_disclosure, integ.child_disclosure);

        // Upsert commutativity on capability sets.
        let rev_merged = child.upsert(&parent);
        prop_assert_eq!(expected_merged.all(), rev_merged.all());
        prop_assert_eq!(expected_merged.is_pure(), rev_merged.is_pure());
    }

    #[test]
    fn ceiling_audit_default_registry_is_consistent_across_purity_levels(
        purity_idx in 0usize..=2usize,
    ) {
        let base_audit = audit_default_registry();
        prop_assert!(!base_audit.entries.is_empty());
        let default_count = base_audit.in_default_ceiling().count();
        prop_assert!(default_count <= base_audit.entries.len());

        let max_purity = match purity_idx {
            0 => PurityLevel::L1Pure,
            1 => PurityLevel::L2ReproducibleWithDeps,
            _ => PurityLevel::UnscopedImpure,
        };
        let bounded = audit_default_registry_with_purity_ceiling(max_purity);
        prop_assert_eq!(bounded.entries.len(), base_audit.entries.len());

        // Tighter purity ceiling never produces fewer purity findings than UnscopedImpure.
        let loose = audit_default_registry_with_purity_ceiling(PurityLevel::UnscopedImpure);
        prop_assert!(bounded.purity_findings().count() >= loose.purity_findings().count());

        // Every finding names a provider present in entries.
        let entry_names: BTreeSet<&str> = bounded.entries.iter().map(|e| e.name).collect();
        for finding in &bounded.findings {
            prop_assert!(entry_names.contains(finding.provider_name()));
        }
    }

    #[test]
    fn cap_baseline_key_tracks_identity_and_evaluates_expansions(
        world_a in "[a-z0-9-]{1,12}",
        world_b in "[a-z0-9-]{1,12}",
        release_a in "[a-z0-9-]{1,12}",
        initial in arb_class_subset(),
        next in arb_class_subset(),
    ) {
        let at = "2026-12-24T23:51:28Z";
        let mut baseline = CapBaseline::establish(
            &world_a,
            &release_a,
            initial.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            at,
        );
        prop_assert_eq!(baseline.history.len(), 1);

        // Comparing against the established set itself must never trigger.
        let initial_refs: BTreeSet<&str> = initial.iter().map(String::as_str).collect();
        prop_assert!(!baseline.evaluate(&initial_refs).triggers());

        // Expanding with strictly new classes must trigger and report exact diff.
        let next_refs: BTreeSet<&str> = next.iter().map(String::as_str).collect();
        let diff = baseline.evaluate(&next_refs);
        let has_new = next.iter().any(|c| !initial.contains(c));
        prop_assert_eq!(diff.triggers(), has_new);

        // Distinct world_id produces a distinct baseline_key.
        if world_a != world_b {
            let other = CapBaseline::establish(
                &world_b,
                &release_a,
                initial.clone(),
                CAP_CLASS_TABLE_VERSION,
                BaselineHistoryKind::Accept,
                at,
            );
            prop_assert_ne!(&baseline.baseline_key, &other.baseline_key);
        }

        // Revoking an existing class removes it and returns true; revoking again returns false.
        if let Some(first_class) = initial.iter().next().cloned() {
            prop_assert!(baseline.revoke_class(&first_class, at));
            prop_assert!(!baseline.message_set().contains(first_class.as_str()));
            prop_assert!(!baseline.revoke_class(&first_class, at));
        }
    }
}
