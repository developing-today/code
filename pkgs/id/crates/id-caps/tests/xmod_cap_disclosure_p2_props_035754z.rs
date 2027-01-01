//! Pass-2 property-based tests for `cap_disclosure` invariants and
//! `used_caps::UsedCaps` cross-module parity (`2027-01-01T03:57:54Z`,
//! Refs #22045).
//!
//! Covers:
//! - Error precedence: `UnknownRequested` precedes `UndeclaredUsage`, and
//!   `ReleaseDisclosureError::TargetMismatch` precedes all `DisclosureError`
//!   variants.
//! - Exact parity between `CapabilityDisclosure::from_scan` on certified scans
//!   and `UsedCaps::pair_with_declared`.
//! - Non-authoritative guarantee for uncertified/partial scans and strict
//!   distinction between `unknown` and certified-empty (`caps: []`).
//! - Release audit envelope BLAKE3 hex formatting, determinism, and error code
//!   forwarding.

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY, is_known};
use proptest::prelude::*;
use serde_json::{Value, json};

fn select_catalog_caps(indices: &[usize]) -> BTreeSet<String> {
    let ordered = PROVIDER_REGISTRY.ordered_names();
    if ordered.is_empty() {
        return BTreeSet::new();
    }
    indices
        .iter()
        .map(|&idx| ordered[idx % ordered.len()].to_owned())
        .collect()
}

fn certified_used_caps(used: &BTreeSet<String>) -> Result<UsedCaps, String> {
    let used_vec: Vec<&str> = used.iter().map(String::as_str).collect();
    let payload = json!({
        "v": 1,
        "subject": "world:p2-cap-disclosure",
        "certified": true,
        "scope": "whole-world",
        "used": used_vec,
        "entry_points": ["Main.main"],
        "unreachable_refs": [],
    });
    let text = serde_json::to_string(&payload).map_err(|err| err.to_string())?;
    let (_subject, record) = UsedCaps::parse_record(&text).map_err(|err| format!("{err:?}"))?;
    Ok(record)
}

fn uncertified_used_caps(used: BTreeSet<String>, partial: bool) -> Result<UsedCaps, String> {
    let mut entry_points = BTreeSet::new();
    entry_points.insert("Main.main".to_owned());
    UsedCaps::new(used, false, entry_points, partial, BTreeSet::new())
        .map_err(|err| format!("{err:?}"))
}

fn bytes_to_lower_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_unknown_requested_precedes_certified_undeclared_usage(
        req_idx in prop::collection::vec(0usize..64, 0..6),
        used_idx in prop::collection::vec(0usize..64, 0..6),
        bad_suffixes in prop::collection::vec("[a-z0-9]{1,10}", 1..4),
    ) {
        let mut requested = select_catalog_caps(&req_idx);
        let used = select_catalog_caps(&used_idx);

        let mut expected_unknown = BTreeSet::new();
        for suffix in bad_suffixes {
            let candidate = format!("p2.unknown.{suffix}");
            if !is_known(&candidate) {
                requested.insert(candidate.clone());
                expected_unknown.insert(candidate);
            }
        }
        prop_assume!(!expected_unknown.is_empty());

        let scan_res = certified_used_caps(&used);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let with_scan = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan));
            prop_assert_eq!(
                &with_scan,
                &Err(DisclosureError::UnknownRequested(expected_unknown.clone()))
            );
            if let Err(err) = with_scan {
                prop_assert_eq!(err.code(), "unknown_requested");
            }

            let without_scan = CapabilityDisclosure::from_scan(requested, None);
            prop_assert_eq!(
                without_scan,
                Err(DisclosureError::UnknownRequested(expected_unknown))
            );
        }
    }

    #[test]
    fn prop_certified_disclosure_matches_pair_with_declared_and_json_contract(
        req_idx in prop::collection::vec(0usize..64, 0..8),
        used_idx in prop::collection::vec(0usize..64, 0..8),
    ) {
        let requested = select_catalog_caps(&req_idx);
        let used = select_catalog_caps(&used_idx);

        let scan_res = certified_used_caps(&used);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let pairing = scan.pair_with_declared(&requested);
            let res = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan));

            if !pairing.under_declared.is_empty() {
                prop_assert_eq!(
                    &res,
                    &Err(DisclosureError::UndeclaredUsage(pairing.under_declared.clone()))
                );
                if let Err(err) = res {
                    prop_assert_eq!(err.code(), "undeclared_usage");
                }
            } else {
                prop_assert!(res.is_ok());
                if let Ok(disc) = res {
                    prop_assert!(disc.is_certified());
                    prop_assert!(!disc.is_unknown());
                    prop_assert_eq!(disc.state_name(), "certified");
                    prop_assert_eq!(disc.requested_caps(), &requested);
                    prop_assert_eq!(disc.certified_used(), Some(&used));
                    prop_assert_eq!(disc.requested_not_observed(), pairing.over_declared);

                    let val_res = serde_json::to_value(&disc);
                    prop_assert!(val_res.is_ok());
                    if let Ok(val) = val_res {
                        prop_assert_eq!(&val["requested"]["caps"], &json!(requested));
                        prop_assert_eq!(&val["discovered_used"]["state"], &Value::String("certified".to_owned()));
                        prop_assert_eq!(&val["discovered_used"]["caps"], &json!(used));
                        prop_assert!(val["discovered_used"].get("partial").is_none());
                        prop_assert!(val["discovered_used"].get("reason").is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn prop_uncertified_disclosure_never_authoritative_and_reason_matches_partial(
        req_idx in prop::collection::vec(0usize..64, 0..6),
        used_idx in prop::collection::vec(0usize..64, 0..6),
        include_unknown_marker in any::<bool>(),
        partial in any::<bool>(),
    ) {
        let requested = select_catalog_caps(&req_idx);
        let mut used = select_catalog_caps(&used_idx);
        if include_unknown_marker {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }

        let scan_res = uncertified_used_caps(used.clone(), partial);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let res = CapabilityDisclosure::from_scan(requested.clone(), Some(&scan));
            prop_assert!(res.is_ok());
            if let Ok(disc) = res {
                prop_assert!(!disc.is_certified());
                prop_assert!(!disc.is_unknown());
                prop_assert_eq!(disc.state_name(), "not_certified");
                prop_assert_eq!(disc.requested_caps(), &requested);
                prop_assert_eq!(disc.certified_used(), None);
                prop_assert_eq!(disc.requested_not_observed(), None);

                let expected_reason = if partial {
                    "partial_scope"
                } else {
                    "uncertified_analysis"
                };

                let val_res = serde_json::to_value(&disc);
                prop_assert!(val_res.is_ok());
                if let Ok(val) = val_res {
                    let du = &val["discovered_used"];
                    prop_assert_eq!(&du["state"], &Value::String("not_certified".to_owned()));
                    prop_assert!(du.get("caps").is_none());
                    prop_assert_eq!(&du["reason"], &Value::String(expected_reason.to_owned()));
                    prop_assert_eq!(&du["partial"]["non_authoritative"], &Value::Bool(true));
                    prop_assert_eq!(&du["partial"]["caps"], &json!(used));
                }
            }
        }
    }

    #[test]
    fn prop_none_scan_always_unknown_never_certified_empty(
        req_idx in prop::collection::vec(0usize..64, 0..8),
    ) {
        let requested = select_catalog_caps(&req_idx);
        let res = CapabilityDisclosure::from_scan(requested.clone(), None);
        prop_assert!(res.is_ok());
        if let Ok(disc) = res {
            prop_assert!(disc.is_unknown());
            prop_assert!(!disc.is_certified());
            prop_assert_eq!(disc.state_name(), "unknown");
            prop_assert_eq!(disc.requested_caps(), &requested);
            prop_assert_eq!(disc.certified_used(), None);
            prop_assert_eq!(disc.requested_not_observed(), None);

            let val_res = serde_json::to_value(&disc);
            prop_assert!(val_res.is_ok());
            if let Ok(val) = val_res {
                prop_assert_eq!(&val["requested"]["caps"], &json!(requested));
                prop_assert_eq!(&val["discovered_used"], &json!({"state": "unknown"}));
                prop_assert!(val["discovered_used"].get("caps").is_none());
            }
        }
    }

    #[test]
    fn prop_release_disclosure_target_mismatch_precedes_all_disclosure_errors(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        flip_release in any::<bool>(),
        flip_index in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
        req_idx in prop::collection::vec(0usize..64, 0..5),
        used_idx in prop::collection::vec(0usize..64, 0..5),
        inject_bad_req in any::<bool>(),
    ) {
        let target = ReleaseAuditTarget { release, program };
        let mut mismatched = target;
        if flip_release {
            mismatched.release[flip_index] ^= flip_mask;
        } else {
            mismatched.program[flip_index] ^= flip_mask;
        }
        prop_assert_ne!(target, mismatched);

        let mut requested = select_catalog_caps(&req_idx);
        if inject_bad_req {
            requested.insert("p2.mismatch.unknown".to_owned());
        }
        let used = select_catalog_caps(&used_idx);

        let scan_res = certified_used_caps(&used);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let bound = BoundCapabilityScan {
                target: mismatched,
                analyzer,
                used: &scan,
            };
            let res = ReleaseCapabilityDisclosure::from_bound_scan(target, requested, Some(bound));
            prop_assert_eq!(&res, &Err(ReleaseDisclosureError::TargetMismatch));
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "target_mismatch");
            }
        }
    }

    #[test]
    fn prop_release_disclosure_bound_and_unbound_digests_and_error_forwarding(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        req_idx in prop::collection::vec(0usize..64, 0..6),
        used_idx in prop::collection::vec(0usize..64, 0..6),
    ) {
        let target = ReleaseAuditTarget { release, program };
        let requested = select_catalog_caps(&req_idx);
        let used = select_catalog_caps(&used_idx);

        let expected_release_hex = bytes_to_lower_hex(&release);
        let expected_program_hex = bytes_to_lower_hex(&program);
        let expected_analyzer_hex = bytes_to_lower_hex(&analyzer);

        let unbound_res =
            ReleaseCapabilityDisclosure::from_bound_scan(target, requested.clone(), None);
        prop_assert!(unbound_res.is_ok());
        if let Ok(unbound) = unbound_res {
            prop_assert_eq!(unbound.format_name(), "id.release-capability-audit.v1");
            prop_assert_eq!(unbound.release_blake3(), expected_release_hex.as_str());
            prop_assert_eq!(unbound.program_blake3(), expected_program_hex.as_str());
            prop_assert_eq!(unbound.analyzer_blake3(), None);
            prop_assert!(unbound.disclosure().is_unknown());

            let val_res = serde_json::to_value(&unbound);
            prop_assert!(val_res.is_ok());
            if let Ok(val) = val_res {
                prop_assert_eq!(&val["format"], &Value::String("id.release-capability-audit.v1".to_owned()));
                prop_assert_eq!(&val["release_blake3"], &Value::String(expected_release_hex.clone()));
                prop_assert_eq!(&val["program_blake3"], &Value::String(expected_program_hex.clone()));
                prop_assert!(val["analyzer_blake3"].is_null());
            }
        }

        let scan_res = certified_used_caps(&used);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let bound = BoundCapabilityScan {
                target,
                analyzer,
                used: &scan,
            };
            let res = ReleaseCapabilityDisclosure::from_bound_scan(
                target,
                requested.clone(),
                Some(bound),
            );
            let extra: BTreeSet<String> = used.difference(&requested).cloned().collect();
            if extra.is_empty() {
                prop_assert!(res.is_ok());
                if let Ok(report) = res {
                    prop_assert_eq!(report.format_name(), "id.release-capability-audit.v1");
                    prop_assert_eq!(report.release_blake3(), expected_release_hex.as_str());
                    prop_assert_eq!(report.program_blake3(), expected_program_hex.as_str());
                    prop_assert_eq!(report.analyzer_blake3(), Some(expected_analyzer_hex.as_str()));
                    prop_assert!(report.disclosure().is_certified());
                    prop_assert_eq!(report.disclosure().certified_used(), Some(&used));
                }
            } else {
                prop_assert_eq!(
                    &res,
                    &Err(ReleaseDisclosureError::Disclosure(
                        DisclosureError::UndeclaredUsage(extra)
                    ))
                );
                if let Err(err) = res {
                    prop_assert_eq!(err.code(), "undeclared_usage");
                }
            }
        }
    }

    #[test]
    fn prop_release_disclosure_json_determinism_and_hex_bijection(
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
        bit_pos in 0usize..256,
        req_idx in prop::collection::vec(0usize..64, 0..5),
    ) {
        let requested = select_catalog_caps(&req_idx);
        let target = ReleaseAuditTarget { release, program };

        let scan_res = certified_used_caps(&requested);
        prop_assert!(scan_res.is_ok());
        if let Ok(scan) = scan_res {
            let bound = BoundCapabilityScan {
                target,
                analyzer,
                used: &scan,
            };
            let first = ReleaseCapabilityDisclosure::from_bound_scan(
                target,
                requested.clone(),
                Some(bound),
            );
            let second = ReleaseCapabilityDisclosure::from_bound_scan(
                target,
                requested.clone(),
                Some(bound),
            );
            prop_assert_eq!(&first, &second);

            if let Ok(report) = first {
                for digest in [
                    report.release_blake3(),
                    report.program_blake3(),
                ] {
                    prop_assert_eq!(digest.len(), 64);
                    prop_assert!(digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
                }
                let mut flipped_analyzer = analyzer;
                flipped_analyzer[bit_pos / 8] ^= 1u8 << (bit_pos % 8);
                let bound_flipped = BoundCapabilityScan {
                    target,
                    analyzer: flipped_analyzer,
                    used: &scan,
                };
                let report_flipped = ReleaseCapabilityDisclosure::from_bound_scan(
                    target,
                    requested,
                    Some(bound_flipped),
                );
                prop_assert!(report_flipped.is_ok());
                if let Ok(other) = report_flipped {
                    prop_assert_ne!(report.analyzer_blake3(), other.analyzer_blake3());
                    prop_assert_ne!(report, other);
                }
            }
        }
    }
}
