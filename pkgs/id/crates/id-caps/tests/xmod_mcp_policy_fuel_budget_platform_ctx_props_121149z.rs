//! Cross-module property-based invariant tests for `mcp_policy`,
//! `fuel_budget`, and `platform_context`.
//!
//! Run 101 (`121149z`) additive test suite covering explicit platform context
//! ceiling attenuation, metered fuel budget reserve/settle/split conservation,
//! and MCP host-side policy enforcement, audit chains, and rate limits.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ContractVersion;
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditError, AuditOutcome, CapabilityCeiling, CeilingLeg, PolicyOutcome, PolicyRefusal,
    PolicySession, Quota, RateLimit, RefusalKind, RoleGrant, verify_audit_chain,
};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;
use serde_json::json;

fn make_root_grant(
    grant_id: &str,
    payer: &str,
    executor: Option<String>,
    effects: BTreeSet<String>,
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor,
        effect_classes: effects,
        expires_at_ms,
        revoked: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn make_quote(
    quote_id: &str,
    executor: &str,
    payer: &str,
    effects: BTreeSet<String>,
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "sha256:app-v1".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: effects,
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

fn make_role_grant(
    agent_key: [u8; 32],
    world: &str,
    tools: BTreeSet<String>,
    budget: Quota,
    rate_limits: Vec<RateLimit>,
) -> RoleGrant {
    RoleGrant {
        agent_key,
        agent_label: "archivist".to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: "grant-ref-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools,
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::from(["scorekeeper".to_owned()]),
        },
        role: "archivist".to_owned(),
        quota_class: QuotaClass {
            budget,
            replenishment: None,
        },
        rate_limits,
    }
}

proptest! {
    #[test]
    fn prop_platform_context_grant_narrow_require_and_no_widening(
        platform in "[a-z][a-z0-9_-]{1,12}",
        major in 1u32..10u32,
        minor in 0u32..10u32,
        grant_mask in 0u8..16u8,
        narrow_mask in 0u8..16u8,
    ) {
        const CAPS: [&str; 4] = ["cap.a", "cap.b", "cap.c", "cap.d"];
        let target = PlatformTarget::new(platform, ContractVersion { major, minor });
        let mut table = CeilingTable::new();
        table.set(target.clone(), CAPS);

        let granted_set: BTreeSet<String> = CAPS
            .iter()
            .enumerate()
            .filter(|(idx, _)| (grant_mask & (1u8 << idx)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();

        let Ok(ctx) = PlatformContext::grant(&table, target.clone(), granted_set.clone()) else {
            return Err(TestCaseError::fail("subset of ceiling must grant"));
        };
        prop_assert_eq!(ctx.target(), &target);
        prop_assert_eq!(ctx.granted(), &granted_set);

        for cap in CAPS {
            if granted_set.contains(cap) {
                prop_assert_eq!(ctx.require(cap), Ok(()));
            } else {
                prop_assert_eq!(
                    ctx.require(cap),
                    Err(ContextError::NotGranted(cap.to_owned()))
                );
            }
        }

        let narrow_subset: BTreeSet<String> = CAPS
            .iter()
            .enumerate()
            .filter(|(idx, _)| ((grant_mask & narrow_mask) & (1u8 << idx)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();
        let Ok(narrowed) = ctx.narrow(narrow_subset.clone()) else {
            return Err(TestCaseError::fail("subset narrowing must succeed"));
        };
        prop_assert_eq!(narrowed.target(), &target);
        prop_assert_eq!(narrowed.granted(), &narrow_subset);

        prop_assert_eq!(
            ctx.narrow(["cap.outside"]),
            Err(ContextError::Widening("cap.outside".to_owned()))
        );
        prop_assert!(matches!(
            PlatformContext::grant(&table, target, ["cap.outside"]),
            Err(ContextError::Ceiling(ref v)) if v.len() == 1
        ));
    }

    #[test]
    fn prop_platform_context_check_library_reports_unknown_targets_and_above_ceiling(
        ceil_mask in 0u8..16u8,
        req_mask in 0u8..16u8,
        include_unknown in any::<bool>(),
    ) {
        const CAPS: [&str; 4] = ["cap.a", "cap.b", "cap.c", "cap.d"];
        let known = PlatformTarget::new("roc-web", ContractVersion { major: 1, minor: 0 });
        let unknown = PlatformTarget::new("roc-unknown", ContractVersion { major: 2, minor: 0 });

        let ceiling: BTreeSet<String> = CAPS
            .iter()
            .enumerate()
            .filter(|(idx, _)| (ceil_mask & (1u8 << idx)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();
        let requires: BTreeSet<String> = CAPS
            .iter()
            .enumerate()
            .filter(|(idx, _)| (req_mask & (1u8 << idx)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();

        let mut table = CeilingTable::new();
        table.set(known.clone(), ceiling.clone());

        let mut targets = vec![known.clone()];
        if include_unknown {
            targets.push(unknown.clone());
        }
        let manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: requires.clone(),
            targets,
        };
        let violations = check_library(&manifest, &table);
        let expected_above = requires.difference(&ceiling).count();
        let expected_total = expected_above + usize::from(include_unknown);
        prop_assert_eq!(violations.len(), expected_total);

        if include_unknown {
            prop_assert!(violations.contains(&CeilingViolation::UnknownTarget(unknown)));
        }
        for cap in requires.difference(&ceiling) {
            prop_assert!(
                violations.contains(&CeilingViolation::AboveCeiling {
                    target: known.clone(),
                    capability: cap.clone(),
                }),
                "expected AboveCeiling violation"
            );
        }
    }

    #[test]
    fn prop_fuel_budget_reserve_settle_conservation_and_idempotency(
        extra in 0u64..10_000u64,
        max_guest in 0u64..10_000u64,
        max_host in 0u64..10_000u64,
        used_guest_raw in 0u64..10_000u64,
        used_host_raw in 0u64..10_000u64,
        now_ms in 1u64..100_000u64,
    ) {
        let reserve_total = max_guest + max_host;
        let initial = reserve_total + extra;
        let used_guest = if max_guest == 0 { 0 } else { used_guest_raw % (max_guest + 1) };
        let used_host = if max_host == 0 { 0 } else { used_host_raw % (max_host + 1) };

        let effects = BTreeSet::from(["http".to_owned()]);
        let mut ledger = FuelLedger::new();
        let grant = make_root_grant("g1", "payer-a", None, effects.clone(), now_ms + 1_000);
        prop_assert_eq!(ledger.issue(grant, initial), Ok(()));

        let quote = make_quote(
            "q1",
            "exec-1",
            "payer-a",
            effects,
            max_guest,
            max_host,
            max_guest / 2,
            now_ms + 500,
        );
        prop_assert_eq!(ledger.reserve("inv-1", "g1", &quote, now_ms), Ok(()));
        prop_assert_eq!(ledger.reserve("inv-1", "g1", &quote, now_ms), Ok(()));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        let mut alt_quote = quote.clone();
        alt_quote.quote_id = "q-different".to_owned();
        prop_assert_eq!(
            ledger.reserve("inv-1", "g1", &alt_quote, now_ms),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );

        let measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: vec!["r1".to_owned()],
        };
        let Ok(receipt) = ledger.settle("inv-1", &measurement) else {
            return Err(TestCaseError::fail("valid settlement must succeed"));
        };
        prop_assert_eq!(receipt.reserved_total(), u128::from(reserve_total));
        prop_assert_eq!(receipt.debited_total(), u128::from(used_guest + used_host));
        prop_assert_eq!(
            receipt.reserved_total(),
            receipt.debited_total() + u128::from(receipt.released)
        );
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));

        let Some(bal) = ledger.balance("g1") else {
            return Err(TestCaseError::fail("grant g1 must exist"));
        };
        prop_assert_eq!(bal.total(), u128::from(initial));
        prop_assert_eq!(bal.reserved, 0);
        prop_assert_eq!(bal.consumed, used_guest + used_host);
        prop_assert_eq!(ledger.settled_count(), 1);

        let mut conflict_meas = measurement;
        conflict_meas.effect_receipts.push("extra".to_owned());
        prop_assert_eq!(
            ledger.settle("inv-1", &conflict_meas),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );
    }

    #[test]
    fn prop_fuel_budget_trapped_and_not_started_settlement_rules(
        max_guest in 1u64..5_000u64,
        max_host in 1u64..5_000u64,
        trap_raw in 0u64..5_000u64,
        host_raw in 0u64..5_000u64,
        ignored_guest in 0u64..50_000u64,
    ) {
        let trap_charge = trap_raw % (max_guest + 1);
        let used_host = host_raw % (max_host + 1);
        let initial = (max_guest + max_host) * 2;
        let effects = BTreeSet::from(["kv".to_owned()]);

        let mut ledger = FuelLedger::new();
        prop_assert_eq!(
            ledger.issue(make_root_grant("g1", "p", None, effects.clone(), 10_000), initial),
            Ok(())
        );
        let quote = make_quote("q1", "e1", "p", effects, max_guest, max_host, trap_charge, 5_000);

        prop_assert_eq!(ledger.reserve("inv-trap", "g1", &quote, 100), Ok(()));
        let over = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + 1,
            host_units: 0,
            effect_receipts: vec![],
        };
        prop_assert_eq!(ledger.settle("inv-trap", &over), Err(BudgetRefusal::OverReserve));
        prop_assert!(ledger.has_open_reservation("inv-trap"));

        let trapped = Measurement {
            outcome: ExecutionOutcome::Trapped,
            guest_units: ignored_guest,
            host_units: used_host,
            effect_receipts: vec![],
        };
        let Ok(r_trap) = ledger.settle("inv-trap", &trapped) else {
            return Err(TestCaseError::fail("trapped settlement must succeed"));
        };
        prop_assert_eq!(r_trap.debited_guest, trap_charge);
        prop_assert_eq!(r_trap.debited_host, used_host);

        prop_assert_eq!(ledger.reserve("inv-ns", "g1", &quote, 100), Ok(()));
        let not_started = Measurement {
            outcome: ExecutionOutcome::NotStarted,
            guest_units: max_guest,
            host_units: max_host,
            effect_receipts: vec![],
        };
        let Ok(r_ns) = ledger.settle("inv-ns", &not_started) else {
            return Err(TestCaseError::fail("not_started settlement must succeed"));
        };
        prop_assert_eq!(r_ns.debited_guest, 0);
        prop_assert_eq!(r_ns.debited_host, 0);
        prop_assert_eq!(r_ns.released, max_guest + max_host);

        let Some(bal) = ledger.balance("g1") else {
            return Err(TestCaseError::fail("grant g1 must exist"));
        };
        prop_assert_eq!(bal.total(), u128::from(initial));
    }

    #[test]
    fn prop_fuel_budget_split_attenuation_and_ancestor_revocation(
        initial in 10u64..10_000u64,
        split_raw in 0u64..10_000u64,
        parent_exp in 500u64..10_000u64,
    ) {
        let split_amt = split_raw % (initial + 1);
        let parent_effects = BTreeSet::from(["http".to_owned(), "kv".to_owned()]);
        let child_effects = BTreeSet::from(["kv".to_owned()]);

        let mut ledger = FuelLedger::new();
        prop_assert_eq!(
            ledger.issue(
                make_root_grant("parent", "payer", Some("exec-1".to_owned()), parent_effects, parent_exp),
                initial,
            ),
            Ok(())
        );

        let widening_child = BudgetGrant {
            grant_id: "child-wide".to_owned(),
            parent: Some("parent".to_owned()),
            payer: "payer".to_owned(),
            executor: None,
            effect_classes: child_effects.clone(),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(widening_child, split_amt, 100),
            Err(BudgetRefusal::Widening)
        );

        let bad_effect_child = BudgetGrant {
            grant_id: "child-eff".to_owned(),
            parent: Some("parent".to_owned()),
            payer: "payer".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["forbidden".to_owned()]),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(bad_effect_child, split_amt, 100),
            Err(BudgetRefusal::EffectNotAllowed("forbidden".to_owned()))
        );

        let valid_child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("parent".to_owned()),
            payer: "payer".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: child_effects.clone(),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(valid_child, split_amt, 100), Ok(()));
        let Some(p_bal) = ledger.balance("parent") else {
            return Err(TestCaseError::fail("parent must exist"));
        };
        let Some(c_bal) = ledger.balance("child") else {
            return Err(TestCaseError::fail("child must exist"));
        };
        prop_assert_eq!(p_bal.total() + c_bal.total(), u128::from(initial));

        prop_assert_eq!(ledger.revoke("parent"), Ok(()));
        let quote = make_quote("q1", "exec-1", "payer", child_effects, 0, 0, 0, parent_exp);
        prop_assert_eq!(
            ledger.reserve("inv-rev", "child", &quote, 100),
            Err(BudgetRefusal::Revoked("parent".to_owned()))
        );
    }

    #[test]
    fn prop_fuel_budget_invalid_quote_and_expiry_refusals_leave_state_unchanged(
        max_guest in 0u64..1_000u64,
        extra_trap in 1u64..1_000u64,
        exp_ms in 1u64..10_000u64,
    ) {
        let effects = BTreeSet::from(["kv".to_owned()]);
        let mut ledger = FuelLedger::new();
        prop_assert_eq!(
            ledger.issue(make_root_grant("g1", "p", None, effects.clone(), exp_ms + 100), 5_000),
            Ok(())
        );
        let before = ledger.balance("g1");

        let bad_trap = make_quote(
            "q-trap",
            "e1",
            "p",
            effects.clone(),
            max_guest,
            0,
            max_guest + extra_trap,
            exp_ms + 50,
        );
        prop_assert_eq!(
            ledger.reserve("inv-1", "g1", &bad_trap, 0),
            Err(BudgetRefusal::InvalidQuote)
        );

        let overflow_quote = make_quote("q-ovf", "e1", "p", effects.clone(), u64::MAX, 1, 0, exp_ms + 50);
        prop_assert_eq!(
            ledger.reserve("inv-2", "g1", &overflow_quote, 0),
            Err(BudgetRefusal::InvalidQuote)
        );

        let expired_quote = make_quote("q-exp", "e1", "p", effects, 1, 1, 0, exp_ms);
        prop_assert_eq!(
            ledger.reserve("inv-3", "g1", &expired_quote, exp_ms),
            Err(BudgetRefusal::Expired)
        );

        prop_assert_eq!(ledger.balance("g1"), before);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }

    #[test]
    fn prop_mcp_policy_ceiling_leg_display_from_detail_roundtrip(
        variant in 0u8..6u8,
        ident in "[a-z][a-z0-9._-]{0,18}",
    ) {
        let leg = match variant {
            0 => CeilingLeg::Tool(ident),
            1 => CeilingLeg::World(ident),
            2 => CeilingLeg::ObjectClass(ident),
            3 => CeilingLeg::ClassNotEstablished,
            4 => CeilingLeg::Program(ident),
            _ => CeilingLeg::NoProgram,
        };
        let rendered = format!("{leg}");
        prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
    }

    #[test]
    fn prop_mcp_policy_audit_chain_integrity_and_tamper_detection(
        host_seed in any::<[u8; 32]>(),
        agent_key in any::<[u8; 32]>(),
        tamper_idx in 0usize..4usize,
    ) {
        let host_key = SigningKey::from_bytes(&host_seed);
        let tools = BTreeSet::from(["world.join".to_owned(), "chat.post".to_owned()]);
        let budget = Quota {
            frames: 10,
            tool_calls: 10,
            program_invocations: 2,
        };
        let grant = make_role_grant(agent_key, "arena", tools, budget, vec![]);
        let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let mut session = PolicySession::new(grant, bridge, host_key, 1_000);

        prop_assert!(
            matches!(
                session.act("world.join", &json!({"capability": "cap-1"}), 1_000),
                PolicyOutcome::Executed(ToolAction::SendFrame(_))
            ),
            "expected Executed SendFrame"
        );
        prop_assert!(
            matches!(
                session.act("chat.post", &json!({"text": "hi"}), 1_001),
                PolicyOutcome::Executed(ToolAction::SendFrame(_))
            ),
            "expected Executed SendFrame"
        );
        prop_assert!(
            matches!(
                session.act("screen.read", &json!({}), 1_002),
                PolicyOutcome::Refused(PolicyRefusal { kind: RefusalKind::Ceiling, .. })
            ),
            "expected Refused Ceiling"
        );
        prop_assert!(
            matches!(
                session.act("world.leave", &json!({}), 1_003),
                PolicyOutcome::Executed(ToolAction::Close)
            ),
            "expected Executed Close"
        );

        prop_assert_eq!(session.verify_audit(), Ok(()));
        prop_assert_eq!(session.audit_events().len(), 4);
        let summary = session.owner_summary(1_003);
        prop_assert_eq!(summary.actions, 4);
        prop_assert_eq!(summary.executed + summary.refusals, summary.actions);

        let vk = session.host_verifying_key();
        let mut bad_sig = session.audit_events().to_vec();
        bad_sig[tamper_idx].signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_audit_chain(&bad_sig, &vk),
            Err(AuditError::BadSignature { seq: tamper_idx as u64 })
        );

        let mut bad_hash = session.audit_events().to_vec();
        bad_hash[tamper_idx].hash[0] ^= 0x01;
        prop_assert_eq!(
            verify_audit_chain(&bad_hash, &vk),
            Err(AuditError::HashMismatch { seq: tamper_idx as u64 })
        );

        let mut bad_link = session.audit_events().to_vec();
        bad_link[tamper_idx].prev_hash[0] ^= 0x01;
        prop_assert_eq!(
            verify_audit_chain(&bad_link, &vk),
            Err(AuditError::BrokenLink { seq: tamper_idx as u64 })
        );
    }

    #[test]
    fn prop_mcp_policy_stale_input_and_rate_limit_enforcement(
        rev in 1u64..1000u64,
        max_calls in 1u64..=4u64,
        window_secs in 1u64..=60u64,
    ) {
        let host_key = SigningKey::from_bytes(&[9u8; 32]);
        let tools = BTreeSet::from(["world.join".to_owned(), "chat.post".to_owned()]);
        let budget = Quota {
            frames: 50,
            tool_calls: 50,
            program_invocations: 5,
        };
        let limits = vec![RateLimit {
            tool: "chat.post".to_owned(),
            max_calls,
            window_secs,
        }];
        let grant = make_role_grant([4u8; 32], "arena", tools, budget, limits);
        let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let mut session = PolicySession::new(grant, bridge, host_key, 1_000);

        prop_assert!(
            matches!(
                session.act("world.join", &json!({"capability": "cap-1"}), 1_000),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed"
        );
        session.observe_frame(&json!({
            "type": "view",
            "view_revision": rev,
            "data": "board",
        }));

        let stale = rev + 1;
        prop_assert!(
            matches!(
                session.act("chat.post", &json!({"text": "stale", "screen_revision": stale}), 1_000),
                PolicyOutcome::Refused(PolicyRefusal { kind: RefusalKind::StaleInput, .. })
            ),
            "expected Refused StaleInput"
        );
        if let Some(last) = session.audit_events().last() {
            prop_assert_eq!(last.quota_charged, Quota::zero());
            prop_assert_eq!(
                &last.outcome,
                &AuditOutcome::RefusedStaleInput { token: stale, current: rev }
            );
        } else {
            return Err(TestCaseError::fail("audit event must be recorded"));
        }

        for _ in 0..max_calls {
            prop_assert!(
                matches!(
                    session.act("chat.post", &json!({"text": "ok", "screen_revision": rev}), 1_000),
                    PolicyOutcome::Executed(_)
                ),
                "expected Executed"
            );
        }
        prop_assert!(
            matches!(
                session.act("chat.post", &json!({"text": "blocked", "screen_revision": rev}), 1_000),
                PolicyOutcome::Refused(PolicyRefusal { kind: RefusalKind::RateLimited, .. })
            ),
            "expected Refused RateLimited"
        );
        prop_assert!(
            matches!(
                session.act("chat.post", &json!({"text": "after-window", "screen_revision": rev}), 1_000 + window_secs),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed"
        );
    }

    #[test]
    fn prop_mcp_policy_world_leave_always_allowed_and_ceiling_refresh_guards_world(
        world in "[a-z][a-z0-9_-]{1,12}",
        other_world in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(world != other_world);
        let host_key = SigningKey::from_bytes(&[11u8; 32]);
        let tools = BTreeSet::from(["world.join".to_owned()]);
        let budget = Quota {
            frames: 1,
            tool_calls: 1,
            program_invocations: 0,
        };
        let grant = make_role_grant([5u8; 32], &world, tools, budget, vec![]);
        let Ok(bridge) = BridgeSession::start(&v1_tool_definitions()) else {
            return Err(TestCaseError::fail("BridgeSession::start must succeed"));
        };
        let mut session = PolicySession::new(grant, bridge, host_key, 2_000);

        prop_assert!(
            matches!(
                session.act("world.join", &json!({"capability": "cap"}), 2_000),
                PolicyOutcome::Executed(_)
            ),
            "expected Executed"
        );

        let bad_ceiling = CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from([other_world]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        let prev_ceiling = session.grant().ceiling.clone();
        prop_assert!(
            matches!(
                session.refresh_ceiling(bad_ceiling),
                Err(PolicyRefusal { kind: RefusalKind::Ceiling, .. })
            ),
            "expected Err Ceiling refusal"
        );
        prop_assert_eq!(&session.grant().ceiling, &prev_ceiling);

        let good_ceiling = CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "screen.read".to_owned()]),
            worlds: BTreeSet::from([world]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        prop_assert_eq!(session.refresh_ceiling(good_ceiling.clone()), Ok(()));
        prop_assert_eq!(&session.grant().ceiling, &good_ceiling);

        prop_assert_eq!(
            session.act("world.leave", &json!({}), 2_001),
            PolicyOutcome::Executed(ToolAction::Close)
        );
        if let Some(last) = session.audit_events().last() {
            prop_assert_eq!(last.quota_charged, Quota::zero());
            prop_assert_eq!(&last.outcome, &AuditOutcome::Executed);
        } else {
            return Err(TestCaseError::fail("world.leave must be audited"));
        }
        prop_assert_eq!(session.verify_audit(), Ok(()));
    }
}
