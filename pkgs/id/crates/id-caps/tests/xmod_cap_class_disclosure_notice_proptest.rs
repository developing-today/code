//! ABI.md drift audit (2026-12-26T20:13:28Z, base d48a93739a57): pure safe Rust
//! `cap_class`/`cap_diff`/`cap_notice` property tests; zero FFI exports,
//! host shims, or Roc platform bindings. No drift against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! or `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).
//!
//! Cross-module property-based test suite: `cap_class` x `cap_diff` x `cap_notice`.
//!
//! Verifies fail-closed `CLASS_UNKNOWN` resolution, `cap_diff::compare` subsumption
//! and prompt-triggering invariants, `notice_for_diff` prompt parity, and
//! `uncomputable_notice` fail-closed prompting across arbitrary capability sets.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::cap_diff;
use id_caps::cap_notice::{honesty_line_for_policy, notice_for_diff, uncomputable_notice};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_known_class_subset() -> impl Strategy<Value = BTreeSet<&'static str>> {
    let n = CAP_CLASSES.len();
    prop::collection::btree_set(0..n, 0..=5)
        .prop_map(|idxs| idxs.into_iter().map(|i| CAP_CLASSES[i].id).collect())
}

proptest! {
    #[test]
    fn unknown_class_resolves_fail_closed_and_always_discloses(
        suffix in "[a-z0-9._-]{1,32}",
        world_name in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let bogus_id = format!("nonexistent.class.{suffix}");
        prop_assert!(cap_class(&bogus_id).is_none());

        let resolved = resolve_cap_class(&bogus_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
        prop_assert!(resolved.disclosing());

        // Uncomputable notice always prompts and carries uncomputable = true
        let notice = uncomputable_notice(&world_name, "grant-on-use");
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(
            notice.grant_on_use,
            honesty_line_for_policy("grant-on-use").is_some()
        );
    }

    #[test]
    fn cap_diff_subsumption_and_notice_for_diff_trigger_invariants(
        baseline in arb_known_class_subset(),
        candidate in arb_known_class_subset(),
    ) {
        // Every known class subsumes itself and is covered by any set containing it
        for &cls in &baseline {
            prop_assert!(cap_diff::subsumes(cls, cls));
            prop_assert!(cap_diff::covered_by(&baseline, cls));
        }

        // Comparing a set against itself never triggers a prompt
        let self_diff = cap_diff::compare(&baseline, &baseline);
        prop_assert!(!self_diff.triggers());
        prop_assert!(self_diff.new_classes.is_empty());

        // Comparing baseline -> candidate: notice_for_diff never prompts when !diff.triggers()
        let diff = cap_diff::compare(&baseline, &candidate);
        let empty_names = BTreeSet::new();
        let empty_lb = BTreeSet::new();
        let notice = notice_for_diff(
            "test-world",
            &PROVIDER_REGISTRY,
            &empty_names,
            &empty_names,
            &empty_lb,
            &diff,
            &[],
            "strict",
        );
        prop_assert!(!notice.uncomputable);
        if !diff.triggers() {
            prop_assert!(!notice.should_prompt());
        }
        // Adding CLASS_UNKNOWN to candidate always forces diff.triggers() = true
        let mut with_unknown = candidate;
        with_unknown.insert(CLASS_UNKNOWN);
        let unknown_diff = cap_diff::compare(&baseline, &with_unknown);
        if !baseline.contains(CLASS_UNKNOWN) {
            prop_assert!(unknown_diff.triggers());
        }
    }
}
