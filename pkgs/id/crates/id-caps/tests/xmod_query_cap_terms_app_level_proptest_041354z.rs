//! Property-based tests for `query_cap_terms` attenuation and `app_level` lattice invariants.
//!
//! Covers:
//! - `ReadMode::covers` partial-order invariants (`Live` covers `OneShot`, never vice versa).
//! - `freshness_narrows` reflexivity, transitivity, and strictness ordering across `ServeAndName`
//!   and `RequireFreshProof { max_age_ms }`.
//! - `QueryCapTerms::attenuate` joint narrowing on expiry, freshness, and read mode, plus refusal
//!   of looser freshness or `OneShot -> Live` widening.
//! - `AppLevel::union` / `integrate_levels` semilattice laws, `covers` soundness, and
//!   `check_declared` acceptance/refusal consistency.

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DeclaredLevel, InputClass, check_declared, embed_levels, integrate_levels,
};
use id_caps::query_cap::QueryCap;
use id_caps::query_cap_terms::{
    Narrowing, QueryCapTerms, ReadMode, TermsAttenuateError, freshness_narrows,
};
use id_core::graph::cursor::Frontier as HashFrontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::graph::read_freshness::FreshnessContract;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn make_query(graph_byte: u8) -> Result<Query, TestCaseError> {
    let var = Variable::new("s")
        .map_err(|e| TestCaseError::fail(format!("variable construction failed: {e:?}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn arb_read_mode() -> impl Strategy<Value = ReadMode> {
    prop_oneof![Just(ReadMode::OneShot), Just(ReadMode::Live)]
}

fn arb_freshness() -> impl Strategy<Value = FreshnessContract> {
    prop_oneof![
        Just(FreshnessContract::ServeAndName),
        (0_u64..=100_000_u64)
            .prop_map(|max_age_ms| FreshnessContract::RequireFreshProof { max_age_ms }),
    ]
}

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (
        prop::collection::btree_set(arb_input_class(), 0..5),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        })
}

proptest! {
    #[test]
    fn read_mode_and_freshness_narrows_order_laws(
        m1 in arb_read_mode(),
        m2 in arb_read_mode(),
        f1 in arb_freshness(),
        f2 in arb_freshness(),
        f3 in arb_freshness(),
    ) {
        prop_assert!(m1.covers(m1));
        prop_assert!(ReadMode::Live.covers(m2));
        prop_assert_eq!(
            ReadMode::OneShot.covers(m2),
            matches!(m2, ReadMode::OneShot)
        );

        prop_assert!(freshness_narrows(f1, f1));
        prop_assert!(freshness_narrows(f1, FreshnessContract::ServeAndName));
        if freshness_narrows(f1, f2) && freshness_narrows(f2, f3) {
            prop_assert!(freshness_narrows(f1, f3));
        }
    }

    #[test]
    fn query_cap_terms_attenuate_enforces_monotonicity(
        graph_byte in any::<u8>(),
        base_exp in 100_u64..=100_000_u64,
        earlier_delta in 0_u64..=100_u64,
        parent_age in 100_u64..=10_000_u64,
        narrower_delta in 0_u64..=100_u64,
        looser_delta in 1_u64..=500_u64,
        ns in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let query = make_query(graph_byte)?;
        let cap = QueryCap::issue(
            LogicalGraphId::new([graph_byte; 32]),
            &query,
            HashFrontier([graph_byte; 32]),
            base_exp,
        );
        let parent_f = FreshnessContract::RequireFreshProof { max_age_ms: parent_age };
        let terms = QueryCapTerms::new(cap, ns, parent_f, ReadMode::Live);

        // Valid narrowing on all 3 axes succeeds.
        let ok = terms.attenuate(Narrowing {
            expires_at: Some(base_exp - earlier_delta),
            freshness: Some(FreshnessContract::RequireFreshProof {
                max_age_ms: parent_age - narrower_delta,
            }),
            mode: Some(ReadMode::OneShot),
        });
        prop_assert!(ok.is_ok());

        // Looser freshness fails with LooserFreshness.
        let bad_f = terms.attenuate(Narrowing {
            expires_at: None,
            freshness: Some(FreshnessContract::RequireFreshProof {
                max_age_ms: parent_age + looser_delta,
            }),
            mode: None,
        });
        prop_assert!(matches!(bad_f, Err(TermsAttenuateError::LooserFreshness { .. })), "expected Err(TermsAttenuateError::LooserFreshness)");

        // Widening OneShot -> Live fails.
        if let Ok(oneshot_terms) = ok {
            let widen_mode = oneshot_terms.attenuate(Narrowing {
                expires_at: None,
                freshness: None,
                mode: Some(ReadMode::Live),
            });
            prop_assert!(widen_mode.is_err());
        }
    }

    #[test]
    fn app_level_union_semilattice_and_declared_coverage(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
        decl_classes in prop::collection::btree_set(arb_input_class(), 0..5),
        decl_outward in any::<bool>(),
    ) {
        // Pure level is certified with empty classes and rank Some(0).
        let pure = AppLevel::pure();
        prop_assert!(pure.certified);
        prop_assert!(pure.classes.is_empty());

        // Union is commutative, associative, and idempotent.
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&b).union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));

        // Embed levels tracks host + slots length and certification conjunction.
        let emb = embed_levels(a.clone(), vec![b.clone(), c.clone()]);
        prop_assert_eq!(emb.rank_vector().len(), 3);
        prop_assert_eq!(emb.all_certified(), a.certified && b.certified && c.certified);

        // check_declared agrees with DeclaredLevel::as_level().covers(&derived).
        let declared = DeclaredLevel {
            classes: decl_classes,
            outward: decl_outward,
        };
        let covers = declared.as_level().covers(&a);
        prop_assert_eq!(check_declared(&declared, &a).is_ok(), covers);
    }
}
