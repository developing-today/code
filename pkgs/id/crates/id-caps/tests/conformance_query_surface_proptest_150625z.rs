//! Property-based tests for `conformance_kit`, `query_cap`, and `surface_host`.
//!
//! Producer batch `20261223-150625z` (Refs #4403, Refs #25105).

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::conformance_kit::{
    ConformanceCaseResult, ConformanceReport, ConformanceSuite, run_core_conformance_kit,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::graph::query::{Query, Snapshot, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn sample_query(graph_byte: u8) -> Query {
    let graph = LogicalGraphId::new([graph_byte; 32]);
    let var = Variable::new("s").ok();
    let projection = var.iter().cloned().collect();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph),
            subject: var.map(TermPattern::Var),
            predicate: None,
            object: None,
        }],
        projection,
        limit: None,
        cursor: None,
    }
}

fn suite_from_idx(idx: u8) -> ConformanceSuite {
    match idx % 4 {
        0 => ConformanceSuite::C1CapabilityHonesty,
        1 => ConformanceSuite::C3SpecializationHonesty,
        2 => ConformanceSuite::C4PreflightExpressionOracle,
        _ => ConformanceSuite::DeclarationMatrix,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn conformance_kit_report_invariants_and_shipped_declarations(
        id_byte in any::<u8>(),
        case_count in 1usize..=6usize,
        fail_first in any::<bool>(),
        use_gemini in any::<bool>(),
    ) {
        let empty = ConformanceReport {
            platform: "empty".to_owned(),
            total: 0,
            passed: 0,
            failed: 0,
            results: vec![],
        };
        prop_assert!(!empty.all_passed());

        let cases: Vec<(ConformanceSuite, String)> = (0..case_count)
            .map(|i| (suite_from_idx(i as u8), format!("case.{i}")))
            .collect();
        let results: Vec<ConformanceCaseResult> = cases
            .iter()
            .enumerate()
            .map(|(i, (suite, id))| ConformanceCaseResult {
                id: id.clone(),
                suite: *suite,
                passed: !(fail_first && i == 0),
                detail: String::new(),
            })
            .collect();
        let passed_count = results.iter().filter(|r| r.passed).count();
        let failed_count = case_count.saturating_sub(passed_count);
        let report = ConformanceReport {
            platform: "synthetic".to_owned(),
            total: case_count,
            passed: passed_count,
            failed: failed_count,
            results,
        };
        prop_assert_eq!(report.all_passed(), !fail_first);

        let expected_rev: Vec<(ConformanceSuite, &str)> = cases
            .iter()
            .rev()
            .map(|(suite, id)| (*suite, id.as_str()))
            .collect();
        prop_assert_eq!(report.passes_exact_cases(&expected_rev), !fail_first);

        let identity = ProviderIdentity([id_byte; 32]);
        let decl = if use_gemini {
            gemini_platform_declaration(identity, 1, 1_700_000_000)
        } else {
            roc_world_platform_declaration(identity, 1, 1_700_000_000)
        };
        let shipped = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(shipped.all_passed());
        let partitioned = shipped.by_suite(ConformanceSuite::C1CapabilityHonesty).len()
            + shipped.by_suite(ConformanceSuite::C3SpecializationHonesty).len()
            + shipped.by_suite(ConformanceSuite::C4PreflightExpressionOracle).len()
            + shipped.by_suite(ConformanceSuite::DeclarationMatrix).len();
        prop_assert_eq!(partitioned, shipped.total);
    }

    #[test]
    fn query_cap_and_path_cap_attenuation_and_expiry_invariants(
        graph_a in any::<u8>(),
        graph_b in any::<u8>(),
        expires_at in 1u64..10_000_000u64,
        candidate_exp in 0u64..20_000_000u64,
        now in 0u64..20_000_000u64,
    ) {
        let snapshot = Snapshot::new(vec![]);
        let g = LogicalGraphId::new([graph_a; 32]);
        let q1 = sample_query(graph_a);
        let q2 = sample_query(graph_b.wrapping_add(1).wrapping_add(graph_a));

        let cap = QueryCap::issue_for_snapshot(g, &q1, &snapshot, expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        let att = cap.attenuate(candidate_exp);
        if candidate_exp <= expires_at {
            prop_assert!(att.is_ok());
            if let Ok(narrowed) = att {
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrowed.expires_at, candidate_exp);
            }
        } else {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: candidate_exp,
                })
            );
        }

        let empty_path = QueryPathCap::issue_for_snapshot(g, &[], &snapshot, expires_at);
        prop_assert_eq!(empty_path, Err(PathIssueError::EmptyPathSet));

        let from_single = QueryPathCap::from_cap(&cap);
        prop_assert_eq!(from_single.query_digests.len(), 1);
        prop_assert!(from_single.names(&q1));
        prop_assert_eq!(from_single.is_expired(now), now >= expires_at);

        prop_assert_eq!(
            from_single.attenuate(&[], expires_at),
            Err(PathAttenuateError::EmptySubset)
        );
        if q2.digest() != q1.digest() {
            prop_assert_eq!(
                from_single.attenuate(&[q2.digest()], expires_at),
                Err(PathAttenuateError::NotInSet { digest: q2.digest() })
            );
        }
        if candidate_exp <= expires_at {
            let narrowed_path = from_single.attenuate(&[q1.digest()], candidate_exp);
            prop_assert!(narrowed_path.is_ok());
        } else {
            prop_assert_eq!(
                from_single.attenuate(&[q1.digest()], candidate_exp),
                Err(PathAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: candidate_exp,
                })
            );
        }
    }

    #[test]
    fn surface_host_serializes_and_edit_with_retry_contract(
        agent_byte in 1u8..=200u8,
        payload in "[a-zA-Z0-9 _-]{1,48}",
        abandon in any::<bool>(),
    ) {
        let world = "studio-prop";
        let t0 = 1_800_000_000u64;
        let owner = SurfaceActor::owner("owner");
        let agent_id = AgentId([agent_byte; 32]);
        let editor = SurfaceActor::agent(agent_id, "participant");

        let mut registry = RoleRegistry::new(world);
        registry.install_starters("owner", t0);
        let grant_res = registry.grant("participant", agent_id, "owner", t0);
        prop_assert!(grant_res.decision.is_ok());

        let mut surfaces = WorkSurfaces::new(world);
        let def = DocumentDefinition {
            name: "log".to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert!(surfaces.define_document(&owner, def, t0).is_ok());

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());
        let rev_before = host.read(|s| s.revision());

        let outcome = host.edit_with_retry(&registry, &editor, "log", 3, t0 + 1, |_view, _stale| {
            if abandon {
                None
            } else {
                Some(EditOp::Append {
                    text: payload.clone(),
                })
            }
        });

        if abandon {
            prop_assert_eq!(outcome, Ok(RetryOutcome::Abandoned { rejections: 0 }));
            prop_assert_eq!(host.into_surfaces().revision(), rev_before);
        } else {
            prop_assert!(matches!(
                outcome,
                Ok(RetryOutcome::Edited { rejections: 0, .. })
            ), "expected RetryOutcome");
            let recovered = host.into_surfaces();
            prop_assert!(recovered.revision() > rev_before);
        }
    }
}
