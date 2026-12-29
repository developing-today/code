//! Cross-module property-based tests for `world_caps::client` and `cap_disclosure`
//! (#4403, #25105).
//!
//! Covers:
//! - `world_caps::client` manifest invariants (`ProviderSide::Client`, `DefaultCeiling::Excluded`,
//!   `RequiredScope::Join`, `ProviderKind::Request`) and `PROVIDER_REGISTRY` membership
//! - `CapabilityDisclosure::from_scan` unknown-name rejection, certified subset checks,
//!   undeclared-usage rejection, and uncertified/unknown fail-closed behavior
//! - `ReleaseCapabilityDisclosure::from_bound_scan` target-mismatch precedence and BLAKE3 hex binding
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED};
use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, WANTS_VERSION, is_known,
};
use proptest::prelude::*;

const KNOWN_POOL: [&str; 4] = [
    CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_NAME,
    "http.fetch",
    "fs.sandbox.write",
];

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    KNOWN_POOL
        .iter()
        .enumerate()
        .filter(|(idx, _)| (mask & (1u8 << idx)) != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect()
}

fn certified_used_caps(used: &BTreeSet<String>) -> UsedCaps {
    let record = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "xmod-wcclient-cap-disclosure",
        "used": used.iter().collect::<Vec<_>>(),
        "certified": true,
        "entry_points": ["init"],
        "scope": "whole-world",
        "unreachable_refs": [],
    });
    let (_, parsed) = UsedCaps::parse_record(&record.to_string()).unwrap();
    assert!(parsed.certified());
    parsed
}

#[test]
fn client_catalog_entries_invariants_and_registry_membership() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_CATALOG_ENTRIES[0].name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_CATALOG_ENTRIES[1].name, CLIENT_NOTIFY_NAME);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.class, CLASS_FS_READ_SELECTED);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.class, CLASS_DEVICE_NOTIFY);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(entry.required_scope, RequiredScope::Join);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert!(is_known(entry.name));
        let registered = PROVIDER_REGISTRY.get(entry.name);
        assert!(registered.is_some());
        assert_eq!(registered.unwrap().side, ProviderSide::Client);
    }

    assert!(
        CLIENT_FILE_READ_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES))
    );
    assert!(
        CLIENT_NOTIFY_MANIFEST
            .bounds
            .contains(&ProviderBound::ResponseBytes(
                MAX_CLIENT_NOTIFY_RESPONSE_BYTES
            ))
    );
}

proptest! {
    #[test]
    fn prop_cap_disclosure_rejects_unknown_requested_names(
        known_mask in 0u8..16u8,
        unknown_suffix in "[a-z0-9_]{2,10}",
    ) {
        let mut requested = subset_from_mask(known_mask);
        let bad_name = format!("bogus.nonexistent.{unknown_suffix}");
        prop_assert!(!is_known(&bad_name));
        requested.insert(bad_name.clone());

        let err = CapabilityDisclosure::from_scan(requested, None).unwrap_err();
        prop_assert_eq!(err.code(), "unknown_requested");
        prop_assert_eq!(err, DisclosureError::UnknownRequested(BTreeSet::from([bad_name])));
    }

    #[test]
    fn prop_cap_disclosure_certified_and_uncertified_matrix(
        req_mask in 0u8..16u8,
        used_mask in 0u8..16u8,
        partial in any::<bool>(),
    ) {
        let requested = subset_from_mask(req_mask);
        let used = subset_from_mask(used_mask);

        // 1. Missing scan -> unknown.
        let unknown_disc = CapabilityDisclosure::from_scan(requested.clone(), None).unwrap();
        prop_assert!(unknown_disc.is_unknown());
        prop_assert!(!unknown_disc.is_certified());
        prop_assert_eq!(unknown_disc.state_name(), "unknown");
        prop_assert_eq!(unknown_disc.requested_caps(), &requested);
        prop_assert_eq!(unknown_disc.certified_used(), None);
        prop_assert_eq!(unknown_disc.requested_not_observed(), None);

        // 2. Uncertified scan -> not_certified, non-authoritative.
        let uncert = UsedCaps::new(
            used.clone(),
            false,
            BTreeSet::from(["init".to_owned()]),
            partial,
            BTreeSet::new(),
        )
        .unwrap();
        let uncert_disc =
            CapabilityDisclosure::from_scan(requested.clone(), Some(&uncert)).unwrap();
        prop_assert!(!uncert_disc.is_certified());
        prop_assert!(!uncert_disc.is_unknown());
        prop_assert_eq!(uncert_disc.state_name(), "not_certified");
        prop_assert_eq!(uncert_disc.certified_used(), None);
        prop_assert_eq!(uncert_disc.requested_not_observed(), None);

        // 3. Certified scan -> certified iff used is a subset of requested.
        let cert = certified_used_caps(&used);
        let extra: BTreeSet<String> = used.difference(&requested).cloned().collect();
        let res = CapabilityDisclosure::from_scan(requested.clone(), Some(&cert));
        if extra.is_empty() {
            let disc = res.unwrap();
            prop_assert!(disc.is_certified());
            prop_assert!(!disc.is_unknown());
            prop_assert_eq!(disc.state_name(), "certified");
            prop_assert_eq!(disc.certified_used(), Some(&used));
            let expected_unobserved: BTreeSet<String> =
                requested.difference(&used).cloned().collect();
            prop_assert_eq!(disc.requested_not_observed(), Some(expected_unobserved));
        } else {
            let err = res.unwrap_err();
            prop_assert_eq!(err.code(), "undeclared_usage");
            prop_assert_eq!(err, DisclosureError::UndeclaredUsage(extra));
        }
    }

    #[test]
    fn prop_release_capability_disclosure_target_binding(
        rel_byte in any::<u8>(),
        prog_byte in any::<u8>(),
        other_byte in any::<u8>(),
        analyzer_byte in any::<u8>(),
        req_mask in 0u8..16u8,
    ) {
        let target = ReleaseAuditTarget {
            release: [rel_byte; 32],
            program: [prog_byte; 32],
        };
        let requested = subset_from_mask(req_mask);
        let cert = certified_used_caps(&requested);

        // Matching target succeeds and binds hex digests.
        let bound = BoundCapabilityScan {
            target,
            analyzer: [analyzer_byte; 32],
            used: &cert,
        };
        let envelope =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), Some(bound))
                .unwrap();
        prop_assert_eq!(envelope.format_name(), "id.release-capability-audit.v1");
        let release_hex = blake3::Hash::from_bytes(target.release).to_hex();
        prop_assert_eq!(envelope.release_blake3(), release_hex.as_str());
        let program_hex = blake3::Hash::from_bytes(target.program).to_hex();
        prop_assert_eq!(envelope.program_blake3(), program_hex.as_str());
        let analyzer_hex = blake3::Hash::from_bytes([analyzer_byte; 32]).to_hex();
        prop_assert_eq!(envelope.analyzer_blake3(), Some(analyzer_hex.as_str()));
        prop_assert!(envelope.disclosure().is_certified());

        // Missing scan keeps analyzer_blake3 = None and disclosure unknown.
        let no_scan =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), None).unwrap();
        prop_assert_eq!(no_scan.analyzer_blake3(), None);
        prop_assert!(no_scan.disclosure().is_unknown());

        // Mismatched target fails with TargetMismatch before checking capability names.
        if other_byte != prog_byte {
            let wrong_target = ReleaseAuditTarget {
                release: [rel_byte; 32],
                program: [other_byte; 32],
            };
            let bad_bound = BoundCapabilityScan {
                target: wrong_target,
                analyzer: [analyzer_byte; 32],
                used: &cert,
            };
            let mut bad_req = requested;
            bad_req.insert("bogus.unchecked.cap".to_owned());
            let err = ReleaseCapabilityDisclosure::from_bound_scan(target, bad_req, Some(bad_bound))
                .unwrap_err();
            prop_assert_eq!(&err, &ReleaseDisclosureError::TargetMismatch);
            prop_assert_eq!(err.code(), "target_mismatch");
        }
    }
}
