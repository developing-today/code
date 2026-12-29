//! Cross-module property-based tests for `query_cap_terms` and `cap_disclosure`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T11:35:45Z
//! - Run timestamp (America/Chicago): 2026-12-27T05:35:45-06:00
//! - Randomization seed: Gemini|2026-12-27T11:35:45Z|2026-12-27T05:35:45-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    BoundCapabilityScan, CapabilityDisclosure, DisclosureError, ReleaseAuditTarget,
    ReleaseCapabilityDisclosure, ReleaseDisclosureError,
};
use id_caps::query_cap::QueryCap;
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadMode, TermsAttenuateError, freshness_narrows,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_caps::WANTS_VERSION;
use id_core::graph::cursor::Frontier;
use id_core::graph::read_freshness::FreshnessContract;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;
use serde_json::json;

fn read_mode_strategy() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn freshness_strategy() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..=10_000u64)
            .prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn known_caps_vec() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn known_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let all = known_caps_vec();
    let count = all.len().max(1);
    prop::collection::vec(0usize..count, 0..=6).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| all.get(i).cloned())
            .collect()
    })
}

fn parse_used_caps(used: &BTreeSet<String>, certified: bool, partial: bool) -> UsedCaps {
    let used_vec: Vec<&str> = used.iter().map(String::as_str).collect();
    let record = json!({
        "v": WANTS_VERSION,
        "subject": "worlds/audit-113545z",
        "used": used_vec,
        "certified": certified,
        "entry_points": ["Main.main"],
        "scope": if partial { "partial" } else { "whole-world" },
    })
    .to_string();
    let (_subject, caps) = UsedCaps::parse_record(&record).unwrap();
    caps
}

proptest! {
    #[test]
    fn read_mode_and_freshness_narrows_preorder_laws(
        m1 in read_mode_strategy(),
        m2 in read_mode_strategy(),
        f1 in freshness_strategy(),
        f2 in freshness_strategy(),
        f3 in freshness_strategy(),
    ) {
        prop_assert!(m1.covers(m1));
        prop_assert!(ReadMode::Live.covers(m2));
        prop_assert_eq!(ReadMode::OneShot.covers(m2), m2 == ReadMode::OneShot);

        prop_assert!(freshness_narrows(f1, f1));
        prop_assert!(freshness_narrows(f1, FreshnessContract::ServeAndName));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
    }

    #[test]
    fn query_cap_terms_attenuate_strictly_narrows_or_refuses(
        parent_exp in 100u64..=10_000u64,
        req_exp in 50u64..=12_000u64,
        parent_fresh in freshness_strategy(),
        req_fresh in freshness_strategy(),
        parent_mode in read_mode_strategy(),
        req_mode in read_mode_strategy(),
    ) {
        let base_cap = QueryCap {
            graph: LogicalGraphId::new([7u8; 32]),
            query_digest: [3u8; 32],
            frontier_pin: Frontier([9u8; 32]),
            expires_at: parent_exp,
        };
        let terms = QueryCapTerms::new(base_cap, "ns.audit", parent_fresh, parent_mode);

        let res = terms.attenuate(Narrowing {
            expires_at: Some(req_exp),
            freshness: Some(req_fresh),
            mode: Some(req_mode),
        });

        if req_exp > parent_exp {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))), "expected Err(TermsAttenuateError::Expiry)");
        } else if !freshness_narrows(req_fresh, parent_fresh) {
            prop_assert!(matches!(res, Err(TermsAttenuateError::LooserFreshness { .. })), "expected Err(TermsAttenuateError::LooserFreshness)");
        } else if !parent_mode.covers(req_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            let narrowed = res.unwrap();
            prop_assert_eq!(narrowed.cap.expires_at, req_exp);
            prop_assert_eq!(narrowed.freshness, req_fresh);
            prop_assert_eq!(narrowed.mode, req_mode);
            prop_assert_eq!(narrowed.namespace, terms.namespace);
        }
    }

    #[test]
    fn cap_disclosure_unknown_vs_certified_and_undeclared_fail_closed(
        requested in known_subset_strategy(),
        extra_candidate in known_subset_strategy(),
    ) {
        let unknown_disc = CapabilityDisclosure::from_scan(requested.clone(), None).unwrap();
        prop_assert!(unknown_disc.is_unknown());
        prop_assert!(!unknown_disc.is_certified());
        prop_assert_eq!(unknown_disc.requested_not_observed(), None);

        let used_subset: BTreeSet<String> = requested.iter().step_by(2).cloned().collect();
        let certified_scan = parse_used_caps(&used_subset, true, false);
        let cert_disc =
            CapabilityDisclosure::from_scan(requested.clone(), Some(&certified_scan)).unwrap();
        prop_assert!(cert_disc.is_certified());
        prop_assert!(!cert_disc.is_unknown());
        prop_assert_eq!(cert_disc.certified_used(), Some(&used_subset));
        let expected_unobserved: BTreeSet<String> =
            requested.difference(&used_subset).cloned().collect();
        prop_assert_eq!(cert_disc.requested_not_observed(), Some(expected_unobserved));

        let undeclared: BTreeSet<String> =
            extra_candidate.difference(&requested).cloned().collect();
        if !undeclared.is_empty() {
            let bad_scan = parse_used_caps(&extra_candidate, true, false);
            prop_assert_eq!(
                CapabilityDisclosure::from_scan(requested, Some(&bad_scan)),
                Err(DisclosureError::UndeclaredUsage(undeclared))
            );
        }
    }

    #[test]
    fn release_capability_disclosure_target_binding_and_mismatch_refusal(
        requested in known_subset_strategy(),
        rel_a in any::<[u8; 32]>(),
        prog_a in any::<[u8; 32]>(),
        analyzer in any::<[u8; 32]>(),
    ) {
        let target_a = ReleaseAuditTarget {
            release: rel_a,
            program: prog_a,
        };
        let used = parse_used_caps(&requested, true, false);
        let bound = BoundCapabilityScan {
            target: target_a,
            analyzer,
            used: &used,
        };

        let ok = ReleaseCapabilityDisclosure::from_bound_scan(
            target_a,
            requested.clone(),
            Some(bound),
        )
        .unwrap();
        prop_assert!(ok.disclosure().is_certified());
        prop_assert!(ok.analyzer_blake3().is_some());

        let mut rel_b = rel_a;
        rel_b[0] ^= 0xFF;
        let target_b = ReleaseAuditTarget {
            release: rel_b,
            program: prog_a,
        };
        prop_assert_eq!(
            ReleaseCapabilityDisclosure::from_bound_scan(target_b, requested, Some(bound)),
            Err(ReleaseDisclosureError::TargetMismatch)
        );
    }

    #[test]
    fn cross_module_certified_disclosure_and_attenuated_query_terms_alignment(
        requested in known_subset_strategy(),
        parent_exp in 500u64..=5_000u64,
        shrink in 0u64..=400u64,
        max_age in 10u64..=1_000u64,
    ) {
        let used = parse_used_caps(&requested, true, false);
        let disc = CapabilityDisclosure::from_scan(requested.clone(), Some(&used)).unwrap();
        prop_assert!(disc.is_certified());
        prop_assert_eq!(disc.requested_caps(), &requested);

        let cap = QueryCap {
            graph: LogicalGraphId::new([1u8; 32]),
            query_digest: [2u8; 32],
            frontier_pin: Frontier([3u8; 32]),
            expires_at: parent_exp,
        };
        let parent_terms = QueryCapTerms::new(
            cap,
            "ns.disclosed",
            FreshnessContract::ServeAndName,
            ReadMode::Live,
        );
        let narrowed = parent_terms
            .attenuate(Narrowing {
                expires_at: Some(parent_exp - shrink),
                freshness: Some(FreshnessContract::RequireFreshProof {
                    max_age_ms: max_age,
                }),
                mode: Some(ReadMode::OneShot),
            })
            .unwrap();
        prop_assert!(freshness_narrows(narrowed.freshness, parent_terms.freshness));
        prop_assert!(parent_terms.mode.covers(narrowed.mode));
        prop_assert_eq!(disc.state_name(), "certified");
    }
}
