#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_caps::preflight` (`#20785`, `#18744`, `#18876`, `#4403`).
//!
//! Complements the inline compound-disclosure proptest in `src/preflight.rs` by
//! testing exact blocking vs. advisory (`DeclaredNotScanned`) disagreement
//! partitioning, `passes()` iff invariants, component-availability blocking,
//! determinism/sorting, and `ScannedSide::from_used_caps` fail-closed propagation.

use std::collections::BTreeSet;

use id_caps::preflight::{
    DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight,
};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("Screen".to_owned()),
            Just("Key".to_owned()),
            Just("kv.get".to_owned()),
            Just("kv.set".to_owned()),
            Just("time.now".to_owned()),
            Just("http.fetch".to_owned()),
            Just("fs.sandbox.read".to_owned()),
        ],
        0..=7,
    )
}

fn comp_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        prop_oneof![
            Just("term".to_owned()),
            Just("canvas".to_owned()),
            Just("audio".to_owned()),
            Just("clipboard".to_owned()),
        ],
        0..=4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `preflight` passes iff `scanned.certified`, every scanned cap is declared,
    /// every declared or scanned cap is offered, and every declared component is offered.
    /// `DeclaredNotScanned` is strictly non-blocking; all other kinds are blocking.
    #[test]
    fn prop_preflight_exact_blocking_and_passes_oracle(
        decl_caps in cap_set_strategy(),
        scan_caps in cap_set_strategy(),
        off_caps in cap_set_strategy(),
        decl_comps in comp_set_strategy(),
        off_comps in comp_set_strategy(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: decl_comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: off_caps.clone(),
            components: off_comps.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);

        // Determinism and sorted deduplicated disagreements.
        let report2 = preflight(&declared, &scanned, &offered);
        prop_assert_eq!(&report, &report2);
        for pair in report.disagreements.windows(2) {
            if let [a, b] = pair {
                prop_assert!(a < b, "disagreements must be strictly sorted & deduped");
            }
        }

        // Exact passes() oracle.
        let expected_passes = certified
            && scan_caps.is_subset(&decl_caps)
            && decl_caps.is_subset(&off_caps)
            && scan_caps.is_subset(&off_caps)
            && decl_comps.is_subset(&off_comps);
        prop_assert_eq!(report.passes(), expected_passes);
        prop_assert_eq!(report.blocking().count() == 0, expected_passes);

        // Every DeclaredNotScanned is non-blocking; every other kind is blocking.
        for d in &report.disagreements {
            prop_assert_eq!(
                d.kind.is_blocking(),
                d.kind != DisagreementKind::DeclaredNotScanned
            );
        }

        // Uncertified scan must emit ScanUncertified and block.
        if !certified {
            prop_assert!(report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified));
        }

        // Missing components must emit ComponentNotOffered with is_component == true.
        for missing_comp in decl_comps.difference(&off_comps) {
            prop_assert!(report.disagreements.iter().any(|d| {
                d.is_component
                    && d.kind == DisagreementKind::ComponentNotOffered
                    && &d.subject == missing_comp
            }), "condition must hold");
        }
    }

    /// Over-declaring offered capabilities that the scan does not reach emits
    /// `DeclaredNotScanned` advisories without failing `passes()`.
    #[test]
    fn prop_over_declaration_is_advisory_not_blocking(
        scan_caps in cap_set_strategy(),
        extra_decl in cap_set_strategy(),
    ) {
        let decl_caps: BTreeSet<String> = scan_caps.union(&extra_decl).cloned().collect();
        let declared = DeclaredSide {
            capabilities: decl_caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scan_caps.clone(),
            certified: true,
        };
        let offered = OfferedSide {
            capabilities: decl_caps.clone(),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(report.passes());
        let expected_advisory: BTreeSet<String> =
            decl_caps.difference(&scan_caps).cloned().collect();
        let actual_advisory: BTreeSet<String> = report
            .disagreements
            .iter()
            .filter(|d| d.kind == DisagreementKind::DeclaredNotScanned)
            .map(|d| d.subject.clone())
            .collect();
        prop_assert_eq!(actual_advisory, expected_advisory);
    }

    /// `ScannedSide::from_used_caps` preserves the uncertified flag from `UsedCaps::new`
    /// and causes `preflight` to fail closed with `ScanUncertified`.
    #[test]
    fn prop_scanned_side_from_uncertified_used_caps_fails_closed(
        caps in cap_set_strategy(),
    ) {
        let used = UsedCaps::new(
            caps.clone(),
            false,
            BTreeSet::from(["main.program".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .unwrap();
        let scanned = ScannedSide::from_used_caps(&used);
        prop_assert!(!scanned.certified);
        prop_assert_eq!(&scanned.capabilities, &caps);

        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: BTreeSet::new(),
        };
        let offered = OfferedSide {
            capabilities: caps,
            components: BTreeSet::new(),
        };
        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(!report.passes());
        prop_assert!(report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::ScanUncertified));
    }
}
