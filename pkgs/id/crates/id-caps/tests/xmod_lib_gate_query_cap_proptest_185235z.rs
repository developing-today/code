#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::library_gate` and
//! `id_caps::query_cap` (Refs #4403, Refs #25105).
//!
//! Verifies compile-time library import gating (`GateSubreason`, exhaustive
//! excess reporting, and certified used-set enforcement) alongside `QueryCap`
//! and `QueryPathCap` issuance, expiry boundaries, and monotonic attenuation.

use std::collections::BTreeSet;

use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::graph::cursor::Frontier;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

const KNOWN_CAPS: &[&str] = &[
    "time.now",
    "random.u64",
    "players.list",
    "chat.say",
    "chat.history",
    "records.read",
];

fn make_record(reqs: &[&str]) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_string(),
        library_name: "audit-lib".to_string(),
        library_version: "1.0.0".to_string(),
        manifest_hash: "blake3:audit185235z".to_string(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: reqs
            .iter()
            .map(|name| PlatformRequirement {
                name: (*name).to_string(),
                version_pin: None,
            })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: "roc-world".to_string(),
            catalog_version: "2026-12".to_string(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn query_for_graph(graph_byte: u8, var_name: &str) -> Option<Query> {
    let var = Variable::new(var_name).ok()?;
    Some(Query {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// When the import closure is certified and every transitive requirement
    /// is known, on-platform, and requested by the world (with discovered-used
    /// contained in declared), `check_import` accepts with no diagnostic.
    #[test]
    fn library_gate_accepts_certified_subset_imports(
        mask in 1u8..(1u8 << 6),
        certified in any::<bool>(),
    ) {
        let mut selected: Vec<&str> = Vec::new();
        for (idx, cap) in KNOWN_CAPS.iter().enumerate() {
            if (mask & (1u8 << idx)) != 0 {
                selected.push(*cap);
            }
        }
        let rec = make_record(&selected);
        let set: BTreeSet<String> = selected.iter().map(|s| (*s).to_string()).collect();
        let inputs = GateInputs {
            platform_surface: set.clone(),
            world_requested: set.clone(),
            discovered_used: set,
            discovered_used_certified: certified,
            require_checked: false,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        if certified {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            prop_assert!(verdict.diagnostic.is_some());
            if let Some(diag) = &verdict.diagnostic {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
                prop_assert!(
                    diag.failures
                        .iter()
                        .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet)
                );
            }
        }
    }

    /// Missing platform capabilities, unrequested capabilities, undeclared
    /// discovered uses, and unknown catalog names each surface their exact
    /// `GateSubreason` and a populated `ImportDiagnostic`.
    #[test]
    fn library_gate_reports_exact_refusal_subreasons(
        unknown_suffix in "[a-z]{4,10}",
        drop_platform in any::<bool>(),
        drop_requested in any::<bool>(),
        add_undeclared_used in any::<bool>(),
    ) {
        let unknown_cap = format!("unknown.cap.{unknown_suffix}");
        let rec = make_record(&["time.now", unknown_cap.as_str()]);

        let mut platform: BTreeSet<String> = BTreeSet::new();
        if !drop_platform {
            platform.insert("time.now".to_string());
        }
        let mut requested: BTreeSet<String> = BTreeSet::new();
        if !drop_requested {
            requested.insert("time.now".to_string());
        }
        let mut discovered: BTreeSet<String> = BTreeSet::from(["time.now".to_string()]);
        if add_undeclared_used {
            discovered.insert("chat.say".to_string());
        }

        let inputs = GateInputs {
            platform_surface: platform,
            world_requested: requested,
            discovered_used: discovered,
            discovered_used_certified: true,
            require_checked: false,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(failures) = verdict.outcome else {
            prop_assert!(false, "unknown requirement must cause GateOutcome::Refused");
            return Ok(());
        };
        let subreasons: Vec<GateSubreason> = failures.iter().map(|f| f.subreason).collect();
        prop_assert!(subreasons.contains(&GateSubreason::UnknownRequirement));
        prop_assert_eq!(subreasons.contains(&GateSubreason::NotOnPlatform), drop_platform);
        prop_assert_eq!(
            subreasons.contains(&GateSubreason::NotRequested),
            drop_requested || add_undeclared_used
        );
        prop_assert_eq!(
            subreasons.contains(&GateSubreason::DeclarationMismatch),
            add_undeclared_used
        );
        prop_assert!(verdict.diagnostic.is_some());
    }

    /// `QueryCap::issue` produces deterministic cap IDs, enforces
    /// `is_expired(now) == (now >= expires_at)`, and allows attenuation only
    /// to an equal or earlier expiry.
    #[test]
    fn query_cap_expiry_and_monotonic_attenuation(
        graph_byte in any::<u8>(),
        expires_at in 10u64..=1_000_000u64,
        requested_expiry in 0u64..=1_000_100u64,
        now in 0u64..=1_000_100u64,
    ) {
        let Some(q) = query_for_graph(graph_byte, "subj") else {
            prop_assert!(false, "valid variable must construct Query");
            return Ok(());
        };
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let cap = QueryCap::issue(graph, &q, Frontier([0u8; 32]), expires_at);

        prop_assert_eq!(cap.id(), cap.id());
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        let att = cap.attenuate(requested_expiry);
        if requested_expiry > expires_at {
            prop_assert_eq!(
                att,
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: requested_expiry,
                })
            );
        } else {
            prop_assert!(att.is_ok());
            if let Ok(narrowed) = att {
                prop_assert_eq!(narrowed.graph, cap.graph);
                prop_assert_eq!(narrowed.query_digest, cap.query_digest);
                prop_assert_eq!(narrowed.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(narrowed.expires_at, requested_expiry);
            }
        }
    }

    /// `QueryPathCap` rejects empty issuance, wraps single `QueryCap` via
    /// `from_cap`, and restricts `attenuate` to non-empty subsets with
    /// non-increasing expiry.
    #[test]
    fn query_path_cap_issue_and_subset_attenuation(
        graph_byte in any::<u8>(),
        expires_at in 100u64..=100_000u64,
        new_expiry in 0u64..=100_200u64,
        foreign_digest in prop::array::uniform32(any::<u8>()),
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        prop_assert_eq!(
            QueryPathCap::issue(graph, &[], Frontier([0u8; 32]), expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        let Some(q1) = query_for_graph(graph_byte, "s1") else {
            prop_assert!(false, "q1 must construct");
            return Ok(());
        };
        let Some(q2) = query_for_graph(graph_byte, "s2") else {
            prop_assert!(false, "q2 must construct");
            return Ok(());
        };

        let single_cap = QueryCap::issue(graph, &q1, Frontier([0u8; 32]), expires_at);
        let from_single = QueryPathCap::from_cap(&single_cap);
        prop_assert!(from_single.names(&q1));
        prop_assert_eq!(from_single.expires_at, expires_at);

        let Ok(path_cap) = QueryPathCap::issue(
            graph,
            &[q1.clone(), q2.clone()],
            Frontier([0u8; 32]),
            expires_at,
        ) else {
            prop_assert!(false, "non-empty QueryPathCap must issue");
            return Ok(());
        };
        prop_assert!(path_cap.names(&q1));
        prop_assert!(path_cap.names(&q2));

        prop_assert_eq!(
            path_cap.attenuate(&[], expires_at),
            Err(PathAttenuateError::EmptySubset)
        );

        if !path_cap.query_digests.contains(&foreign_digest) {
            prop_assert_eq!(
                path_cap.attenuate(&[foreign_digest], expires_at),
                Err(PathAttenuateError::NotInSet {
                    digest: foreign_digest,
                })
            );
        }

        let att = path_cap.attenuate(&[q1.digest()], new_expiry);
        if new_expiry > expires_at {
            prop_assert_eq!(
                att,
                Err(PathAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: new_expiry,
                })
            );
        } else {
            prop_assert!(att.is_ok());
            if let Ok(narrowed) = att {
                prop_assert!(narrowed.names(&q1));
                prop_assert_eq!(narrowed.expires_at, new_expiry);
            }
        }
    }
}
