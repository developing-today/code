//! Property-based tests for `cap_agreement`, `mcp_gateway`, and `app_level`.
//!
//! Covers session capability agreement integrity and approval-policy invariants,
//! MCP gateway alias determinism and JSON-RPC framing resilience, and `AppLevel`
//! lattice laws (`union`, `covers`, `check_declared`, `embed_levels`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};
use id_caps::cap_agreement::{
    AgreementVerificationError, ApprovalDecision, ConsentTrigger, ParamChangeDirection,
    SESSION_AGREEMENT_SCHEMA_VERSION, SessionAgreementError, SessionCapabilityAgreement,
    SilentNarrowingPolicy, compare_param, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    ParamVal, evaluate_requirements,
};
use id_caps::mcp_attach::{
    McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, alias_for,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use serde_json::Value;

struct StaticResolver;
impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::NotMcp
    }
}

struct StaticClient;
impl McpEndpointClient for StaticClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Err(McpUpstreamError::Transport(
            "unused in unit gateway".to_owned(),
        ))
    }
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
        prop::collection::btree_set(arb_input_class(), 0..=5),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(classes, outward, certified)| AppLevel {
            classes,
            outward,
            certified,
        })
}

fn satisfied_outcome(release_digest: &str) -> EvalOutcome {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("kv.get"),
        optional: Vec::new(),
    };
    let offers = CapOfferSet::from_names(["kv.get"]);
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest,
    };
    evaluate_requirements(&doc, &ctx)
}

proptest! {
    #[test]
    fn agreement_rejects_blank_identifiers(
        ws in "[ \t\n\r]{0,8}",
        which in 0u8..3,
        seq in any::<u64>(),
    ) {
        let outcome = satisfied_outcome("rel-abc");
        let (w, r, c) = match which {
            0 => (ws.as_str(), "rel-abc", "roc-world"),
            1 => ("world-1", ws.as_str(), "roc-world"),
            _ => ("world-1", "rel-abc", ws.as_str()),
        };
        let res = SessionCapabilityAgreement::from_outcome(w, r, c, &outcome, Vec::new(), None, seq);
        match res {
            Err(SessionAgreementError::EmptyField { field }) => {
                let expected = match which {
                    0 => "world_id",
                    1 => "release_digest",
                    _ => "client_platform",
                };
                prop_assert_eq!(field, expected);
            }
            other => prop_assert!(false, "expected EmptyField, got {other:?}"),
        }
    }

    #[test]
    fn agreement_canonicalizes_specializations_and_detects_tampering(
        world_id in "[a-z0-9_-]{1,16}",
        release_digest in "[a-f0-9]{4,16}",
        client_platform in "[a-z0-9_-]{1,16}",
        specs in prop::collection::vec("[a-z0-9_-]{1,10}", 0..8),
        seq in any::<u64>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255u8,
    ) {
        let outcome = satisfied_outcome(&release_digest);
        let built = SessionCapabilityAgreement::from_outcome(
            world_id,
            release_digest,
            client_platform,
            &outcome,
            specs,
            None,
            seq,
        );
        let Ok(agreement) = built else {
            prop_assert!(false, "expected valid agreement from satisfied outcome");
            return Ok(());
        };
        prop_assert_eq!(agreement.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
        prop_assert!(agreement.verify_integrity().is_ok());
        prop_assert!(agreement.matches_peer(&agreement).is_ok());
        prop_assert_eq!(agreement.agreement_hash_hex().len(), 64);

        // Active specializations must be strictly sorted and deduplicated.
        for pair in agreement.active_specializations.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Tampering with agreement_hash fails closed with DigestMismatch.
        let mut tampered = agreement.clone();
        tampered.agreement_hash[flip_idx] ^= flip_mask;
        prop_assert!(matches!(
            tampered.verify_integrity(),
            Err(AgreementVerificationError::DigestMismatch { .. })
        ), "expected AgreementVerificationError");

        // Approval policy must auto-approve equivalent valid agreements and
        // refuse tampered candidates with IntegrityInvalid.
        let policy = SilentNarrowingPolicy::default();
        let ok_decision = evaluate_approval_policy(&agreement, &agreement, None, None, None, &policy);
        prop_assert!(matches!(ok_decision, ApprovalDecision::AutoApproveEquivalent { .. }), "expected ApprovalDecision");
        prop_assert!(diff_agreements(&agreement, &agreement, None).is_equivalent());

        let bad_decision = evaluate_approval_policy(&agreement, &tampered, None, None, None, &policy);
        match bad_decision {
            ApprovalDecision::RequireExplicitConsent { triggers, .. } => {
                prop_assert!(triggers.iter().any(|t| matches!(
                    t,
                    ConsentTrigger::IntegrityInvalid { side: "candidate" }
                )), "expected ConsentTrigger");
            }
            other => prop_assert!(false, "expected RequireExplicitConsent, got {other:?}"),
        }
    }

    #[test]
    fn compare_param_upper_bound_int_antisymmetry(
        a in 1i64..1_000_000,
        b in 1i64..1_000_000,
    ) {
        let va = ParamVal::Int(a);
        let vb = ParamVal::Int(b);
        let dir_ab = compare_param("http.fetch", "max_bytes", Some(&va), Some(&vb));
        let dir_ba = compare_param("http.fetch", "max_bytes", Some(&vb), Some(&va));
        if a == b {
            prop_assert_eq!(dir_ab, ParamChangeDirection::Unchanged);
            prop_assert_eq!(dir_ba, ParamChangeDirection::Unchanged);
        } else if b < a {
            prop_assert_eq!(dir_ab, ParamChangeDirection::Narrowed);
            prop_assert_eq!(dir_ba, ParamChangeDirection::Widened);
        } else {
            prop_assert_eq!(dir_ab, ParamChangeDirection::Widened);
            prop_assert_eq!(dir_ba, ParamChangeDirection::Narrowed);
        }
    }

    #[test]
    fn mcp_gateway_alias_determinism_and_framing(
        target in "[A-Za-z0-9_:/.-]{1,40}",
        bad_json in "[^\\{\\[]?[a-zA-Z0-9_ :]{0,32}",
    ) {
        let a1 = alias_for(&target);
        let a2 = alias_for(&target);
        prop_assert_eq!(&a1, &a2);
        prop_assert!(!a1.is_empty());

        let registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let mut gw = McpGateway::new(
            registry,
            Box::new(StaticResolver),
            Box::new(StaticClient),
            false,
        );
        prop_assert_eq!(gw.snapshot().tick, 1);
        prop_assert!(gw.take_notification().is_none());

        // Malformed lines return a JSON-RPC error or None, never panicking.
        let _ = gw.handle_line(&bad_json);

        // Initialize negotiates a known protocol version.
        let init_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": PROTOCOL_VERSIONS[0] }
        });
        let resp = gw.handle_line(&init_req.to_string());
        prop_assert!(resp.is_some());
    }

    #[test]
    fn app_level_union_is_commutative_idempotent_and_associative(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
    ) {
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&b).union(&c), a.union(&b.union(&c)));
        prop_assert_eq!(integrate_levels(&a, &b), a.union(&b));

        let u = a.union(&b);
        prop_assert_eq!(u.certified, a.certified && b.certified);
        prop_assert_eq!(u.outward, a.outward || b.outward);
    }

    #[test]
    fn app_level_covers_and_check_declared_agree(
        declared_classes in prop::collection::btree_set(arb_input_class(), 0..=5),
        declared_outward in any::<bool>(),
        derived in arb_app_level(),
    ) {
        let declared = DeclaredLevel {
            classes: declared_classes,
            outward: declared_outward,
        };
        let covers = declared.as_level().covers(&derived);
        let check = check_declared(&declared, &derived);
        if covers {
            prop_assert!(check.is_ok());
        } else {
            match check {
                Err(refusal) => {
                    prop_assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
                    prop_assert_eq!(refusal.uncertified, !derived.certified);
                    prop_assert_eq!(refusal.missing_outward, derived.outward && !declared.outward);
                }
                Ok(()) => prop_assert!(false, "expected LevelRefusal when covers is false"),
            }
        }
    }

    #[test]
    fn embed_levels_and_unknown_source_fail_closed(
        host in arb_app_level(),
        slots in prop::collection::vec(arb_app_level(), 0..6),
        unknown_cap in "unknown_cap_[a-z0-9]{1,16}",
    ) {
        let embedded = embed_levels(host.clone(), slots.clone());
        prop_assert_eq!(embedded.rank_vector().len(), slots.len() + 1);
        let expected_cert = host.certified && slots.iter().all(|s| s.certified);
        prop_assert_eq!(embedded.all_certified(), expected_cert);
        prop_assert_eq!(source_of(&unknown_cap), CapSource::Unknown);
        prop_assert!(source_of(&unknown_cap).input_class().is_none());
    }
}
