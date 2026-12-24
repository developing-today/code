//! Cross-module property-based tests for `query_cap`, `query_ceiling`, and `query_policy`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T02:08:02Z` (`2026-12-23T20:08:02-06:00`).
//!
//! Covers:
//! - `query_policy`: `QuerySensitivity` total order (`S0 < S1 < S2 < S3`), default `S2`,
//!   `ClassifiedGraphPolicy::may_read` deny-wins & remote-S3 withholding, `DisclosureProfile::LowDisclosure`,
//!   and insertion-order-independent `authority_generation()`.
//! - `query_cap`: `QueryCap::is_expired` exact boundary (`now >= expires_at`) and `attenuate`
//!   monotonicity (earlier/equal succeeds; strictly later returns `AttenuateError::LaterExpiry`).
//! - `query_ceiling`: `CeilingQueryCap::admits` freshness ceiling comparison and `attenuate`
//!   refusal on later expiry (`LaterExpiry`) or raised ceiling (`RaisedCeiling`).

use std::collections::HashMap;

use id_caps::query_cap::{AttenuateError, QueryCap};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::query_policy::{ClassifiedGraphPolicy, QueryOrigin, QuerySensitivity};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Profile, Query};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct StaticAuthority {
    allow: bool,
    generation: u64,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

fn arb_origin() -> impl Strategy<Value = QueryOrigin> {
    prop_oneof![Just(QueryOrigin::Local), Just(QueryOrigin::Remote)]
}

fn empty_query() -> Query {
    Query {
        patterns: vec![],
        projection: vec![],
        limit: None,
        cursor: None,
    }
}

fn rel_ceiling(seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs(vec![(
        InputId::new("world-journal"),
        InputFrontier::relation(seq),
    )])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ClassifiedGraphPolicy::may_read` enforces deny-wins over underlying authority,
    /// defaults unclassified graphs to `S2`, and always withholds `S3` for `QueryOrigin::Remote`.
    #[test]
    fn classified_graph_policy_may_read_matches_exact_security_oracle(
        graph_byte in any::<u8>(),
        authority_allows in any::<bool>(),
        classified in prop::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        base_gen in any::<u64>(),
    ) {
        let gid = LogicalGraphId::new([graph_byte; 32]);
        let mut classifications = HashMap::new();
        if let Some(sens) = classified {
            classifications.insert(gid, sens);
        }
        let authority = StaticAuthority {
            allow: authority_allows,
            generation: base_gen,
        };
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin,
        };

        let eff_class = classified.unwrap_or(QuerySensitivity::S2);
        let expected = authority_allows
            && eff_class <= clearance
            && !(origin == QueryOrigin::Remote && eff_class == QuerySensitivity::S3);
        prop_assert_eq!(policy.may_read(&gid), expected);
        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    /// `ClassifiedGraphPolicy::authority_generation` is deterministic and independent of
    /// `HashMap` insertion order across distinct graphs.
    #[test]
    fn classified_graph_policy_generation_is_order_independent(
        g1 in 1u8..120u8,
        g2 in 121u8..=250u8,
        s1 in arb_sensitivity(),
        s2 in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        base_gen in any::<u64>(),
    ) {
        let id1 = LogicalGraphId::new([g1; 32]);
        let id2 = LogicalGraphId::new([g2; 32]);

        let mut map_a = HashMap::new();
        map_a.insert(id1, s1);
        map_a.insert(id2, s2);

        let mut map_b = HashMap::new();
        map_b.insert(id2, s2);
        map_b.insert(id1, s1);

        let authority = StaticAuthority {
            allow: true,
            generation: base_gen,
        };
        let pol_a = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &map_a,
            clearance,
            origin,
        };
        let pol_b = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &map_b,
            clearance,
            origin,
        };
        prop_assert_eq!(pol_a.authority_generation(), pol_b.authority_generation());
    }

    /// `QueryCap::is_expired` triggers iff `now >= expires_at`, and `attenuate` succeeds
    /// iff `requested <= expires_at`.
    #[test]
    fn query_cap_expiry_and_attenuation_boundaries(
        expires_at in 0u64..=100_000u64,
        requested in 0u64..=100_000u64,
        now in 0u64..=100_000u64,
    ) {
        let q = empty_query();
        let cap = QueryCap::issue(LogicalGraphId::new([7; 32]), &q, Frontier::empty(), expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        match cap.attenuate(requested) {
            Ok(narrowed) => {
                prop_assert!(requested <= expires_at);
                prop_assert_eq!(narrowed.is_expired(now), now >= requested);
            }
            Err(AttenuateError::LaterExpiry {
                cap_expires_at,
                requested: req_out,
            }) => {
                prop_assert!(requested > expires_at);
                prop_assert_eq!(cap_expires_at, expires_at);
                prop_assert_eq!(req_out, requested);
            }
        }
    }

    /// `CeilingQueryCap::admits` accepts frontiers at or below ceiling, and `attenuate`
    /// enforces both expiry narrowing and ceiling lowering.
    #[test]
    fn ceiling_query_cap_admits_and_attenuates_monotonically(
        base_seq in 0u64..=500u64,
        probe_seq in 0u64..=500u64,
        base_exp in 0u64..=10_000u64,
        new_exp in 0u64..=10_000u64,
    ) {
        let q = empty_query();
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new([9; 32]),
            &q,
            rel_ceiling(base_seq),
            base_exp,
        );
        prop_assert_eq!(cap.admits(&rel_ceiling(probe_seq)), probe_seq <= base_seq);

        let res = cap.attenuate(new_exp, rel_ceiling(probe_seq));
        if new_exp > base_exp {
            prop_assert!(matches!(res, Err(CeilingAttenuateError::LaterExpiry { .. })), "expected CeilingAttenuateError");
        } else if probe_seq > base_seq {
            prop_assert!(matches!(res, Err(CeilingAttenuateError::RaisedCeiling)));
        } else {
            let Ok(narrowed) = res else {
                prop_assert!(false, "valid ceiling attenuation must succeed");
                return Ok(());
            };
            prop_assert!(narrowed.admits(&rel_ceiling(probe_seq)));
            if probe_seq < base_seq {
                prop_assert!(!narrowed.admits(&rel_ceiling(base_seq)));
            }
        }
    }
}

#[test]
fn query_sensitivity_default_is_s2_and_strictly_ordered() {
    assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
    assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
    assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
    assert!(QuerySensitivity::S2 < QuerySensitivity::S3);
}
