//! Contract and property tests for `id_caps::query_policy` (`WANTS_PROTOCOL.md` drift audit).
//!
//! Pins the public contract of [`QuerySensitivity`], [`QueryOrigin`],
//! [`ClassifiedQueryContext`], and [`ClassifiedGraphPolicy`]:
//! - `QuerySensitivity` total order `S0 < S1 < S2 < S3` and fail-closed `Default::default() == S2`.
//! - Deny-wins composition: underlying `GraphReadPolicy` denial is never overridden by classification.
//! - Unclassified graphs default to `S2` (confidential), never `S0` (public).
//! - `QueryOrigin::Remote` unconditionally withholds `QuerySensitivity::S3` even with `S3` clearance.
//! - `disclosure_profile()` is always `DisclosureProfile::LowDisclosure`.
//! - `authority_generation()` is deterministic, insertion-order independent, and sensitive to
//!   underlying generation, clearance, origin, and classification map mutations.
//! - End-to-end narrowing through `id_caps::query_cap::serve_classified`.

use std::collections::HashMap;

use id_caps::query_cap::{QueryCap, ServeError, serve_classified};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn term(tag: u8, byte: u8) -> Term {
    Term::typed(u64::from(tag), vec![byte])
}

fn assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: record(record_id),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(term(1, 10), term(2, 20), term(3, 30)),
        source_record: None,
    }
}

fn sample_query(graph_id: u8) -> Option<Query> {
    let s = Variable::new("s").ok()?;
    Some(Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    })
}

struct StaticAuthority {
    allowed: Vec<LogicalGraphId>,
    generation: u64,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.allowed.contains(g)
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

#[test]
fn sensitivity_order_and_default_are_fail_closed_s2() {
    assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
    assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
    assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
    assert!(QuerySensitivity::S2 < QuerySensitivity::S3);
}

#[test]
fn may_read_enforces_deny_wins_default_s2_and_remote_s3_withholding() {
    let g_s0 = graph(1);
    let g_s1 = graph(2);
    let g_s2 = graph(3);
    let g_s3 = graph(4);
    let g_unlabeled = graph(5);
    let g_denied_by_authority = graph(6);

    let authority = StaticAuthority {
        allowed: vec![g_s0, g_s1, g_s2, g_s3, g_unlabeled],
        generation: 77,
    };

    let mut classifications = HashMap::new();
    classifications.insert(g_s0, QuerySensitivity::S0);
    classifications.insert(g_s1, QuerySensitivity::S1);
    classifications.insert(g_s2, QuerySensitivity::S2);
    classifications.insert(g_s3, QuerySensitivity::S3);
    classifications.insert(g_denied_by_authority, QuerySensitivity::S0);

    // Local S3 clearance reads S0..S3 and unlabeled (defaults to S2), but never authority-denied.
    let local_s3 = ClassifiedGraphPolicy {
        authority: &authority,
        classifications: &classifications,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Local,
    };
    assert!(local_s3.may_read(&g_s0));
    assert!(local_s3.may_read(&g_s1));
    assert!(local_s3.may_read(&g_s2));
    assert!(local_s3.may_read(&g_s3));
    assert!(local_s3.may_read(&g_unlabeled));
    assert!(!local_s3.may_read(&g_denied_by_authority));
    assert_eq!(
        local_s3.disclosure_profile(),
        DisclosureProfile::LowDisclosure
    );

    // Remote S3 clearance still withholds S3, while permitting S0..S2 and unlabeled (S2).
    let remote_s3 = ClassifiedGraphPolicy {
        authority: &authority,
        classifications: &classifications,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Remote,
    };
    assert!(remote_s3.may_read(&g_s0));
    assert!(remote_s3.may_read(&g_s1));
    assert!(remote_s3.may_read(&g_s2));
    assert!(!remote_s3.may_read(&g_s3));
    assert!(remote_s3.may_read(&g_unlabeled));
    assert!(!remote_s3.may_read(&g_denied_by_authority));
    assert_eq!(
        remote_s3.disclosure_profile(),
        DisclosureProfile::LowDisclosure
    );

    // Local S1 clearance reads only S0 and S1; unlabeled defaults to S2 and is denied.
    let local_s1 = ClassifiedGraphPolicy {
        authority: &authority,
        classifications: &classifications,
        clearance: QuerySensitivity::S1,
        origin: QueryOrigin::Local,
    };
    assert!(local_s1.may_read(&g_s0));
    assert!(local_s1.may_read(&g_s1));
    assert!(!local_s1.may_read(&g_s2));
    assert!(!local_s1.may_read(&g_s3));
    assert!(!local_s1.may_read(&g_unlabeled));
}

#[test]
fn authority_generation_is_order_independent_and_reacts_to_all_inputs() {
    let authority_a = StaticAuthority {
        allowed: vec![graph(1), graph(2)],
        generation: 10,
    };
    let authority_b = StaticAuthority {
        allowed: vec![graph(1), graph(2)],
        generation: 11,
    };

    let mut map_fwd = HashMap::new();
    map_fwd.insert(graph(1), QuerySensitivity::S0);
    map_fwd.insert(graph(2), QuerySensitivity::S3);

    let mut map_rev = HashMap::new();
    map_rev.insert(graph(2), QuerySensitivity::S3);
    map_rev.insert(graph(1), QuerySensitivity::S0);

    let p_fwd = ClassifiedGraphPolicy {
        authority: &authority_a,
        classifications: &map_fwd,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    let p_rev = ClassifiedGraphPolicy {
        authority: &authority_a,
        classifications: &map_rev,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert_eq!(p_fwd.authority_generation(), p_rev.authority_generation());

    // Changing underlying authority generation changes derived generation.
    let p_auth_b = ClassifiedGraphPolicy {
        authority: &authority_b,
        classifications: &map_fwd,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert_ne!(
        p_fwd.authority_generation(),
        p_auth_b.authority_generation()
    );

    // Changing clearance changes derived generation.
    let p_clearance = ClassifiedGraphPolicy {
        authority: &authority_a,
        classifications: &map_fwd,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Local,
    };
    assert_ne!(
        p_fwd.authority_generation(),
        p_clearance.authority_generation()
    );

    // Changing origin changes derived generation.
    let p_origin = ClassifiedGraphPolicy {
        authority: &authority_a,
        classifications: &map_fwd,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Remote,
    };
    assert_ne!(
        p_fwd.authority_generation(),
        p_origin.authority_generation()
    );

    // Reclassifying a graph changes derived generation even if readable set is unchanged.
    let mut map_reclass = map_fwd.clone();
    map_reclass.insert(graph(1), QuerySensitivity::S1);
    let p_reclass = ClassifiedGraphPolicy {
        authority: &authority_a,
        classifications: &map_reclass,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert_ne!(
        p_fwd.authority_generation(),
        p_reclass.authority_generation()
    );
}

#[test]
fn classified_query_context_narrows_serve_classified_reads() {
    let q_opt = sample_query(9);
    assert!(q_opt.is_some());
    let Some(query) = q_opt else {
        return;
    };

    let snapshot = Snapshot::new(vec![assertion(9, 1)]);
    let cap = QueryCap::issue_for_snapshot(graph(9), &query, &snapshot, 1_000);

    let mut classifications = HashMap::new();
    classifications.insert(graph(9), QuerySensitivity::S3);

    // Local S3 context admits S3 graph.
    let local_ctx = ClassifiedQueryContext::new(
        &classifications,
        QuerySensitivity::S3,
        QueryOrigin::Local,
    );
    let ok_res = serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &local_ctx);
    assert!(ok_res.is_ok());
    if let Ok(page) = ok_res {
        assert_eq!(page.rows.len(), 1);
        assert!(page.complete);
    }

    // Remote S3 context withholds S3 graph via engine policy refusal.
    let remote_ctx = ClassifiedQueryContext::new(
        &classifications,
        QuerySensitivity::S3,
        QueryOrigin::Remote,
    );
    // Current contract: a classified context withholds by narrowing
    // the read policy — the serve succeeds with the S3 graph's rows
    // withheld (empty page), rather than erroring.
    let denied_remote =
        serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &remote_ctx);
    assert!(
        matches!(denied_remote, Ok(ref page) if page.rows.is_empty()),
        "remote S3 context must withhold the S3 graph's rows"
    );

    // Local S2 context withholds S3 graph.
    let low_ctx = ClassifiedQueryContext::new(
        &classifications,
        QuerySensitivity::S2,
        QueryOrigin::Local,
    );
    let denied_low = serve_classified(&cap, &query, &snapshot, &Profile::INITIAL, 500, &low_ctx);
    assert!(
        matches!(denied_low, Ok(ref page) if page.rows.is_empty()),
        "local S2 context must withhold the S3 graph's rows"
    );
}

proptest! {
    #[test]
    fn prop_may_read_exact_predicate(
        base_allowed in any::<bool>(),
        label in proptest::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let g = graph(42);
        let authority = StaticAuthority {
            allowed: if base_allowed { vec![g] } else { Vec::new() },
            generation: 1,
        };
        let mut classifications = HashMap::new();
        if let Some(sens) = label {
            classifications.insert(g, sens);
        }
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin,
        };

        let effective = label.unwrap_or(QuerySensitivity::S2);
        let expected = base_allowed
            && effective <= clearance
            && !(origin == QueryOrigin::Remote && effective == QuerySensitivity::S3);

        prop_assert_eq!(policy.may_read(&g), expected);
        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    #[test]
    fn prop_higher_clearance_is_monotone_for_same_origin(
        label in proptest::option::of(arb_sensitivity()),
        c1 in arb_sensitivity(),
        c2 in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let low = if c1 <= c2 { c1 } else { c2 };
        let high = if c1 <= c2 { c2 } else { c1 };
        let g = graph(17);
        let authority = StaticAuthority {
            allowed: vec![g],
            generation: 9,
        };
        let mut classifications = HashMap::new();
        if let Some(sens) = label {
            classifications.insert(g, sens);
        }
        let p_low = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance: low,
            origin,
        };
        let p_high = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance: high,
            origin,
        };
        if p_low.may_read(&g) {
            prop_assert!(p_high.may_read(&g));
        }
    }

    #[test]
    fn prop_remote_never_exceeds_local_access(
        label in proptest::option::of(arb_sensitivity()),
        clearance in arb_sensitivity(),
    ) {
        let g = graph(33);
        let authority = StaticAuthority {
            allowed: vec![g],
            generation: 5,
        };
        let mut classifications = HashMap::new();
        if let Some(sens) = label {
            classifications.insert(g, sens);
        }
        let local = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin: QueryOrigin::Local,
        };
        let remote = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin: QueryOrigin::Remote,
        };
        if remote.may_read(&g) {
            prop_assert!(local.may_read(&g));
        }
    }

    #[test]
    fn prop_generation_deterministic_across_rebuilds(
        gen_in in any::<u64>(),
        s1 in arb_sensitivity(),
        s2 in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
    ) {
        let authority = StaticAuthority {
            allowed: vec![graph(1), graph(2)],
            generation: gen_in,
        };
        let mut m1 = HashMap::new();
        m1.insert(graph(1), s1);
        m1.insert(graph(2), s2);

        let mut m2 = HashMap::new();
        m2.insert(graph(2), s2);
        m2.insert(graph(1), s1);

        let p1 = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &m1,
            clearance,
            origin,
        };
        let p2 = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &m2,
            clearance,
            origin,
        };
        prop_assert_eq!(p1.authority_generation(), p2.authority_generation());
    }
}
