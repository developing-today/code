#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `query_ceiling`,
//! `cap_profile`, and `app_level` (run `20261223-034941z`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, embed_levels,
    integrate_levels,
};
use id_caps::cap_profile::{
    CapName, CapProfileError, TypedCapExpr, TypedCapProfile, TypedOptionalClause,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::world_caps::PRODUCTION_CATALOG_ENTRIES;
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn frontier_at(seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new("feed"), InputFrontier::list(seq, 0))])
}

fn query_for(graph_id: [u8; 32]) -> Query {
    let var = Variable::new("s").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn input_class_subset() -> impl Strategy<Value = BTreeSet<InputClass>> {
    let all = [
        InputClass::Declared,
        InputClass::Journal,
        InputClass::GraphSnapshot,
        InputClass::ExternalCaptures,
        InputClass::PhaseRecords,
    ];
    proptest::collection::vec(0usize..5, 0..=5).prop_map(move |idxs| {
        idxs.into_iter().map(|i| all[i]).collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CeilingQueryCap` enforces expiry boundaries, admits frontiers at or below
    /// its ceiling, and `attenuate` rejects later expiries or raised ceilings.
    #[test]
    fn query_ceiling_cap_expiry_admits_and_attenuation_invariants(
        graph_bytes in any::<[u8; 32]>(),
        cap_seq in 1u64..1_000,
        req_seq in 0u64..1_500,
        cap_exp in 1_000u64..10_000,
        req_exp in 500u64..12_000,
        now in 500u64..12_000,
    ) {
        let query = query_for(graph_bytes);
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new(graph_bytes),
            &query,
            frontier_at(cap_seq),
            cap_exp,
        );

        prop_assert_eq!(cap.is_expired(now), now >= cap_exp);
        prop_assert_eq!(cap.admits(&frontier_at(req_seq)), req_seq <= cap_seq);

        let att = cap.attenuate(req_exp, frontier_at(req_seq));
        if req_exp > cap_exp {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: cap_exp,
                    requested: req_exp,
                })
            );
        } else if req_seq > cap_seq {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            let narrowed = att.unwrap();
            prop_assert_eq!(narrowed.expires_at, req_exp);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            prop_assert!(cap.admits(&narrowed.ceiling));
        }
    }

    /// `CapName::parse` accepts every production catalog capability, rejects
    /// unknown names, and `TypedCapProfile` round-trips through `to_doc`/`from_doc`.
    #[test]
    fn cap_profile_name_parsing_and_doc_roundtrip(
        idx_a in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        idx_b in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        unknown_suffix in "[a-z]{4,10}",
    ) {
        let name_a = PRODUCTION_CATALOG_ENTRIES[idx_a].name;
        let name_b = PRODUCTION_CATALOG_ENTRIES[idx_b].name;

        let cap_a = CapName::parse(name_a).unwrap();
        let cap_b = CapName::parse(name_b).unwrap();
        prop_assert_eq!(cap_a.as_str(), name_a);
        prop_assert_eq!(cap_b.as_str(), name_b);

        let unknown = format!("nonexistent.{unknown_suffix}");
        prop_assert!(matches!(
            CapName::parse(&unknown),
            Err(CapProfileError::UnknownCapability { ref name }) if name == &unknown
        ), "expected CapProfileError");

        let profile = TypedCapProfile {
            schema_version: 1,
            required: TypedCapExpr::Atom {
                cap: cap_a,
                params: BTreeMap::new(),
            },
            optional: vec![TypedOptionalClause {
                id: "opt-1".to_owned(),
                expr: TypedCapExpr::Atom {
                    cap: cap_b,
                    params: BTreeMap::new(),
                },
                degrade_note: Some("graceful".to_owned()),
            }],
        };

        let doc = profile.to_doc();
        let roundtripped = TypedCapProfile::from_doc(&doc).unwrap();
        prop_assert_eq!(&roundtripped, &profile);
        let names = roundtripped.names();
        prop_assert!(names.contains(&cap_a));
        prop_assert!(names.contains(&cap_b));
    }

    /// `AppLevel` lattice operations (`union`, `covers`, `integrate_levels`,
    /// `check_declared`, `embed_levels`) uphold monotonicity and fail-closed
    /// uncertified rejection.
    #[test]
    fn app_level_lattice_and_declared_check_invariants(
        classes_a in input_class_subset(),
        classes_b in input_class_subset(),
        outward_a in any::<bool>(),
        outward_b in any::<bool>(),
        cert_a in any::<bool>(),
        cert_b in any::<bool>(),
    ) {
        let a = AppLevel {
            classes: classes_a.clone(),
            outward: outward_a,
            certified: cert_a,
        };
        let b = AppLevel {
            classes: classes_b,
            outward: outward_b,
            certified: cert_b,
        };

        // Commutativity and idempotence of union / integrate_levels.
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));
        prop_assert_eq!(a.union(&a), a.clone());

        // Certified levels cover themselves; uncertified derived levels are never covered.
        let declared = DeclaredLevel {
            classes: classes_a,
            outward: outward_a,
        };
        if cert_a {
            prop_assert!(a.covers(&a));
            prop_assert!(check_declared(&declared, &a).is_ok());
        } else {
            prop_assert!(!declared.as_level().covers(&a));
            let err = check_declared(&declared, &a).unwrap_err();
            prop_assert_eq!(err.code, DECLARED_LEVEL_UNCOVERED);
            prop_assert!(err.uncertified);
        }

        let embedded = embed_levels(a.clone(), vec![b.clone()]);
        prop_assert_eq!(embedded.all_certified(), cert_a && cert_b);
        prop_assert_eq!(embedded.rank_vector().len(), 2);
    }
}
