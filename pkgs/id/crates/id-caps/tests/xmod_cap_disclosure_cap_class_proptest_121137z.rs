//! Cross-module property-based tests for `cap_disclosure` and `cap_class`.
//!
//! Covers fail-closed capability class lookup, provider registry class
//! consistency, requested-capability validation, non-authoritative uncertified
//! scan handling, and release-bound BLAKE3 audit envelope invariants
//! (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

fn arb_known_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let total = CATALOG_ENTRIES.len();
    prop::collection::vec(0usize..total, 0..=6).prop_map(|indices| {
        indices
            .into_iter()
            .filter_map(|i| CATALOG_ENTRIES.get(i).map(|e| e.name.to_owned()))
            .collect()
    })
}

proptest! {
    #[test]
    fn cap_class_table_lookup_and_fail_closed_resolution(
        idx in 0usize..CAP_CLASSES.len(),
        unknown_suffix in "[a-z0-9_]{1,16}",
    ) {
        if let Some(entry) = CAP_CLASSES.get(idx) {
            prop_assert!(is_known_cap_class(entry.id));
            prop_assert_eq!(cap_class(entry.id), Some(entry));
            prop_assert_eq!(resolve_cap_class(entry.id), entry);
            prop_assert_eq!(entry.disclosing(), !entry.is_none());
            prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
            prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
        }

        let synthetic_id = format!("nonexistent.class.{unknown_suffix}");
        prop_assert!(!is_known_cap_class(&synthetic_id));
        prop_assert_eq!(cap_class(&synthetic_id), None);
        let resolved = resolve_cap_class(&synthetic_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
    }

    #[test]
    fn provider_registry_and_disclosure_known_vs_unknown_requested(
        requested in arb_known_cap_subset(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        for name in &requested {
            let class = PROVIDER_REGISTRY.class_for_name(name);
            prop_assert!(is_known_cap_class(class.id));
        }

        let bogus_cap = format!("bogus.cap.{unknown_suffix}");
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&bogus_cap), &UNKNOWN_CAP_CLASS);

        let Ok(disclosure) = CapabilityDisclosure::from_scan(requested.clone(), None) else {
            return Err(TestCaseError::fail("known requested caps with None scan must succeed"));
        };
        prop_assert_eq!(disclosure.requested_caps(), &requested);
        prop_assert!(disclosure.is_unknown());
        prop_assert!(!disclosure.is_certified());
        prop_assert_eq!(disclosure.state_name(), "unknown");
        prop_assert_eq!(disclosure.certified_used(), None);
        prop_assert_eq!(disclosure.requested_not_observed(), None);

        let mut with_unknown = requested;
        with_unknown.insert(bogus_cap.clone());
        match CapabilityDisclosure::from_scan(with_unknown, None) {
            Err(err @ DisclosureError::UnknownRequested(_)) => {
                prop_assert_eq!(err.code(), "unknown_requested");
                if let DisclosureError::UnknownRequested(names) = err {
                    prop_assert!(names.contains(&bogus_cap));
                }
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownRequested error, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn uncertified_used_caps_never_promotes_to_certified_disclosure(
        requested in arb_known_cap_subset(),
        used in arb_known_cap_subset(),
        partial in any::<bool>(),
    ) {
        let entry_points = BTreeSet::from(["Main.main".to_owned()]);
        let Ok(scan) = UsedCaps::new(used, false, entry_points, partial, BTreeSet::new()) else {
            return Err(TestCaseError::fail("uncertified UsedCaps::new must succeed for known caps"));
        };

        let Ok(disclosure) = CapabilityDisclosure::from_scan(requested, Some(&scan)) else {
            return Err(TestCaseError::fail("uncertified scan must produce NotCertified disclosure"));
        };
        prop_assert!(!disclosure.is_certified());
        prop_assert!(!disclosure.is_unknown());
        prop_assert_eq!(disclosure.state_name(), "not_certified");
        prop_assert_eq!(disclosure.certified_used(), None);
        prop_assert_eq!(disclosure.requested_not_observed(), None);

        let Ok(json) = serde_json::to_string(&disclosure) else {
            return Err(TestCaseError::fail("CapabilityDisclosure must serialize"));
        };
        prop_assert!(json.contains("\"state\":\"not_certified\""));
        prop_assert!(json.contains("\"non_authoritative\":true"));
        if partial {
            prop_assert!(json.contains("\"reason\":\"partial_scope\""));
        } else {
            prop_assert!(json.contains("\"reason\":\"uncertified_analysis\""));
        }
    }

    #[test]
    fn release_capability_disclosure_target_binding_and_digests(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        requested in arb_known_cap_subset(),
    ) {
        let target = ReleaseAuditTarget { release, program };
        let entry_points = BTreeSet::from(["Main.main".to_owned()]);
        let Ok(used) = UsedCaps::new(BTreeSet::new(), false, entry_points, false, BTreeSet::new()) else {
            return Err(TestCaseError::fail("empty uncertified UsedCaps must succeed"));
        };

        let matching = BoundCapabilityScan {
            target,
            analyzer,
            used: &used,
        };
        let Ok(envelope) = ReleaseCapabilityDisclosure::from_bound_scan(
            target,
            requested.clone(),
            Some(matching),
        ) else {
            return Err(TestCaseError::fail("matching bound scan must succeed"));
        };
        prop_assert_eq!(envelope.format_name(), "id.release-capability-audit.v1");
        let release_hex = blake3::Hash::from_bytes(release).to_hex();
        let program_hex = blake3::Hash::from_bytes(program).to_hex();
        let analyzer_hex = blake3::Hash::from_bytes(analyzer).to_hex();
        prop_assert_eq!(envelope.release_blake3(), release_hex.as_str());
        prop_assert_eq!(envelope.program_blake3(), program_hex.as_str());
        prop_assert_eq!(envelope.analyzer_blake3(), Some(analyzer_hex.as_str()));
        prop_assert_eq!(envelope.disclosure().requested_caps(), &requested);

        // Flip one bit in program digest: must fail closed with TargetMismatch.
        let mut wrong_program = program;
        wrong_program[0] ^= 0x01;
        let mismatched = BoundCapabilityScan {
            target: ReleaseAuditTarget {
                release,
                program: wrong_program,
            },
            analyzer,
            used: &used,
        };
        match ReleaseCapabilityDisclosure::from_bound_scan(target, requested, Some(mismatched)) {
            Err(err @ ReleaseDisclosureError::TargetMismatch) => {
                prop_assert_eq!(err.code(), "target_mismatch");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected TargetMismatch, got {other:?}"
                )));
            }
        }
    }
}
