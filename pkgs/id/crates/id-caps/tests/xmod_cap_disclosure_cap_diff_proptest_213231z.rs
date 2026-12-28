//! Cross-module property-based tests for `cap_disclosure` and `cap_diff`
//! (`2026-12-26T21:32:31Z`, Refs #4403, Refs #25105).

use id_caps::cap_class::{CAP_CLASSES, CLASS_UNKNOWN};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, subsumes, uncomputable_diff,
};
use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use std::collections::BTreeSet;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_diff_compare_reflexive_monotonic_and_maximal(
        base_idx in prop::collection::vec(0usize..CAP_CLASSES.len(), 0..8),
        new_idx in prop::collection::vec(0usize..CAP_CLASSES.len(), 0..8),
    ) {
        let base: BTreeSet<&str> = base_idx.iter().map(|&i| CAP_CLASSES[i].id).collect();
        let new: BTreeSet<&str> = new_idx.iter().map(|&i| CAP_CLASSES[i].id).collect();

        // Reflexivity: comparing a set with itself produces a silent diff.
        let self_diff = compare(&base, &base);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        // Diff against new: triggers iff non-empty, and every reported class is not covered by base.
        let diff = compare(&base, &new);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.len(), diff.new_classes.len());
        for cls in &diff.new_classes {
            prop_assert!(diff.contains(cls));
            prop_assert!(!covered_by(&base, cls));
        }

        // Maximal classes is idempotent and a subset of the input.
        let max1 = maximal_classes(&new);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);
        prop_assert!(max1.is_subset(&new));
        for &c in &new {
            prop_assert!(subsumes(c, c));
        }

        // Uncomputable diff always triggers and marks unknown.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
        prop_assert!(uncomp.contains(CLASS_UNKNOWN));
    }

    #[test]
    fn prop_cap_disclosure_from_scan_none_is_unknown_and_rejects_unknown_names(
        cap_idx in prop::collection::vec(0usize..12, 0..6),
        bad_suffix in "[a-z0-9]{1,10}",
    ) {
        let names = PROVIDER_REGISTRY.ordered_names();
        prop_assume!(!names.is_empty());

        let requested: BTreeSet<String> = cap_idx
            .iter()
            .map(|&i| names[i % names.len()].to_owned())
            .collect();

        let res = CapabilityDisclosure::from_scan(requested.clone(), None);
        prop_assert!(res.is_ok());
        if let Ok(disc) = res {
            prop_assert!(disc.is_unknown());
            prop_assert!(!disc.is_certified());
            prop_assert_eq!(disc.certified_used(), None);
            prop_assert_eq!(disc.requested_not_observed(), None);
            prop_assert_eq!(disc.requested_caps(), &requested);
            prop_assert!(!disc.state_name().is_empty());

            // JSON serialization is stable through a Value round-trip.
            // (CapabilityDisclosure is serialize-only by design on current
            // main: callers cannot invent a certified used set, so there is
            // no Deserialize impl to round-trip through.)
            let enc = serde_json::to_string(&disc);
            prop_assert!(enc.is_ok());
            if let Ok(json) = enc {
                let val: Result<serde_json::Value, _> = serde_json::from_str(&json);
                prop_assert!(val.is_ok());
                if let Ok(_v) = val {
                    // Re-serializing the disclosure is deterministic;
                    // a Value re-serialization would sort keys, so it
                    // is not compared as a string.
                    prop_assert_eq!(serde_json::to_string(&disc).ok(), Some(json));
                }
            }
        }

        let mut bad_requested = requested;
        bad_requested.insert(format!("unknown.cap.{bad_suffix}"));
        let err = CapabilityDisclosure::from_scan(bad_requested, None);
        prop_assert!(matches!(err, Err(DisclosureError::UnknownRequested(_))));
        if let Err(e) = err {
            prop_assert!(!e.code().is_empty());
        }
    }

    #[test]
    fn prop_release_capability_disclosure_none_scan_binds_target_digests(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        cap_idx in prop::collection::vec(0usize..10, 0..4),
    ) {
        let names = PROVIDER_REGISTRY.ordered_names();
        prop_assume!(!names.is_empty());
        let requested: BTreeSet<String> = cap_idx
            .iter()
            .map(|&i| names[i % names.len()].to_owned())
            .collect();

        let target = ReleaseAuditTarget { release, program };
        let res = ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), None);
        prop_assert!(res.is_ok());
        if let Ok(rel_disc) = res {
            prop_assert!(!rel_disc.format_name().is_empty());
            prop_assert_eq!(rel_disc.release_blake3().len(), 64);
            prop_assert_eq!(rel_disc.program_blake3().len(), 64);
            prop_assert_eq!(rel_disc.analyzer_blake3(), None);
            prop_assert!(rel_disc.disclosure().is_unknown());
            prop_assert_eq!(rel_disc.disclosure().requested_caps(), &requested);
        }
    }
}
