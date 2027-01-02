//! Property-based tests for `cap_disclosure` invariants (#22045).
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2027-01-02T01:59:43Z / 2027-01-01T19:59:43-06:00
//! - Seed: Gemini|2027-01-02T01:59:43Z|2027-01-01T19:59:43-06:00
//! - Refs #22045, Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{WANTS_VERSION, is_known};
use proptest::prelude::*;

const SAMPLE_CAPS: [&str; 6] = [
    "time.now",
    "chat.say",
    "records.read",
    "random.u64",
    "kv.get",
    "world.info",
];

fn subset_from_bits(bits: u8) -> BTreeSet<String> {
    SAMPLE_CAPS
        .iter()
        .enumerate()
        .filter(|(idx, _)| (bits & (1u8 << idx)) != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect()
}

fn certified_used_caps(used: &BTreeSet<String>) -> Result<UsedCaps, TestCaseError> {
    let payload = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "worlds/prop-test",
        "used": used,
        "certified": true,
        "entry_points": ["Main.main"],
        "scope": "whole-world",
    });
    match UsedCaps::parse_record(&payload.to_string()) {
        Ok((_, caps)) => Ok(caps),
        Err(err) => Err(TestCaseError::fail(format!("UsedCaps::parse_record failed: {err:?}"))),
    }
}

fn uncertified_used_caps(used: BTreeSet<String>, partial: bool) -> Result<UsedCaps, TestCaseError> {
    let mut entry_points = BTreeSet::new();
    entry_points.insert(String::from("Main.main"));
    UsedCaps::new(used, false, entry_points, partial, BTreeSet::new())
        .map_err(|err| TestCaseError::fail(format!("UsedCaps::new failed: {err:?}")))
}

proptest! {
    #[test]
    fn unknown_requested_names_always_fail_closed(
        valid_bits in 0u8..64u8,
        bogus in "unknown\.[a-z0-9_]{1,16}",
    ) {
        prop_assume!(!is_known(&bogus));
        let mut requested = subset_from_bits(valid_bits);
        requested.insert(bogus.clone());

        let result = CapabilityDisclosure::from_scan(requested, None);
        let mut expected = BTreeSet::new();
        expected.insert(bogus);
        prop_assert_eq!(result, Err(DisclosureError::UnknownRequested(expected)));
    }

    #[test]
    fn certified_scan_enforces_subset_and_exact_requested_not_observed(
        req_bits in 0u8..64u8,
        used_bits in 0u8..64u8,
    ) {
        let requested = subset_from_bits(req_bits);
        let used = subset_from_bits(used_bits);
        let extra: BTreeSet<String> = used.difference(&requested).cloned().collect();
        let scan = certified_used_caps(&used)?;

        let result = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan));
        if extra.is_empty() {
            let Ok(disclosure) = result else {
                return Err(TestCaseError::fail("expected Ok(CapabilityDisclosure)"));
            };
            prop_assert!(disclosure.is_certified());
            prop_assert!(!disclosure.is_unknown());
            prop_assert_eq!(disclosure.state_name(), "certified");
            prop_assert_eq!(disclosure.requested_caps(), &requested);
            prop_assert_eq!(disclosure.certified_used(), Some(&used));
            let expected_unobserved: BTreeSet<String> =
                requested.difference(&used).cloned().collect();
            prop_assert_eq!(disclosure.requested_not_observed(), Some(expected_unobserved));
        } else {
            prop_assert_eq!(result, Err(DisclosureError::UndeclaredUsage(extra)));
        }
    }

    #[test]
    fn uncertified_or_missing_scan_never_exposes_authoritative_used_set(
        req_bits in 0u8..64u8,
        used_bits in 0u8..64u8,
        partial in any::<bool>(),
    ) {
        let requested = subset_from_bits(req_bits);

        let Ok(missing) = CapabilityDisclosure::from_scan(requested.clone(), None) else {
            return Err(TestCaseError::fail("missing scan should succeed"));
        };
        prop_assert!(missing.is_unknown());
        prop_assert!(!missing.is_certified());
        prop_assert_eq!(missing.state_name(), "unknown");
        prop_assert_eq!(missing.certified_used(), None);
        prop_assert_eq!(missing.requested_not_observed(), None);

        let used = subset_from_bits(used_bits);
        let uncert = uncertified_used_caps(used.clone(), partial)?;
        let Ok(record) = CapabilityDisclosure::from_scan(requested, Some(&uncert)) else {
            return Err(TestCaseError::fail("uncertified scan should succeed"));
        };
        prop_assert!(!record.is_unknown());
        prop_assert!(!record.is_certified());
        prop_assert_eq!(record.state_name(), "not_certified");
        prop_assert_eq!(record.certified_used(), None);
        prop_assert_eq!(record.requested_not_observed(), None);

        let Ok(json) = serde_json::to_value(&record) else {
            return Err(TestCaseError::fail("serialization failed"));
        };
        prop_assert_eq!(&json["discovered_used"]["state"], "not_certified");
        prop_assert!(json["discovered_used"].get("caps").is_none());
        prop_assert_eq!(&json["discovered_used"]["partial"]["non_authoritative"], true);
        let expected_reason = if partial {
            "partial_scope"
        } else {
            "uncertified_analysis"
        };
        prop_assert_eq!(&json["discovered_used"]["reason"], expected_reason);
    }

    #[test]
    fn release_bound_scan_checks_target_mismatch_before_disclosure_errors(
        rel_byte in any::<u8>(),
        prog_byte in any::<u8>(),
        ana_byte in any::<u8>(),
        mismatch_release in any::<bool>(),
        req_bits in 0u8..64u8,
    ) {
        let target = ReleaseAuditTarget {
            release: [rel_byte; 32],
            program: [prog_byte; 32],
        };
        let mismatched_target = if mismatch_release {
            ReleaseAuditTarget {
                release: [rel_byte.wrapping_add(1); 32],
                program: [prog_byte; 32],
            }
        } else {
            ReleaseAuditTarget {
                release: [rel_byte; 32],
                program: [prog_byte.wrapping_add(1); 32],
            }
        };

        let requested = subset_from_bits(req_bits);
        let scan = certified_used_caps(&requested)?;

        // Mismatched target must return TargetMismatch even when requested contains an unknown name.
        let mut bad_requested = requested.clone();
        bad_requested.insert(String::from("unknown.cap.name"));
        let bad_bound = BoundCapabilityScan {
            target: mismatched_target,
            analyzer: [ana_byte; 32],
            used: &scan,
        };
        prop_assert_eq!(
            ReleaseCapabilityDisclosure::from_bound_scan(target, bad_requested, Some(bad_bound)),
            Err(ReleaseDisclosureError::TargetMismatch)
        );

        // Matching target succeeds and encodes lowercase 64-char BLAKE3 hex digests.
        let good_bound = BoundCapabilityScan {
            target,
            analyzer: [ana_byte; 32],
            used: &scan,
        };
        let Ok(envelope) =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested, Some(good_bound))
        else {
            return Err(TestCaseError::fail("matching bound scan should succeed"));
        };
        prop_assert_eq!(envelope.format_name(), "id.release-capability-audit.v1");
        prop_assert_eq!(envelope.release_blake3().len(), 64);
        prop_assert_eq!(envelope.program_blake3().len(), 64);
        prop_assert_eq!(envelope.analyzer_blake3().map(str::len), Some(64));
        prop_assert!(envelope.disclosure().is_certified());
    }
}
