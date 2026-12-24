//! Cross-module property-based tests for `cap_agreement` × `cap_baseline` × `cap_diff`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T03:54:11Z
//! - Run America/Chicago: 2026-12-23T21:54:11-06:00
//! - Seed: Gemini|2026-12-24T03:54:11Z|2026-12-23T21:54:11-06:00

use std::collections::BTreeSet;

use id_caps::cap_agreement::SESSION_AGREEMENT_SCHEMA_VERSION;
use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline};
use id_caps::cap_class::{
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_FS_READ_ARBITRARY,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE, CLASS_LAYOUT_PAGES,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use proptest::prelude::*;

fn arb_class() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just(CLASS_NONE),
        Just(CLASS_FS_SANDBOX),
        Just(CLASS_FS_READ_ARBITRARY),
        Just(CLASS_DEVICE_MICROPHONE),
        Just(CLASS_DEVICE_MICROPHONE_CAPTURE),
        Just(CLASS_LAYOUT_PAGE),
        Just(CLASS_LAYOUT_PAGES),
        Just(CLASS_LAYOUT_BACKGROUND),
        Just(CLASS_NET_OUT),
        Just("net.host.example.com"),
        Just("net.host.api.internal"),
        Just(CLASS_UNKNOWN),
    ]
}

proptest! {
    #[test]
    fn subsumes_is_reflexive_transitive_and_has_bottom_none(
        a in arb_class(),
        b in arb_class(),
        c in arb_class(),
    ) {
        prop_assert!(subsumes(a, a));
        prop_assert!(subsumes(a, CLASS_NONE));
        if subsumes(a, b) && subsumes(b, c) {
            prop_assert!(subsumes(a, c));
        }
    }

    #[test]
    fn maximal_classes_is_idempotent_and_preserves_coverage(
        raw in proptest::collection::btree_set(arb_class(), 0..8),
        probe in arb_class(),
    ) {
        let max1 = maximal_classes(&raw);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(max1.clone(), max2);
        prop_assert!(max1.is_subset(&raw));
        prop_assert_eq!(covered_by(&raw, probe), covered_by(&max1, probe));
    }

    #[test]
    fn compare_triggers_only_on_uncovered_classes_and_baseline_narrow_is_monotonic(
        world in "[a-z0-9_-]{1,16}",
        release in "[a-z0-9._-]{1,16}",
        base_set in proptest::collection::btree_set(arb_class(), 1..6),
        extra in arb_class(),
    ) {
        let base_owned: BTreeSet<String> = base_set.iter().map(|s| (*s).to_owned()).collect();
        let mut baseline = CapBaseline::establish(
            &world,
            &release,
            base_owned.clone(),
            SESSION_AGREEMENT_SCHEMA_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T03:54:11Z",
        );
        prop_assert!(baseline.key_is_current());

        // Evaluating the same set against itself must never trigger.
        let self_diff = baseline.evaluate(&base_set);
        prop_assert!(!self_diff.triggers());
        prop_assert!(self_diff.new_classes.is_empty());

        // Adding a class triggers iff it was not covered by baseline.
        let mut extended = base_set.clone();
        extended.insert(extra);
        let ext_diff = compare(&base_set, &extended);
        prop_assert_eq!(ext_diff.triggers(), !covered_by(&base_set, extra));

        // Narrowing to an identical set is a no-op; revoking an existing class drops it and keeps key valid.
        prop_assert!(!baseline.narrow(
            &release,
            base_owned,
            SESSION_AGREEMENT_SCHEMA_VERSION,
            "2026-12-24T03:54:12Z",
        ));
        if let Some(first) = base_set.iter().next().copied() {
            prop_assert!(baseline.revoke_class(first, "2026-12-24T03:54:13Z"));
            prop_assert!(baseline.key_is_current());
            prop_assert!(!baseline.revoke_class(first, "2026-12-24T03:54:14Z"));
        }
    }
}

#[test]
fn uncomputable_diff_fails_closed_with_unknown_class() {
    let diff = uncomputable_diff();
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
    assert_eq!(SESSION_AGREEMENT_SCHEMA_VERSION, 1);
}
