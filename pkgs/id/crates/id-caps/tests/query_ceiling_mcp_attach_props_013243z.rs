//! Property-based tests for `query_ceiling` and `mcp_attach` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T01:32:43Z / 2026-12-27T19:32:43-06:00
//! - Seed: Gemini|2026-12-28T01:32:43Z|2026-12-27T19:32:43-06:00
//! - Refs #4403, Refs #25105

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct PrefixResolver {
    endpoint_prefix: String,
}

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp-") {
            McpResolution::Mcp {
                endpoint: format!("{}/{target}", self.endpoint_prefix),
            }
        } else if target.starts_with("plain-") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

fn make_query(graph_byte: u8, var_name: &str) -> Result<Query, TestCaseError> {
    let var = Variable::new(var_name)
        .map_err(|e| TestCaseError::fail(format!("Variable::new({var_name}) failed: {e}")))?;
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

fn frontier_at(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn query_ceiling_monotone_attenuation_and_ttl_laws(
        graph_byte in any::<u8>(),
        head_seq in 5u64..=10_000u64,
        lower_delta in 0u64..=5u64,
        raise_delta in 1u64..=100u64,
        expires_at in 10u64..=1_000_000u64,
        narrow_ttl in 0u64..=10u64,
        widen_ttl in 1u64..=100u64,
    ) {
        let graph = LogicalGraphId::new([graph_byte; 32]);
        let q1 = make_query(graph_byte, "s1")?;
        let q2 = make_query(graph_byte, "s2")?;
        let ceil = frontier_at("feed", head_seq);

        let cap = CeilingQueryCap::issue(graph, &q1, ceil.clone(), expires_at);
        prop_assert!(cap.matches_query(&q1));
        prop_assert!(!cap.matches_query(&q2));
        prop_assert!(!cap.is_expired(expires_at - 1));
        prop_assert!(cap.is_expired(expires_at));
        prop_assert_eq!(cap.remaining_ttl_secs(expires_at - 1), 1);
        prop_assert_eq!(cap.remaining_ttl_secs(expires_at), 0);

        let lower_f = frontier_at("feed", head_seq - lower_delta);
        let higher_f = frontier_at("feed", head_seq + raise_delta);
        let other_f = frontier_at("other", head_seq);
        prop_assert!(cap.admits(&lower_f));
        prop_assert!(cap.admits(&ceil));
        prop_assert!(!cap.admits(&higher_f));
        prop_assert!(!cap.admits(&other_f));

        let narrower_exp = expires_at.saturating_sub(narrow_ttl);
        let att = cap
            .attenuate(narrower_exp, lower_f.clone())
            .map_err(|e| TestCaseError::fail(format!("attenuate failed: {e:?}")))?;
        prop_assert_eq!(att.expires_at, narrower_exp);
        prop_assert!(att.admits(&lower_f));

        prop_assert_eq!(
            cap.attenuate(expires_at + widen_ttl, lower_f),
            Err(CeilingAttenuateError::LaterExpiry {
                cap_expires_at: expires_at,
                requested: expires_at + widen_ttl,
            })
        );
        prop_assert_eq!(
            cap.attenuate(narrower_exp, higher_f),
            Err(CeilingAttenuateError::RaisedCeiling)
        );
        prop_assert_eq!(
            cap.attenuate(narrower_exp, other_f),
            Err(CeilingAttenuateError::IncomparableCeiling)
        );
    }

    #[test]
    fn mcp_attach_staging_tick_commit_and_removability_policy(
        suffix in "[a-z0-9]{1,10}",
        config_removable in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(AttachOrigin::Config, config_removable);
        prop_assert_eq!(policy.removable(AttachOrigin::Config), config_removable);
        prop_assert!(policy.removable(AttachOrigin::AdminRuntime));

        let resolver = PrefixResolver {
            endpoint_prefix: "mcp://local".to_owned(),
        };
        let mut reg = McpAttachRegistry::new(policy);

        let mcp_target = format!("mcp-{suffix}");
        let plain_target = format!("plain-{suffix}");
        let missing_target = format!("unknown-{suffix}");

        let report = reg.attach(
            [
                mcp_target.as_str(),
                mcp_target.as_str(),
                plain_target.as_str(),
                missing_target.as_str(),
                "   ",
            ],
            AttachOrigin::Config,
            &resolver,
        );
        prop_assert_eq!(report.staged, vec![mcp_target.clone()]);
        prop_assert_eq!(report.already_attached, vec![mcp_target.clone()]);
        prop_assert_eq!(report.not_mcp, vec![plain_target]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert_eq!(report.invalid.len(), 1);

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&mcp_target).is_some());

        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        let detach_res = reg.detach(&mcp_target);
        if config_removable {
            prop_assert_eq!(detach_res, Ok(()));
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&mcp_target).is_none());
            prop_assert_eq!(reg.detach(&mcp_target), Err(McpDetachRefusal::NotAttached));
        } else {
            prop_assert_eq!(
                detach_res,
                Err(McpDetachRefusal::NotRemovable {
                    origin: AttachOrigin::Config,
                })
            );
        }
    }
}
