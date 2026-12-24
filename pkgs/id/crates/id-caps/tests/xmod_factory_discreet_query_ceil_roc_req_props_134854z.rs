//! Cross-module property-based tests for `factory_discreetness`, `query_ceiling`,
//! and `roc_cap_req` (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PurityLevel;
use id_core::freshness::Frontier as FreshnessFrontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn make_scan(names: BTreeSet<String>, certified: bool, partial: bool) -> UsedCaps {
    UsedCaps::new_analyzer(
        names,
        certified,
        BTreeSet::from(["Main.main".to_owned()]),
        partial,
        BTreeSet::new(),
    )
    .expect("valid UsedCaps")
}

fn sample_query(graph_byte: u8) -> (LogicalGraphId, Query) {
    let g = LogicalGraphId::new([graph_byte; 32]);
    let s = Variable::new("s").expect("valid var");
    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    };
    (g, q)
}

proptest! {
    #[test]
    fn prop_factory_discreetness_uncertified_undeclared_and_sense_key(
        use_empty in any::<bool>(),
    ) {
        let caps = if use_empty {
            BTreeSet::new()
        } else {
            BTreeSet::from(["world.info".to_owned()])
        };

        // Uncertified or partial scans always fail closed with UncertifiedScan.
        let uncert = make_scan(caps.clone(), false, false);
        prop_assert_eq!(
            verify_factory_discreetness(&uncert, &caps),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );
        let partial = make_scan(caps.clone(), true, true);
        prop_assert_eq!(
            verify_factory_discreetness(&partial, &caps),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        // Certified scan using a capability missing from `declared` fails with UndeclaredUse.
        let used_world = make_scan(BTreeSet::from(["world.info".to_owned()]), true, false);
        let err = verify_factory_discreetness(&used_world, &BTreeSet::new());
        prop_assert!(matches!(err, Err(DiscreetnessRefusal::UndeclaredUse { .. })), "expected Err");

        // Certified empty scan is always discreet and projects to an empty read-only sense key.
        let empty_scan = make_scan(BTreeSet::new(), true, false);
        let proof = verify_factory_discreetness(&empty_scan, &BTreeSet::new())
            .expect("empty certified scan is discreet");
        prop_assert!(proof.used.is_empty() && proof.ambient_reads.is_empty());
        let proj = sense_key_projection(&empty_scan.partition_by_purity())
            .expect("empty partition projects to sense key");
        prop_assert!(proj.read_only.is_empty());
    }

    #[test]
    fn prop_ceiling_query_cap_expiry_ttl_and_attenuation_monotone(
        graph_byte in 1_u8..=254_u8,
        expires_at in 100_u64..100_000_u64,
        earlier_delta in 0_u64..100_u64,
        later_delta in 1_u64..100_u64,
        now in 0_u64..200_000_u64,
    ) {
        let (g, q) = sample_query(graph_byte);
        let ceiling = FreshnessFrontier::default();
        let cap = CeilingQueryCap::issue(g, &q, ceiling.clone(), expires_at);

        prop_assert!(cap.matches_query(&q));
        prop_assert!(cap.admits(&ceiling));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));

        // Attenuating to an earlier or equal expiry succeeds and preserves query match.
        let earlier = expires_at.saturating_sub(earlier_delta);
        let att = cap
            .attenuate(earlier, ceiling.clone())
            .expect("earlier expiry attenuates");
        prop_assert!(att.matches_query(&q));
        prop_assert_eq!(att.expires_at, earlier);

        // Attenuating to a strictly later expiry fails closed with LaterExpiry.
        let later = expires_at.saturating_add(later_delta);
        let err = cap.attenuate(later, ceiling);
        prop_assert!(matches!(err, Err(CeilingAttenuateError::LaterExpiry { .. })), "expected Err");
    }

    #[test]
    fn prop_roc_cap_req_compose_pure_empty_and_nonempty_tags(
        include_chat in any::<bool>(),
    ) {
        // Empty requirements at L1Pure yields Ok(None); non-pure rejects empty.
        let empty_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(Vec::new()),
            optional: Vec::new(),
        };
        let pure_res = compose_capability_declarations(&empty_doc, PurityLevel::L1Pure)
            .expect("empty L1Pure succeeds");
        prop_assert!(pure_res.is_none());
        prop_assert!(
            compose_capability_declarations(&empty_doc, PurityLevel::L4GraphContained).is_err()
        );

        let mut caps = vec!["world.info"];
        if include_chat {
            caps.push("chat.say");
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };
        let decls = compose_capability_declarations(&doc, PurityLevel::L4GraphContained)
            .expect("valid non-empty compose")
            .expect("non-empty yields Some");

        for name in &caps {
            let cn = CapName::parse(name).expect("known cap");
            prop_assert!(!request_tag_name(cn).is_empty());
            prop_assert!(!result_tag_name(cn).is_empty());
            prop_assert!(decls.has_request_tag(cn));
            prop_assert!(decls.has_result_tag(cn));
        }
    }

    #[test]
    fn prop_roc_cap_req_generate_req_and_result_deterministic(
        include_records in any::<bool>(),
    ) {
        let mut caps = vec!["world.info"];
        if include_records {
            caps.push("records.read");
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
            optional: Vec::new(),
        };
        let r1 = generate_cap_req(&doc, PurityLevel::L4GraphContained).expect("gen req 1");
        let r2 = generate_cap_req(&doc, PurityLevel::L4GraphContained).expect("gen req 2");
        prop_assert_eq!(r1, r2);

        let res1 = generate_cap_result(&doc, PurityLevel::L4GraphContained).expect("gen res 1");
        let res2 = generate_cap_result(&doc, PurityLevel::L4GraphContained).expect("gen res 2");
        prop_assert_eq!(res1, res2);
    }

    #[test]
    fn prop_xmod_discreetness_roc_decl_and_query_ceiling_alignment(
        graph_byte in 1_u8..=254_u8,
        expires_at in 500_u64..50_000_u64,
    ) {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("world.info"),
            optional: Vec::new(),
        };
        let decls = compose_capability_declarations(&doc, PurityLevel::L4GraphContained)
            .expect("compose succeeds")
            .expect("non-empty decls");
        let cn = CapName::parse("world.info").expect("world.info parses");
        prop_assert!(decls.has_request_tag(cn));

        // Matching certified empty scan is discreet and does not widen declared set.
        let scan = make_scan(BTreeSet::new(), true, false);
        let declared = BTreeSet::from(["world.info".to_owned()]);
        prop_assert!(verify_factory_discreetness(&scan, &declared).is_ok());

        // Associated graph query ceiling admits the default frontier and attenuates cleanly.
        let (g, q) = sample_query(graph_byte);
        let cap = CeilingQueryCap::issue(g, &q, FreshnessFrontier::default(), expires_at);
        let att = cap
            .attenuate(expires_at - 1, FreshnessFrontier::default())
            .expect("attenuate succeeds");
        prop_assert!(att.admits(&FreshnessFrontier::default()));
        prop_assert!(!att.is_expired(expires_at - 2));
    }
}
