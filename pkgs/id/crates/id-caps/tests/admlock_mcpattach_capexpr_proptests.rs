//! Property-based tests for `admission_lock`, `mcp_attach`, and `cap_expr`.
//!
//! Covers admission-lock hex decoding, verb/scope round-trips, validation limits,
//! cycle rejection, and boolean evaluation laws; MCP attachment staging/tick
//! isolation and removability policy; and `CapExpr` AST metrics, validation
//! bounds, and fail-closed evaluation semantics.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, NoLocks,
    Verb, decode_key_hex, evaluate, parse_lock_doc, scope_by_name, validate_lock,
    validate_references,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, EvalOutcome, MAX_EXPR_DEPTH, MAX_OPTIONAL_CLAUSES, OptionalClause, ShortfallNode,
    ShortfallReason, evaluate_requirements, validate_requirements_doc,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

struct PrefixResolver;
impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("https://example.invalid/{target}"),
            }
        } else if target.starts_with("err:") {
            McpResolution::Unresolved {
                reason: "lookup failed".to_owned(),
            }
        } else {
            McpResolution::NotMcp
        }
    }
}

fn encode_hex_lower(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn empty_facts(agent: [u8; 32]) -> AdmissionFacts {
    AdmissionFacts {
        agent,
        keys: BTreeSet::new(),
        roles: BTreeSet::new(),
        tags: BTreeSet::new(),
        members: BTreeSet::new(),
        scopes: None,
    }
}

proptest! {
    #[test]
    fn admission_lock_hex_verbs_and_boolean_laws(
        key in any::<[u8; 32]>(),
        b1 in any::<bool>(),
        b2 in any::<bool>(),
        bad_len in 0usize..63,
    ) {
        let lower = encode_hex_lower(&key);
        let upper = lower.to_ascii_uppercase();
        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));
        prop_assert_eq!(decode_key_hex(&lower[..bad_len]), None);

        for v in Verb::ALL {
            prop_assert_eq!(Verb::from_name(v.name()), Some(v));
        }
        for name in ["join", "chat", "input", "delegate", "history", "builder", "moderator"] {
            prop_assert!(scope_by_name(name).is_some());
        }

        let facts = empty_facts(key);
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert_eq!(evaluate(&LockExpr::Const(b1), &facts, &NoLocks).admitted, b1);
        prop_assert_eq!(
            evaluate(&LockExpr::Not(Box::new(LockExpr::Const(b1))), &facts, &NoLocks).admitted,
            !b1
        );
        prop_assert_eq!(
            evaluate(
                &LockExpr::AllOf(vec![LockExpr::Const(b1), LockExpr::Const(b2)]),
                &facts,
                &NoLocks
            ).admitted,
            b1 && b2
        );
        prop_assert_eq!(
            evaluate(
                &LockExpr::AnyOf(vec![LockExpr::Const(b1), LockExpr::Const(b2)]),
                &facts,
                &NoLocks
            ).admitted,
            b1 || b2
        );
        prop_assert!(evaluate(&LockExpr::Key(lower), &facts, &NoLocks).admitted);
    }

    #[test]
    fn admission_lock_validation_limits_and_cycle_rejection(
        domain in "[a-z0-9:_-]{1,20}",
        extra_depth in 1usize..6,
    ) {
        // Negating a presented scope or lock atom is forbidden.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert!(matches!(
            validate_lock(&neg_scope),
            Err(LockError::NegatedPresentedFact)
        ));

        // Exceeding MAX_LOCK_DEPTH fails with TooDeep.
        let mut expr = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            expr = LockExpr::AllOf(vec![expr]);
        }
        prop_assert!(matches!(validate_lock(&expr), Err(LockError::TooDeep)));

        // Direct self-cycle fails with LockError::Cycle.
        let self_ref = LockRef {
            domain,
            verb: Verb::Enter,
        };
        let cycle_expr = LockExpr::Lock(self_ref.clone());
        let mut table = BTreeMap::new();
        table.insert(self_ref.clone(), cycle_expr.clone());
        prop_assert!(matches!(
            validate_references(&self_ref, &cycle_expr, &table),
            Err(LockError::Cycle(_))
        ));

        // Oversized lock doc fails with TooLarge.
        let huge = "a".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert!(matches!(parse_lock_doc(&huge), Err(LockError::TooLarge)));
    }

    #[test]
    fn mcp_attach_policy_staging_ticks_and_detach_guards(
        origin in arb_origin(),
        removable in any::<bool>(),
        name in "[a-z0-9_-]{1,16}",
        ws in "[ \t]{0,5}",
    ) {
        let policy = RemovabilityPolicy::default().with(origin, removable);
        prop_assert_eq!(policy.removable(origin), removable);

        let mut reg = McpAttachRegistry::new(policy);
        let mcp_target = format!("mcp:{name}");
        let err_target = format!("err:{name}");
        let plain_target = format!("plain:{name}");

        let report = reg.attach(
            [ws.as_str(), mcp_target.as_str(), err_target.as_str(), plain_target.as_str()],
            origin,
            &PrefixResolver,
        );
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert_eq!(report.staged, vec![mcp_target.clone()]);
        prop_assert_eq!(report.not_mcp, vec![plain_target]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&mcp_target).is_some());
        prop_assert!(!reg.has_staged());

        // No-op tick advances tick counter with list_changed == false.
        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        // Detaching an unknown target returns NotAttached.
        prop_assert_eq!(reg.detach("mcp:nonexistent"), Err(McpDetachRefusal::NotAttached));

        // Detaching respects the origin's removability flag.
        let detach_res = reg.detach(&mcp_target);
        if removable {
            prop_assert!(detach_res.is_ok());
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&mcp_target).is_none());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
        }
    }

    #[test]
    fn cap_expr_validation_and_eval_fail_closed(
        bad_ver in 2u32..50,
        extra_depth in 1usize..5,
        extra_opt in 1usize..4,
        release_digest in "[a-f0-9]{4,16}",
    ) {
        // Bad schema version rejected.
        let bad_doc = CapRequirementsDoc {
            schema_version: bad_ver,
            required: CapExpr::AllOf(Vec::new()),
            optional: Vec::new(),
        };
        prop_assert!(matches!(
            validate_requirements_doc(&bad_doc),
            Err(CapExprParseError::UnsupportedSchemaVersion(v)) if v == bad_ver
        ));

        // Depth > MAX_EXPR_DEPTH rejected.
        let mut deep = CapExpr::atom("kv.get");
        for _ in 0..(MAX_EXPR_DEPTH + extra_depth) {
            deep = CapExpr::AllOf(vec![deep]);
        }
        prop_assert!(deep.depth() > MAX_EXPR_DEPTH);
        let deep_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: deep,
            optional: Vec::new(),
        };
        prop_assert!(matches!(
            validate_requirements_doc(&deep_doc),
            Err(CapExprParseError::DepthLimitExceeded { .. })
        ), "expected CapExprParseError");

        // Optional clauses > MAX_OPTIONAL_CLAUSES rejected.
        let too_many_opts: Vec<OptionalClause> = (0..(MAX_OPTIONAL_CLAUSES + extra_opt))
            .map(|i| OptionalClause {
                id: format!("opt-{i}"),
                expr: CapExpr::atom("kv.get"),
                degrade_note: None,
            })
            .collect();
        let opt_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: too_many_opts,
        };
        prop_assert!(matches!(
            validate_requirements_doc(&opt_doc),
            Err(CapExprParseError::TooManyOptionalClauses { .. })
        ), "expected CapExprParseError");

        // Empty AllOf succeeds; empty AnyOf and Prefer fail closed with EmptyChoice.
        let offers = CapOfferSet::from_names(["kv.get"]);
        let empty_denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &empty_denied,
            release_digest: &release_digest,
        };

        let all_empty = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: Vec::new(),
        };
        let sat = evaluate_requirements(&all_empty, &ctx);
        prop_assert!(sat.is_satisfied());
        prop_assert_eq!(sat.agreement_digest_hex().map(|h| h.len()), Some(64));

        for empty_choice in [CapExpr::AnyOf(Vec::new()), CapExpr::Prefer(Vec::new())] {
            let doc = CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: empty_choice,
                optional: Vec::new(),
            };
            let out = evaluate_requirements(&doc, &ctx);
            prop_assert!(!out.is_satisfied());
            prop_assert!(out.agreement_digest_hex().is_none());
            match out {
                EvalOutcome::Unsatisfied {
                    shortfall: ShortfallNode::Atom { reason, .. },
                } => prop_assert_eq!(reason, ShortfallReason::EmptyChoice),
                other => prop_assert!(false, "expected EmptyChoice shortfall, got {other:?}"),
            }
        }

        // User denial overrides host + client offers.
        let mut denied = BTreeSet::new();
        denied.insert("kv.get".to_owned());
        let deny_ctx = EvalContext {
            user_denied: &denied,
            ..ctx
        };
        let req_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("kv.get"),
            optional: Vec::new(),
        };
        let denied_out = evaluate_requirements(&req_doc, &deny_ctx);
        prop_assert!(!denied_out.is_satisfied());
        match denied_out {
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom { reason, .. },
            } => prop_assert_eq!(reason, ShortfallReason::DeniedByUser),
            other => prop_assert!(false, "expected DeniedByUser, got {other:?}"),
        }
    }
}
