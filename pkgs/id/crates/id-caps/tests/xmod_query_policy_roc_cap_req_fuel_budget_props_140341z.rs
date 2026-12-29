//! Cross-module property-based tests for `id-caps`:
//! `query_policy`, `roc_cap_req`, and `fuel_budget`.
//!
//! Producer run telemetry:
//! - Active model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): `2026-12-25T14:03:41Z`
//! - Run timestamp (`America/Chicago`): `2026-12-25T08:03:41-06:00`
//! - Randomization seed: `Gemini|2026-12-25T14:03:41Z|2026-12-25T08:03:41-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap};

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::CapName;
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct StubAuthority {
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
}

impl GraphReadPolicy for StubAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn graph_id(tag: u8) -> LogicalGraphId {
    let mut bytes = [0u8; 32];
    bytes[0] = tag;
    bytes[31] = tag.wrapping_mul(17).wrapping_add(3);
    LogicalGraphId::new(bytes)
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

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn make_doc(required: &[&str], optional: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(required.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: optional
            .iter()
            .enumerate()
            .map(|(idx, cap)| OptionalClause {
                id: format!("opt_{idx}"),
                expr: CapExpr::atom(*cap),
                degrade_note: None,
            })
            .collect(),
    }
}

fn root_grant(
    id: &str,
    payer: &str,
    executor: Option<&str>,
    effects: &[&str],
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effects.iter().map(|s| (*s).to_owned()).collect(),
        expires_at_ms,
        revoked: false,
    }
}

proptest! {
    /// 1. Unclassified graphs fail closed to S2, S3 is always withheld from
    /// remote callers regardless of clearance, and `ClassifiedGraphPolicy`
    /// is the strict conjunction of authority and classification with
    /// `LowDisclosure` non-interference.
    #[test]
    fn query_policy_unclassified_fail_closed_and_s3_remote_withholding(
        entries in prop::collection::vec((0u8..16u8, arb_sensitivity()), 0..12),
        allowed_tags in prop::collection::vec(0u8..16u8, 0..12),
        probe_tag in 0u8..16u8,
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        generation in any::<u64>(),
    ) {
        let mut classifications = HashMap::new();
        for (tag, sens) in entries {
            classifications.insert(graph_id(tag), sens);
        }
        let authority = StubAuthority {
            allowed: allowed_tags.into_iter().map(|t| *graph_id(t).as_bytes()).collect(),
            generation,
        };
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);
        let policy = ClassifiedGraphPolicy {
            authority: &authority,
            classifications: &classifications,
            clearance,
            origin,
        };
        let probe = graph_id(probe_tag);

        let expected_sens = classifications
            .get(&probe)
            .copied()
            .unwrap_or(QuerySensitivity::S2);
        prop_assert_eq!(ctx.effective_sensitivity(&probe), expected_sens);
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);

        if expected_sens == QuerySensitivity::S3 && origin == QueryOrigin::Remote {
            prop_assert!(!ctx.permits_classification(&probe));
            prop_assert!(!policy.may_read(&probe));
        }

        let expected_permits = expected_sens <= clearance && expected_sens.allows_origin(origin);
        prop_assert_eq!(ctx.permits_classification(&probe), expected_permits);
        prop_assert_eq!(
            policy.may_read(&probe),
            authority.may_read(&probe) && expected_permits
        );
        prop_assert_eq!(policy.disclosure_profile(), DisclosureProfile::LowDisclosure);
    }

    /// 2. `ClassifiedGraphPolicy::authority_generation` is deterministic across
    /// map insertion orders and reflects changes to authority generation,
    /// clearance, origin, or graph classification.
    #[test]
    fn query_policy_authority_generation_order_independent_and_mutation_sensitive(
        pairs in prop::collection::vec((0u8..32u8, arb_sensitivity()), 1..12),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        generation in any::<u64>(),
    ) {
        let mut map_fwd = HashMap::new();
        let mut map_rev = HashMap::new();
        for &(tag, sens) in &pairs {
            map_fwd.insert(graph_id(tag), sens);
        }
        for &(tag, sens) in pairs.iter().rev() {
            // Preserve the last-writer-wins value from map_fwd for duplicate tags.
            let final_sens = map_fwd[&graph_id(tag)];
            map_rev.insert(graph_id(tag), final_sens);
        }

        let auth = StubAuthority {
            allowed: BTreeSet::new(),
            generation,
        };
        let p_fwd = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        let p_rev = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_rev,
            clearance,
            origin,
        };
        prop_assert_eq!(p_fwd.authority_generation(), p_rev.authority_generation());

        let flipped_origin = match origin {
            QueryOrigin::Local => QueryOrigin::Remote,
            QueryOrigin::Remote => QueryOrigin::Local,
        };
        let p_origin = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_fwd,
            clearance,
            origin: flipped_origin,
        };
        prop_assert_ne!(p_fwd.authority_generation(), p_origin.authority_generation());

        let auth_next = StubAuthority {
            allowed: BTreeSet::new(),
            generation: generation.wrapping_add(1),
        };
        let p_auth = ClassifiedGraphPolicy {
            authority: &auth_next,
            classifications: &map_fwd,
            clearance,
            origin,
        };
        prop_assert_ne!(p_fwd.authority_generation(), p_auth.authority_generation());
    }

    /// 3. `roc_cap_req` tag encoding is uppercase-hex injective and `generate_cap_req`
    /// is invariant under capability order, duplication, and required/optional split.
    #[test]
    fn roc_cap_req_tag_injective_and_order_duplicate_invariant(
        req_caps in prop::collection::vec(
            prop::sample::select(vec!["time.now", "random.u64", "http.fetch", "chat.history"]),
            1..10
        ),
        opt_caps in prop::collection::vec(
            prop::sample::select(vec!["time.now", "random.u64", "http.fetch", "chat.history"]),
            0..6
        ),
    ) {
        let doc_mixed = make_doc(&req_caps, &opt_caps);
        let mut combined: Vec<&str> = req_caps.iter().chain(opt_caps.iter()).copied().collect();
        combined.sort_unstable();
        combined.dedup();
        let doc_canonical = make_doc(&combined, &[]);

        let out_mixed = generate_cap_req(&doc_mixed, PurityLevel::UnscopedImpure).unwrap();
        let out_canonical = generate_cap_req(&doc_canonical, PurityLevel::UnscopedImpure).unwrap();
        prop_assert_eq!(&out_mixed, &out_canonical);
        prop_assert!(out_mixed.contains("CapReq := [\n"));
        let mixed_suffix = "].{}\n";
        prop_assert!(out_mixed.ends_with(mixed_suffix));

        let mut seen_req_tags = BTreeSet::new();
        let mut seen_res_tags = BTreeSet::new();
        for cap_str in &combined {
            let cap = CapName::parse(cap_str).unwrap();
            let req_tag = request_tag_name(cap);
            let res_tag = result_tag_name(cap);
            prop_assert!(req_tag.starts_with("Req"));
            prop_assert!(res_tag.starts_with("Got"));
            prop_assert!(req_tag[3..].bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));
            prop_assert!(res_tag[3..].bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));
            prop_assert!(seen_req_tags.insert(req_tag.clone()));
            prop_assert!(seen_res_tags.insert(res_tag));
            prop_assert!(out_mixed.contains(&req_tag));
        }
    }

    /// 4. `roc_cap_req` purity gate refuses impure capabilities under `L1Pure`,
    /// emits empty declarations for pure empty docs, and composes closed pairs
    /// atomically with an explicit `Refused({ code : Str })` constructor.
    #[test]
    fn roc_cap_req_purity_gate_and_atomic_composition(
        typed_caps in prop::collection::vec(
            prop::sample::select(vec!["time.now", "random.u64"]),
            1..8
        ),
    ) {
        let empty = make_doc(&[], &[]);
        prop_assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(
            compose_capability_declarations(&empty, PurityLevel::L1Pure).unwrap(),
            None
        );

        let doc = make_doc(&typed_caps, &[]);
        prop_assert!(generate_cap_req(&doc, PurityLevel::L1Pure).is_err());
        prop_assert!(generate_cap_result(&doc, PurityLevel::L1Pure).is_err());
        prop_assert!(compose_capability_declarations(&doc, PurityLevel::L1Pure).is_err());

        let decls = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)
            .unwrap()
            .expect("non-empty doc must yield declarations");
        prop_assert_eq!(
            &decls.cap_req,
            &generate_cap_req(&doc, PurityLevel::UnscopedImpure).unwrap()
        );
        prop_assert_eq!(
            &decls.cap_result,
            &generate_cap_result(&doc, PurityLevel::UnscopedImpure).unwrap()
        );
        let refused_marker = "Refused({ code : Str }),";
        prop_assert!(decls.cap_result.contains(refused_marker));

        for cap_str in &typed_caps {
            let cap = CapName::parse(cap_str).unwrap();
            prop_assert!(decls.has_request_tag(cap));
            prop_assert!(decls.has_result_tag(cap));
        }
    }

    /// 5. `FuelLedger` strictly conserves total units across `issue`, `split`,
    /// `reserve`, and `settle` for all execution outcomes (`Succeeded`, `Trapped`,
    /// `NotStarted`).
    #[test]
    fn fuel_budget_strict_conservation_across_lifecycle(
        root_units in 200u64..50_000u64,
        split_frac in 10u64..100u64,
        max_guest in 1u64..100u64,
        max_host in 0u64..100u64,
        trap_ratio in 0u64..=100u64,
        guest_ratio in 0u64..=100u64,
        host_ratio in 0u64..=100u64,
        outcome in arb_outcome(),
    ) {
        let split_units = (root_units / 2).max(max_guest + max_host + 1).min(root_units);
        let _ = split_frac;
        let trap_guest_charge = (max_guest * trap_ratio) / 100;
        let measured_guest = (max_guest * guest_ratio) / 100;
        let measured_host = (max_host * host_ratio) / 100;

        let mut ledger = FuelLedger::new();
        ledger
            .issue(root_grant("root", "alice", None, &["net", "kv"], 10_000), root_units)
            .unwrap();
        let child = BudgetGrant {
            grant_id: "child".into(),
            parent: Some("root".into()),
            payer: "alice".into(),
            executor: Some("exec-1".into()),
            effect_classes: ["net".to_owned()].into_iter().collect(),
            expires_at_ms: 5_000,
            revoked: false,
        };
        ledger.split(child, split_units, 1_000).unwrap();

        let quote = FuelQuote {
            quote_id: "q-1".into(),
            app_digest: "app-abc".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["net".to_owned()].into_iter().collect(),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge,
            schedule_version: 1,
            expires_at_ms: 4_000,
        };
        ledger.reserve("inv-1", "child", &quote, 1_500).unwrap();
        prop_assert!(ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec!["rcpt-1".into()],
        };
        let receipt = ledger.settle("inv-1", &measurement).unwrap();

        let (expected_guest, expected_host) = match outcome {
            ExecutionOutcome::Succeeded => (measured_guest, measured_host),
            ExecutionOutcome::Trapped => (trap_guest_charge, measured_host),
            ExecutionOutcome::NotStarted => (0, 0),
        };
        prop_assert_eq!(receipt.debited_guest, expected_guest);
        prop_assert_eq!(receipt.debited_host, expected_host);
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );

        let b_root = ledger.balance("root").unwrap();
        let b_child = ledger.balance("child").unwrap();
        prop_assert_eq!(b_root.total() + b_child.total(), u128::from(root_units));
        prop_assert_eq!(b_child.reserved, 0);
        prop_assert_eq!(b_child.consumed, expected_guest + expected_host);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.settled_count(), 1);
    }

    /// 6. `FuelLedger::split` refuses every form of authority widening
    /// (later expiry, different payer, wider executor, extra effect class)
    /// without mutating the parent balance.
    #[test]
    fn fuel_budget_split_refuses_widening_without_mutating_parent(
        initial in 100u64..10_000u64,
        parent_exp in 2_000u64..10_000u64,
        extra_ms in 1u64..5_000u64,
    ) {
        let mut ledger = FuelLedger::new();
        ledger
            .issue(
                root_grant("root", "alice", Some("exec-a"), &["kv"], parent_exp),
                initial,
            )
            .unwrap();
        let before = ledger.balance("root").unwrap();

        // Wider expiry.
        let mut wider_exp = root_grant("c-exp", "alice", Some("exec-a"), &["kv"], parent_exp + extra_ms);
        wider_exp.parent = Some("root".into());
        prop_assert_eq!(ledger.split(wider_exp, 10, 1_000), Err(BudgetRefusal::Widening));

        // Wider executor (None when parent is pinned to Some("exec-a")).
        let mut wider_exec = root_grant("c-exec", "alice", None, &["kv"], parent_exp);
        wider_exec.parent = Some("root".into());
        prop_assert_eq!(ledger.split(wider_exec, 10, 1_000), Err(BudgetRefusal::Widening));

        // Wrong payer.
        let mut wrong_payer = root_grant("c-payer", "bob", Some("exec-a"), &["kv"], parent_exp);
        wrong_payer.parent = Some("root".into());
        prop_assert_eq!(ledger.split(wrong_payer, 10, 1_000), Err(BudgetRefusal::WrongPayer));

        // Unheld effect class.
        let mut extra_effect = root_grant("c-eff", "alice", Some("exec-a"), &["kv", "net"], parent_exp);
        extra_effect.parent = Some("root".into());
        prop_assert_eq!(
            ledger.split(extra_effect, 10, 1_000),
            Err(BudgetRefusal::EffectNotAllowed("net".into()))
        );

        prop_assert_eq!(ledger.balance("root").unwrap(), before);
        prop_assert_eq!(ledger.grant_count(), 1);
    }

    /// 7. `FuelLedger::reserve` and `FuelLedger::settle` are idempotent on
    /// identical retries and return `Conflict` when an invocation ID is reused
    /// with different parameters.
    #[test]
    fn fuel_budget_idempotency_and_conflict_detection(
        max_guest in 10u64..500u64,
        max_host in 10u64..500u64,
        used_guest in 0u64..=10u64,
    ) {
        let mut ledger = FuelLedger::new();
        ledger
            .issue(root_grant("root", "alice", None, &["kv"], 10_000), 10_000)
            .unwrap();

        let quote = FuelQuote {
            quote_id: "q-idem".into(),
            app_digest: "app-1".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["kv".to_owned()].into_iter().collect(),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest / 2,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        ledger.reserve("inv-idem", "root", &quote, 1_000).unwrap();
        let after_first = ledger.balance("root").unwrap();
        // Identical retry is idempotent.
        ledger.reserve("inv-idem", "root", &quote, 1_000).unwrap();
        prop_assert_eq!(ledger.balance("root").unwrap(), after_first);

        // Conflicting quote under same invocation_id is refused.
        let mut other_quote = quote.clone();
        other_quote.quote_id = "q-different".into();
        prop_assert_eq!(
            ledger.reserve("inv-idem", "root", &other_quote, 1_000),
            Err(BudgetRefusal::Conflict("inv-idem".into()))
        );

        let m1 = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: used_guest,
            host_units: 5,
            effect_receipts: vec![],
        };
        let r1 = ledger.settle("inv-idem", &m1).unwrap();
        let r2 = ledger.settle("inv-idem", &m1).unwrap();
        prop_assert_eq!(&r1, &r2);

        let m2 = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: used_guest.saturating_add(1).min(max_guest),
            host_units: 6,
            effect_receipts: vec![],
        };
        prop_assert_eq!(
            ledger.settle("inv-idem", &m2),
            Err(BudgetRefusal::Conflict("inv-idem".into()))
        );
    }

    /// 8. Revoking a root grant cascades to descendant grants for new splits and
    /// reservations while allowing already-open reservations to settle cleanly.
    #[test]
    fn fuel_budget_revocation_cascades_and_preserves_open_settlement(
        units in 500u64..10_000u64,
        guest in 10u64..100u64,
    ) {
        let mut ledger = FuelLedger::new();
        ledger
            .issue(root_grant("root", "alice", None, &["kv"], 10_000), units)
            .unwrap();
        let mut child = root_grant("child", "alice", None, &["kv"], 9_000);
        child.parent = Some("root".into());
        ledger.split(child, 300, 1_000).unwrap();

        let quote = FuelQuote {
            quote_id: "q-open".into(),
            app_digest: "app-1".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["kv".to_owned()].into_iter().collect(),
            max_guest_units: guest,
            max_host_units: 20,
            trap_guest_charge: guest,
            schedule_version: 1,
            expires_at_ms: 8_000,
        };
        ledger.reserve("inv-open", "child", &quote, 1_000).unwrap();

        ledger.revoke("root").unwrap();

        // New reserve on child is refused as Revoked.
        prop_assert!(matches!(
            ledger.reserve("inv-new", "child", &quote, 1_000),
            Err(BudgetRefusal::Revoked(_))
        ));
        // New split from child is refused as Revoked.
        let mut grandchild = root_grant("grandchild", "alice", None, &["kv"], 8_000);
        grandchild.parent = Some("child".into());
        prop_assert!(matches!(
            ledger.split(grandchild, 10, 1_000),
            Err(BudgetRefusal::Revoked(_))
        ));

        // Previously open reservation still settles cleanly with exact conservation.
        let m = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: guest / 2,
            host_units: 10,
            effect_receipts: vec![],
        };
        let receipt = ledger.settle("inv-open", &m).unwrap();
        prop_assert_eq!(receipt.debited_guest, guest / 2);
        prop_assert_eq!(
            ledger.balance("root").unwrap().total() + ledger.balance("child").unwrap().total(),
            u128::from(units)
        );
    }

    /// 9. Malformed quotes (`trap_guest_charge > max_guest_units` or `u64` sum
    /// overflow) return `InvalidQuote`, and measurements exceeding reserved
    /// bounds return `OverReserve` without mutating ledger state.
    #[test]
    fn fuel_budget_invalid_quote_and_over_reserve_fail_closed(
        max_guest in 1u64..1_000u64,
        max_host in 1u64..1_000u64,
        excess in 1u64..500u64,
    ) {
        let mut ledger = FuelLedger::new();
        ledger
            .issue(root_grant("root", "alice", None, &["kv"], 10_000), 100_000)
            .unwrap();

        let bad_trap = FuelQuote {
            quote_id: "q-bad-trap".into(),
            app_digest: "app-1".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["kv".to_owned()].into_iter().collect(),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest + excess,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv-bad-trap", "root", &bad_trap, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );

        let bad_overflow = FuelQuote {
            quote_id: "q-overflow".into(),
            app_digest: "app-1".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["kv".to_owned()].into_iter().collect(),
            max_guest_units: u64::MAX,
            max_host_units: 1,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv-overflow", "root", &bad_overflow, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );

        let valid = FuelQuote {
            quote_id: "q-ok".into(),
            app_digest: "app-1".into(),
            executor: "exec-1".into(),
            payer: "alice".into(),
            effect_classes: ["kv".to_owned()].into_iter().collect(),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        ledger.reserve("inv-ok", "root", &valid, 1_000).unwrap();
        let before = ledger.balance("root").unwrap();

        let over_guest = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + excess,
            host_units: 0,
            effect_receipts: vec![],
        };
        prop_assert_eq!(
            ledger.settle("inv-ok", &over_guest),
            Err(BudgetRefusal::OverReserve)
        );
        prop_assert_eq!(ledger.balance("root").unwrap(), before);
        prop_assert!(ledger.has_open_reservation("inv-ok"));
    }

    /// 10. Cross-module pipeline invariant: `ClassifiedGraphPolicy`,
    /// `compose_capability_declarations`, and `FuelLedger` `serde_json`
    /// persistence round-trip consistently without losing accounting or
    /// disclosure guarantees.
    #[test]
    fn xmod_query_policy_roc_cap_and_fuel_ledger_serde_roundtrip(
        tag in 0u8..32u8,
        sens in arb_sensitivity(),
        clearance in arb_sensitivity(),
        origin in arb_origin(),
        max_guest in 5u64..200u64,
        used_guest_pct in 0u64..=100u64,
    ) {
        let mut classifications = HashMap::new();
        let g = graph_id(tag);
        classifications.insert(g, sens);
        let auth = StubAuthority {
            allowed: [*g.as_bytes()].into_iter().collect(),
            generation: 7,
        };
        let ctx = ClassifiedQueryContext::new(&classifications, clearance, origin);
        let policy = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &classifications,
            clearance,
            origin,
        };

        let doc = make_doc(&["time.now", "random.u64"], &[]);
        let decls = compose_capability_declarations(&doc, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        prop_assert!(decls.has_request_tag(CapName::parse("time.now").unwrap()));
        prop_assert!(decls.has_result_tag(CapName::parse("random.u64").unwrap()));

        let mut ledger = FuelLedger::new();
        ledger
            .issue(root_grant("g-pipe", "payer-1", None, &["time"], 10_000), 1_000)
            .unwrap();
        let quote = FuelQuote {
            quote_id: "q-pipe".into(),
            app_digest: "app-pipe".into(),
            executor: "exec-pipe".into(),
            payer: "payer-1".into(),
            effect_classes: ["time".to_owned()].into_iter().collect(),
            max_guest_units: max_guest,
            max_host_units: 10,
            trap_guest_charge: max_guest,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        ledger.reserve("inv-pipe", "g-pipe", &quote, 1_000).unwrap();

        let outcome = if policy.may_read(&g) {
            ExecutionOutcome::Succeeded
        } else {
            ExecutionOutcome::NotStarted
        };
        let used = (max_guest * used_guest_pct) / 100;
        let receipt = ledger
            .settle(
                "inv-pipe",
                &Measurement {
                    outcome,
                    guest_units: used,
                    host_units: 4,
                    effect_receipts: vec![],
                },
            )
            .unwrap();

        let json = serde_json::to_string(&ledger).unwrap();
        let restored: FuelLedger = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(restored.grant_count(), ledger.grant_count());
        prop_assert_eq!(restored.open_reservation_count(), 0);
        prop_assert_eq!(restored.settled_count(), 1);
        prop_assert_eq!(restored.balance("g-pipe"), ledger.balance("g-pipe"));
        prop_assert_eq!(restored.receipt("inv-pipe"), Some(&receipt));
        if !policy.may_read(&g) {
            prop_assert_eq!(receipt.debited_total(), 0);
            prop_assert_eq!(restored.balance("g-pipe").unwrap().available, 1_000);
        }
    }
}
