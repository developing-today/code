//! Cross-module property-based tests for `query_cap_terms` and `query_cap`.
//!
//! Producer run: 2026-12-26T16:13:59Z (2026-12-26T10:13:59-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T16:13:59Z|2026-12-26T10:13:59-06:00
//! Refs #4403, Refs #25105

use id_caps::query_cap::{AttenuateError, QueryCap, QueryPathCap};
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadMode, TermsAttenuateError, freshness_narrows,
};
use id_core::graph::cursor::Frontier;
use id_core::graph::read_freshness::FreshnessContract;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn arb_freshness_contract() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0u64..100_000u64)
            .prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn make_cap(graph_bytes: [u8; 32], query_digest: [u8; 32], expires_at: u64) -> QueryCap {
    QueryCap {
        graph: LogicalGraphId::new(graph_bytes),
        query_digest,
        frontier_pin: Frontier([0u8; 32]),
        expires_at,
    }
}

proptest! {
    #[test]
    fn query_cap_expiry_and_attenuation_monotone(
        graph_bytes in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        expires_at in 0u64..1_000_000u64,
        requested in 0u64..1_000_000u64,
        now in 0u64..1_000_000u64,
    ) {
        let cap = make_cap(graph_bytes, query_digest, expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.id(), cap.id());

        let path_cap = QueryPathCap::from_cap(&cap);
        prop_assert_eq!(path_cap.is_expired(now), cap.is_expired(now));

        let att = cap.attenuate(requested);
        if requested <= expires_at {
            prop_assert!(att.is_ok());
            if let Ok(narrowed) = att {
                prop_assert_eq!(narrowed.expires_at, requested);
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            }
        } else {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested,
                })
            );
        }
    }

    #[test]
    fn read_mode_and_freshness_narrows_order_properties(
        mode_a in arb_read_mode(),
        mode_b in arb_read_mode(),
        f_a in arb_freshness_contract(),
        f_b in arb_freshness_contract(),
    ) {
        // Reflexivity
        prop_assert!(mode_a.covers(mode_a));
        prop_assert!(freshness_narrows(f_a, f_a));

        // Live covers everything; OneShot covers only OneShot.
        prop_assert!(ReadMode::Live.covers(mode_b));
        prop_assert_eq!(ReadMode::OneShot.covers(mode_b), mode_b == ReadMode::OneShot);

        // ServeAndName is the widest freshness contract.
        prop_assert!(freshness_narrows(f_a, FreshnessContract::ServeAndName));
        if matches!(f_b, FreshnessContract::RequireFreshProof { .. }) {
            prop_assert!(!freshness_narrows(FreshnessContract::ServeAndName, f_b));
        }
    }

    #[test]
    fn query_cap_terms_attenuate_enforces_expiry_freshness_and_mode(
        graph_bytes in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        expires_at in 10u64..100_000u64,
        new_exp in 0u64..200_000u64,
        parent_freshness in arb_freshness_contract(),
        req_freshness in arb_freshness_contract(),
        parent_mode in arb_read_mode(),
        req_mode in arb_read_mode(),
    ) {
        let cap = make_cap(graph_bytes, query_digest, expires_at);
        let terms = QueryCapTerms::new(cap, "world.ns", parent_freshness, parent_mode);

        let narrowing = Narrowing {
            expires_at: Some(new_exp),
            freshness: Some(req_freshness),
            mode: Some(req_mode),
        };
        let res = terms.attenuate(narrowing);

        if new_exp > expires_at {
            prop_assert!(matches!(res, Err(TermsAttenuateError::Expiry(_))));
        } else if !freshness_narrows(req_freshness, parent_freshness) {
            prop_assert!(matches!(res, Err(TermsAttenuateError::LooserFreshness { .. })), "expected LooserFreshness");
        } else if !parent_mode.covers(req_mode) {
            prop_assert_eq!(res, Err(TermsAttenuateError::WiderMode));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(child) = res {
                prop_assert_eq!(child.cap.expires_at, new_exp);
                prop_assert_eq!(child.freshness, req_freshness);
                prop_assert_eq!(child.mode, req_mode);
                prop_assert_eq!(child.namespace, "world.ns");
            }
        }
    }
}
