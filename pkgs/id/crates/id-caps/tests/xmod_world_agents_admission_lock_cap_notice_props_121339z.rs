//! Cross-module property-based tests for `world_agents`, `admission_lock`,
//! and `cap_notice` in `id-caps` (Refs #20785, Refs #4403).
//!
//! Covers:
//! 1. `admission_lock` negation guard (`Not` over `Scope`/`Lock`), depth/node
//!    bounds, and `validate_lock` vs `validate_stored_lock` whitespace/control rules.
//! 2. `admission_lock` 64-hex key case-insensitivity and positive-lock scope monotonicity.
//! 3. `admission_lock` indirect reference cycle detection, hop cap (`MAX_INDIRECT_HOPS`),
//!    and fail-closed evaluation on missing targets.
//! 4. `admission_lock` `[lock.<verb>]` TOML document round-trips, size cap, and unknown verbs.
//! 5. `world_agents` concurrency-cap arbitration, refusal precedence, monotonic presence log,
//!    and slot release on leave.
//! 6. `world_agents` cross-agent session/spend isolation and `QuotaLedgerStore` checkout exclusivity.
//! 7. `world_agents` `ConcurrencyCaps`, `JoinRefusal`, and `PresenceEvent` serde round-trips
//!    and unknown-field rejection.
//! 8. `cap_notice` delta-only client/server grouping, optional exclusion, grant-on-use honesty
//!    line, and `http.fetch` source disclosure ordering.
//! 9. `cap_notice` `apply_choice` semantics, server-side non-deniability, load-bearing refusal,
//!    and fail-closed `uncomputable_notice`.
//! 10. End-to-end cross-module invariant: `admission_lock` (`Verb::Enter` narrowing `JOIN`)
//!     gating `WorldAgents::join` and `cap_notice` + `BaselineStore` (`grant_page_listing`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::admission_lock::{
    AdmissionFacts, DomainLocks, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS,
    MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb,
    decode_key_hex, evaluate, parse_lock_doc, scope_by_name, validate_lock, validate_references,
    validate_stored_lock,
};
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::cap_baseline::{BaselineHistoryKind, BaselineStore, CapBaseline};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_UNKNOWN, resolve_cap_class};
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, grant_page_listing,
    honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    NotPresent, PresenceEvent, WorldAgents,
};
use id_caps::world_caps::{HttpFetchSource, PROVIDER_REGISTRY};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;
use serde_json::json;

const NOW: u64 = 1_766_664_819;
const AT_ISO: &str = "2026-12-25T12:13:39Z";

fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hex_upper(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

fn make_host_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_bridge() -> BridgeSession {
    BridgeSession::start(&v1_tool_definitions()).unwrap()
}

fn make_grant(
    agent_key: [u8; 32],
    world: &str,
    ceiling_worlds: &[&str],
    role: &str,
    tools: &[&str],
) -> RoleGrant {
    RoleGrant {
        agent_key,
        agent_label: format!("{role}-{}", agent_key[0]),
        owner: "owner-1".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("cap-ref-{}", agent_key[0]),
        ceiling: CapabilityCeiling {
            tools: tools.iter().map(|t| (*t).to_owned()).collect(),
            worlds: ceiling_worlds.iter().map(|w| (*w).to_owned()).collect(),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 32,
                tool_calls: 32,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn arb_scope_name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&[
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ])
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..128u8).prop_map(|mask| {
        WorldScopes::from_bits(mask).unwrap_or(WorldScopes::EMPTY)
    })
}

fn arb_simple_lock_atom() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        arb_valid_name().prop_map(LockExpr::Role),
        arb_valid_name().prop_map(LockExpr::Tag),
        any::<bool>().prop_map(LockExpr::Const),
        arb_scope_name().prop_map(|s| LockExpr::Scope(s.to_owned())),
    ]
}

fn arb_positive_lock_expr() -> impl Strategy<Value = LockExpr> {
    let leaf = arb_simple_lock_atom();
    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner, 0..=3).prop_map(LockExpr::AnyOf),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Property 1: `admission_lock` refuses `Not` over `Scope` or `Lock`,
    /// enforces `MAX_LOCK_DEPTH` and `MAX_LOCK_NODES`, and separates
    /// `validate_lock` from `validate_stored_lock` for whitespace/control names.
    #[test]
    fn prop_admission_lock_negation_and_bounds_fail_closed(
        scope in arb_scope_name(),
        domain in arb_valid_name(),
        verb in arb_verb(),
        extra_depth in 1usize..=4,
        extra_nodes in 1usize..=8,
        core_name in "[a-z]{1,12}",
        use_control in any::<bool>(),
    ) {
        // Negating `Scope` (direct or nested inside AllOf) is always rejected.
        let neg_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Const(true),
            LockExpr::Scope(scope.to_owned()),
        ])));
        let err_scope = validate_lock(&neg_scope).unwrap_err();
        prop_assert_eq!(&err_scope, &LockError::NegatedPresentedFact);
        prop_assert_eq!(err_scope.code(), "lock.negated_presented_fact");
        prop_assert_eq!(
            validate_stored_lock(&neg_scope),
            Err(LockError::NegatedPresentedFact)
        );

        // Negating `Lock` (indirect reference) is always rejected.
        let neg_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![
            LockExpr::Lock(LockRef {
                domain: domain.clone(),
                verb,
            }),
        ])));
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));

        // Depth > MAX_LOCK_DEPTH fails with TooDeep.
        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH - 1 + extra_depth) {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert!(deep.depth() > MAX_LOCK_DEPTH);
        let err_deep = validate_lock(&deep).unwrap_err();
        prop_assert_eq!(&err_deep, &LockError::TooDeep);
        prop_assert_eq!(err_deep.code(), "lock.too_deep");

        // Node count > MAX_LOCK_NODES fails with TooManyNodes (shallow depth 2).
        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES + extra_nodes]);
        prop_assert!(wide.node_count() > MAX_LOCK_NODES);
        let err_wide = validate_lock(&wide).unwrap_err();
        prop_assert_eq!(&err_wide, &LockError::TooManyNodes);
        prop_assert_eq!(err_wide.code(), "lock.too_many_nodes");

        // Whitespace / control character names: rejected by validate_lock,
        // accepted by validate_stored_lock when within MAX_NAME_BYTES.
        let legacy_name = if use_control {
            format!("{core_name}\x07")
        } else {
            format!(" {core_name} ")
        };
        prop_assert!(legacy_name.len() <= MAX_NAME_BYTES);
        let role_expr = LockExpr::Role(legacy_name);
        prop_assert_eq!(validate_lock(&role_expr), Err(LockError::BadName));
        prop_assert_eq!(validate_stored_lock(&role_expr), Ok(()));
    }

    /// Property 2: 64-hex keys decode case-insensitively across `Key`/`Member`
    /// atoms, and positive (negation-free) locks are monotonic in `AdmissionFacts.scopes`.
    #[test]
    fn prop_admission_lock_key_hex_case_insensitive_and_scope_monotonicity(
        key_bytes in prop::array::uniform32(any::<u8>()),
        lock in arb_positive_lock_expr(),
        base_scopes in arb_world_scopes(),
        extra_scopes in arb_world_scopes(),
        roles in prop::collection::btree_set(arb_valid_name(), 0..=4),
        tags in prop::collection::btree_set(arb_valid_name(), 0..=4),
    ) {
        let lower = hex_lower(&key_bytes);
        let upper = hex_upper(&key_bytes);
        prop_assert_eq!(decode_key_hex(&lower), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&upper), Some(key_bytes));

        let key_lock_lo = LockExpr::Key(lower.clone());
        let key_lock_hi = LockExpr::Key(upper.clone());
        let mem_lock_hi = LockExpr::Member(upper);
        prop_assert_eq!(validate_lock(&key_lock_lo), Ok(()));
        prop_assert_eq!(validate_lock(&key_lock_hi), Ok(()));
        prop_assert_eq!(validate_lock(&mem_lock_hi), Ok(()));

        let mut facts = AdmissionFacts {
            agent: key_bytes,
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::from([key_bytes]),
            scopes: Some(base_scopes),
        };
        prop_assert!(evaluate(&key_lock_lo, &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&key_lock_hi, &facts, &NoLocks).admitted);
        prop_assert!(evaluate(&mem_lock_hi, &facts, &NoLocks).admitted);

        // Positive-lock scope monotonicity: adding scope bits can never flip admitted true -> false.
        let before = evaluate(&lock, &facts, &NoLocks);
        facts.scopes = Some(base_scopes.union(extra_scopes));
        let after = evaluate(&lock, &facts, &NoLocks);
        if before.admitted {
            prop_assert!(after.admitted);
        }
    }

    /// Property 3: Indirect lock chains obey `MAX_INDIRECT_HOPS` in both
    /// `validate_references` and `evaluate`, detect all cycles, and fail closed
    /// on missing targets.
    #[test]
    fn prop_admission_lock_indirect_cycles_and_hop_bound(
        chain_len in 1usize..=6,
        verb in arb_verb(),
        terminal_allow in any::<bool>(),
    ) {
        // Build chain d0 -> d1 -> ... -> d{chain_len}, where d{chain_len} is Const(terminal_allow).
        let mut map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 1..chain_len {
            let from = LockRef {
                domain: format!("room:d{i}"),
                verb,
            };
            let to = LockRef {
                domain: format!("room:d{}", i + 1),
                verb,
            };
            map.insert(from, LockExpr::Lock(to));
        }
        map.insert(
            LockRef {
                domain: format!("room:d{chain_len}"),
                verb,
            },
            LockExpr::Const(terminal_allow),
        );

        let root_ref = LockRef {
            domain: "room:d0".to_owned(),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: "room:d1".to_owned(),
            verb,
        });

        let val_res = validate_references(&root_ref, &root_lock, &map);
        let eval_res = evaluate(&root_lock, &AdmissionFacts::default(), &map);

        if chain_len <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(val_res, Ok(()));
            prop_assert_eq!(eval_res.admitted, terminal_allow);
        } else {
            prop_assert_eq!(val_res, Err(LockError::TooManyHops));
            // Hop cap fails closed even when terminal_allow is true.
            prop_assert!(!eval_res.admitted);
        }

        // Missing target always fails closed.
        prop_assert!(!evaluate(&root_lock, &AdmissionFacts::default(), &NoLocks).admitted);

        // Close a cycle back to root_ref (length bounded to MAX_INDIRECT_HOPS so cycle triggers first).
        let cyc_len = chain_len.min(MAX_INDIRECT_HOPS);
        let mut cyc_map: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 1..cyc_len {
            cyc_map.insert(
                LockRef {
                    domain: format!("room:d{i}"),
                    verb,
                },
                LockExpr::Lock(LockRef {
                    domain: format!("room:d{}", i + 1),
                    verb,
                }),
            );
        }
        cyc_map.insert(
            LockRef {
                domain: format!("room:d{cyc_len}"),
                verb,
            },
            LockExpr::Lock(root_ref.clone()),
        );
        prop_assert_eq!(
            validate_references(&root_ref, &root_lock, &cyc_map),
            Err(LockError::Cycle(root_ref))
        );
    }

    /// Property 4: `[lock.<verb>]` TOML documents round-trip via `parse_lock_doc`,
    /// reject documents larger than `MAX_LOCK_DOC_BYTES`, and reject unknown verbs.
    #[test]
    fn prop_admission_lock_toml_doc_roundtrip_and_size_cap(
        verb in arb_verb(),
        role in arb_valid_name(),
        tag in arb_valid_name(),
        scope in arb_scope_name(),
        bad_verb in "[a-z]{9,14}",
    ) {
        let doc = format!(
            "[lock.{}]\nall-of = [{{ role = {:?} }}, {{ not = {{ tag = {:?} }} }}, {{ scope = {:?} }}]\n",
            verb.name(),
            role,
            tag,
            scope,
        );
        let parsed: DomainLocks = parse_lock_doc(&doc).unwrap();
        prop_assert_eq!(parsed.len(), 1);
        let expr = parsed.get(&verb).unwrap();
        let expected = LockExpr::AllOf(vec![
            LockExpr::Role(role.clone()),
            LockExpr::Not(Box::new(LockExpr::Tag(tag.clone()))),
            LockExpr::Scope(scope.to_owned()),
        ]);
        prop_assert_eq!(expr, &expected);

        // Check evaluation agrees with scope_by_name.
        let mut facts = AdmissionFacts {
            roles: BTreeSet::from([role]),
            scopes: scope_by_name(scope),
            ..AdmissionFacts::default()
        };
        prop_assert!(evaluate(expr, &facts, &NoLocks).admitted);
        facts.tags.insert(tag);
        prop_assert!(!evaluate(expr, &facts, &NoLocks).admitted);

        // Oversized document fails with TooLarge before TOML parsing.
        let huge = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&huge), Err(LockError::TooLarge));

        // Unknown verb fails with UnknownVerb.
        if Verb::from_name(&bad_verb).is_none() {
            let bad_doc = format!("[lock.{bad_verb}]\nconst = true\n");
            prop_assert_eq!(parse_lock_doc(&bad_doc), Err(LockError::UnknownVerb(bad_verb)));
        }
    }

    /// Property 5: `WorldAgents` enforces per-role concurrency caps, refusal
    /// precedence, monotonic presence event sequence numbers, and slot release on leave.
    #[test]
    fn prop_world_agents_concurrency_cap_and_presence_log_invariants(
        cap in 0u32..=3,
        n_agents in 1usize..=5,
        role in arb_valid_name(),
    ) {
        let world_name = "arena";
        let mut world = WorldAgents::new(world_name, ConcurrencyCaps::none().with(&role, cap));
        let mut store = QuotaLedgerStore::new();
        let mut admitted_keys: Vec<[u8; 32]> = Vec::new();

        for i in 0..n_agents {
            let key = [(i as u8) + 1; 32];
            let grant = make_grant(key, world_name, &[world_name], &role, &["world.join"]);
            let res = world.join(grant, make_bridge(), make_host_key(99), &mut store, NOW + i as u64);
            if (i as u32) < cap {
                prop_assert_eq!(res, Ok(()));
                admitted_keys.push(key);
            } else {
                prop_assert_eq!(
                    res,
                    Err(JoinRefusal::RoleAtCap {
                        role: role.clone(),
                        cap,
                    })
                );
            }
        }

        prop_assert_eq!(world.holding(&role), admitted_keys.len() as u64);
        prop_assert_eq!(world.presence().len(), admitted_keys.len());

        // Duplicate join by an already-present agent fails with AlreadyPresent.
        if let Some(&first_key) = admitted_keys.first() {
            let dup = make_grant(first_key, world_name, &[world_name], &role, &["world.join"]);
            prop_assert_eq!(
                world.join(dup, make_bridge(), make_host_key(99), &mut store, NOW + 100),
                Err(JoinRefusal::AlreadyPresent)
            );
        }

        // WrongWorld takes precedence over OutsideCeiling and RoleAtCap.
        let wrong_world = make_grant([200; 32], "other-world", &[], &role, &["world.join"]);
        prop_assert_eq!(
            world.join(wrong_world, make_bridge(), make_host_key(99), &mut store, NOW + 101),
            Err(JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            })
        );

        // OutsideCeiling takes precedence over RoleAtCap.
        let outside = make_grant([201; 32], world_name, &["other-world"], &role, &["world.join"]);
        prop_assert_eq!(
            world.join(outside, make_bridge(), make_host_key(99), &mut store, NOW + 102),
            Err(JoinRefusal::OutsideCeiling)
        );

        // Leaving frees a role slot so a fresh agent can join (when cap > 0).
        if let Some(left_key) = admitted_keys.pop() {
            prop_assert!(world.leave(&left_key, &mut store, NOW + 103).is_ok());
            prop_assert_eq!(world.holding(&role), admitted_keys.len() as u64);
            let replacement = make_grant([202; 32], world_name, &[world_name], &role, &["world.join"]);
            prop_assert_eq!(
                world.join(replacement, make_bridge(), make_host_key(99), &mut store, NOW + 104),
                Ok(())
            );
        }

        // Event log sequence numbers are strictly 0..len and kinds are valid.
        for (idx, ev) in world.events().iter().enumerate() {
            prop_assert_eq!(ev.seq, idx as u64);
            prop_assert!(
                ev.kind == EVENT_AGENT_JOIN
                    || ev.kind == EVENT_AGENT_JOIN_REFUSED
                    || ev.kind == EVENT_AGENT_LEAVE
            );
            prop_assert_eq!(ev.kind == EVENT_AGENT_JOIN_REFUSED, ev.refusal.is_some());
        }
    }

    /// Property 6: `WorldAgents` isolates agent sessions/spend from each other
    /// and enforces `QuotaLedgerStore` checkout exclusivity across worlds.
    #[test]
    fn prop_world_agents_isolation_and_ledger_checkout_exclusivity(
        key_a_byte in 1u8..=100,
        key_b_byte in 101u8..=200,
        absent_byte in 201u8..=254,
    ) {
        let key_a = [key_a_byte; 32];
        let key_b = [key_b_byte; 32];
        let key_absent = [absent_byte; 32];
        let world_name = "sandbox-world";

        let mut world1 = WorldAgents::new(world_name, ConcurrencyCaps::none());
        let mut world2 = WorldAgents::new(world_name, ConcurrencyCaps::none());
        let mut store = QuotaLedgerStore::new();

        let grant_a = make_grant(key_a, world_name, &[world_name], "player", &["world.join", "screen.read"]);
        let grant_b = make_grant(key_b, world_name, &[world_name], "observer", &["world.join"]);

        prop_assert_eq!(
            world1.join(grant_a.clone(), make_bridge(), make_host_key(7), &mut store, NOW),
            Ok(())
        );
        prop_assert_eq!(
            world1.join(grant_b, make_bridge(), make_host_key(7), &mut store, NOW),
            Ok(())
        );

        // While key_a is live in world1, joining world2 with the same store fails with LedgerCheckedOut.
        prop_assert_eq!(
            world2.join(grant_a.clone(), make_bridge(), make_host_key(8), &mut store, NOW + 1),
            Err(JoinRefusal::LedgerCheckedOut)
        );

        // Agent A acts; Agent B's spend and audit remain untouched.
        let b_spend_before = world1.spend(&key_b, NOW + 2);
        let b_audit_before = world1.session(&key_b).unwrap().audit_events().len();
        let _ = world1.act(&key_a, "screen.read", &json!({}), NOW + 2);
        prop_assert_eq!(world1.spend(&key_b, NOW + 2), b_spend_before);
        prop_assert_eq!(world1.session(&key_b).unwrap().audit_events().len(), b_audit_before);

        // Absent agent returns NotPresent.
        prop_assert_eq!(
            world1.act(&key_absent, "screen.read", &json!({}), NOW + 3),
            Err(NotPresent { agent_key: key_absent })
        );

        // After key_a leaves world1, world2 can check out key_a's ledger cleanly.
        prop_assert!(world1.leave(&key_a, &mut store, NOW + 4).is_ok());
        prop_assert_eq!(
            world2.join(grant_a, make_bridge(), make_host_key(8), &mut store, NOW + 5),
            Ok(())
        );
    }

    /// Property 7: `ConcurrencyCaps`, `JoinRefusal`, and `PresenceEvent` JSON
    /// round-trip cleanly, and `ConcurrencyCaps` rejects unknown fields.
    #[test]
    fn prop_world_agents_concurrency_caps_serde_roundtrip_and_unknown_field_rejection(
        entries in prop::collection::btree_map(arb_valid_name(), 0u32..=100, 0..=6),
        agent_key in prop::array::uniform32(any::<u8>()),
        seq in 0u64..10_000,
        at in 0u64..2_000_000_000,
        role in arb_valid_name(),
    ) {
        let mut caps = ConcurrencyCaps::none();
        for (k, v) in &entries {
            caps = caps.with(k.clone(), *v);
        }
        for (k, v) in &entries {
            prop_assert_eq!(caps.cap(k), Some(*v));
        }

        let caps_json = serde_json::to_string(&caps).unwrap();
        let caps_back: ConcurrencyCaps = serde_json::from_str(&caps_json).unwrap();
        prop_assert_eq!(caps_back, caps);

        // Unknown field on ConcurrencyCaps is rejected (`deny_unknown_fields`).
        let bad_json = r#"{"per_role":{},"unexpected":1}"#;
        prop_assert!(serde_json::from_str::<ConcurrencyCaps>(bad_json).is_err());

        let refusal = JoinRefusal::RoleAtCap {
            role: role.clone(),
            cap: 2,
        };
        let ev = PresenceEvent {
            seq,
            kind: EVENT_AGENT_JOIN_REFUSED.to_owned(),
            world: "w1".to_owned(),
            agent_key,
            agent_label: "bot".to_owned(),
            owner: "drew".to_owned(),
            role,
            refusal: Some(refusal),
            at,
        };
        let ev_json = serde_json::to_string(&ev).unwrap();
        let ev_back: PresenceEvent = serde_json::from_str(&ev_json).unwrap();
        prop_assert_eq!(ev_back, ev);
    }

    /// Property 8: `cap_notice::notice_for_diff` groups delta classes cleanly into
    /// deniable client-side vs disclosure-only server-side lines, honors optional
    /// exclusion, sets the grant-on-use honesty line iff `policy == "grant-on-use"`,
    /// and formats `fetch_source_lines()` 1-to-1 in declaration order.
    #[test]
    fn prop_cap_notice_delta_grouping_and_honesty_line_invariants(
        pick_mask in 0u32..64,
        opt_mask in 0u32..64,
        is_grant_on_use in any::<bool>(),
        lifetimes in prop::collection::vec(prop::option::of(1u64..60_000), 0..=4),
    ) {
        let candidates = [
            "chat.history",
            "chat.say",
            "http.fetch",
            "client.file.read",
            "client.clipboard.write",
            "unregistered.custom.cap",
        ];
        let mut declared = BTreeSet::new();
        let mut optional = BTreeSet::new();
        for (idx, &name) in candidates.iter().enumerate() {
            if (pick_mask & (1 << idx)) != 0 {
                declared.insert(name.to_owned());
            }
            if (opt_mask & (1 << idx)) != 0 {
                optional.insert(name.to_owned());
            }
        }

        let new_set = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let empty_baseline: BTreeSet<&str> = BTreeSet::new();
        let diff = compare(&empty_baseline, &new_set);

        let fetch_sources: Vec<HttpFetchSource> = lifetimes
            .iter()
            .enumerate()
            .map(|(i, &ms)| HttpFetchSource {
                entry: format!("api{i}.example.com"),
                capture_lifetime_ms: ms,
            })
            .collect();
        let policy = if is_grant_on_use { "grant-on-use" } else { "deny" };

        let notice = notice_for_diff(
            "demo-world",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &BTreeSet::new(),
            &diff,
            &fetch_sources,
            policy,
        );

        prop_assert_eq!(notice.should_prompt(), diff.triggers());
        prop_assert!(!notice.uncomputable);
        prop_assert_eq!(notice.grant_on_use, is_grant_on_use);
        prop_assert_eq!(
            honesty_line_for_policy(policy),
            if is_grant_on_use {
                Some(GRANT_ON_USE_HONESTY_LINE)
            } else {
                None
            }
        );

        // Client-side lines are always deniable; server-side lines are never deniable.
        prop_assert!(notice.client_side.iter().all(|l| l.deniable));
        prop_assert!(notice.server_side.iter().all(|l| !l.deniable));
        for line in notice.client_side.iter().chain(&notice.server_side) {
            let expected_msg = resolve_cap_class(&line.class)
                .message
                .unwrap_or(line.class.as_str());
            prop_assert_eq!(line.message.as_str(), expected_msg);
        }

        // fetch_source_lines preserves exact declaration order and lifetime formatting.
        let lines = notice.fetch_source_lines();
        prop_assert_eq!(lines.len(), fetch_sources.len());
        for (src, line) in fetch_sources.iter().zip(lines.iter()) {
            match src.capture_lifetime_ms {
                Some(ms) => {
                    let expected =
                        format!("{} (captured responses stay valid for {ms} ms)", src.entry);
                    prop_assert_eq!(line.as_str(), expected.as_str());
                }
                None => prop_assert_eq!(line.as_str(), src.entry.as_str()),
            }
        }
    }

    /// Property 9: `cap_notice::apply_choice` enforces no-connect, ignores
    /// server-side denials, converts denied load-bearing client classes into
    /// `load_bearing_refusal`, and keeps `uncomputable_notice` fail-closed.
    #[test]
    fn prop_cap_notice_apply_choice_and_load_bearing_refusal(
        choice_idx in 0u8..3,
        mark_fs_load_bearing in any::<bool>(),
        deny_fs in any::<bool>(),
        deny_net in any::<bool>(),
    ) {
        let declared: BTreeSet<String> = ["http.fetch", "client.file.read"]
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let optional = BTreeSet::new();
        let new_refs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&BTreeSet::new(), &new_refs);

        let mut load_bearing: BTreeSet<&str> = BTreeSet::new();
        if mark_fs_load_bearing {
            load_bearing.insert("fs.read.selected");
        }
        let notice = notice_for_diff(
            "w-choice",
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &load_bearing,
            &diff,
            &[],
            "deny",
        );

        let new_owned: BTreeSet<String> = new_refs.iter().map(|s| (*s).to_owned()).collect();
        let mut denied: BTreeSet<&str> = BTreeSet::new();
        if deny_fs {
            denied.insert("fs.read.selected");
        }
        if deny_net {
            // Server-side class: not in deniable_classes(), must be ignored.
            denied.insert("net.out");
        }

        let choice = match choice_idx {
            0 => NoticeChoice::DontConnect,
            1 => NoticeChoice::ConnectOnce,
            _ => NoticeChoice::ConnectAndRemember,
        };
        let applied = apply_choice(choice, &notice, &new_owned, &denied);

        match choice {
            NoticeChoice::DontConnect => {
                prop_assert!(!applied.connects);
                prop_assert_eq!(applied.remembered, None);
                prop_assert!(!applied.load_bearing_refusal);
            }
            NoticeChoice::ConnectOnce | NoticeChoice::ConnectAndRemember => {
                if mark_fs_load_bearing && deny_fs {
                    prop_assert!(!applied.connects);
                    prop_assert_eq!(applied.remembered, None);
                    prop_assert!(applied.load_bearing_refusal);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(!applied.load_bearing_refusal);
                    if choice == NoticeChoice::ConnectOnce {
                        prop_assert_eq!(applied.remembered, None);
                    } else {
                        let rem = applied.remembered.unwrap();
                        // Server-side net.out is never excluded by denied_classes.
                        prop_assert!(rem.contains("net.out"));
                        prop_assert_eq!(rem.contains("fs.read.selected"), !deny_fs);
                    }
                }
            }
        }

        // Fail-closed uncomputable_notice invariant.
        let uncomp = uncomputable_notice("w-broken", "grant-on-use");
        prop_assert!(uncomp.should_prompt());
        prop_assert!(uncomp.uncomputable);
        prop_assert!(uncomp.grant_on_use);
        prop_assert!(uncomp.fetch_sources.is_empty());
        let deny_unknown = BTreeSet::from([CLASS_UNKNOWN]);
        let uncomp_res = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &uncomp,
            &BTreeSet::from([CLASS_UNKNOWN.to_owned()]),
            &deny_unknown,
        );
        prop_assert!(!uncomp_res.connects);
        prop_assert!(uncomp_res.load_bearing_refusal);
    }

    /// Property 10 (Cross-module): `admission_lock` (`Verb::Enter` narrowing
    /// `WorldScopes::JOIN`) gates `WorldAgents::join`, and accepted connections
    /// produce sorted `grant_page_listing` baselines via `cap_notice` + `BaselineStore`.
    #[test]
    fn prop_xmod_admission_lock_gates_world_agent_join_and_cap_notice_baseline(
        has_join_scope in any::<bool>(),
        has_member_role in any::<bool>(),
        is_banned_tag in any::<bool>(),
        cap in 0u32..=1,
        world_suffix in "[a-z]{1,6}",
    ) {
        let world_id = format!("world-{world_suffix}");
        let lock = LockExpr::AllOf(vec![
            LockExpr::Scope("join".to_owned()),
            LockExpr::Role("citizen".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("banned".to_owned()))),
        ]);
        prop_assert_eq!(validate_lock(&lock), Ok(()));

        let mut facts = AdmissionFacts {
            agent: [42; 32],
            scopes: Some(if has_join_scope {
                Verb::Enter.scope()
            } else {
                WorldScopes::CHAT
            }),
            ..AdmissionFacts::default()
        };
        if has_member_role {
            facts.roles.insert("citizen".to_owned());
        }
        if is_banned_tag {
            facts.tags.insert("banned".to_owned());
        }

        // Scope check runs first (design §2.2), then the admission lock narrows.
        let scope_ok = facts
            .scopes
            .is_some_and(|s| s.contains(Verb::Enter.scope()));
        let decision = evaluate(&lock, &facts, &NoLocks);
        let admitted = scope_ok && decision.admitted;
        prop_assert_eq!(admitted, has_join_scope && has_member_role && !is_banned_tag);

        let mut world = WorldAgents::new(&world_id, ConcurrencyCaps::none().with("citizen", cap));
        let mut store = QuotaLedgerStore::new();
        let mut baselines = BaselineStore::new();

        if admitted {
            let grant = make_grant([42; 32], &world_id, &[&world_id], "citizen", &["world.join"]);
            let join_res = world.join(grant, make_bridge(), make_host_key(11), &mut store, NOW);
            if cap == 0 {
                prop_assert_eq!(
                    join_res,
                    Err(JoinRefusal::RoleAtCap {
                        role: "citizen".to_owned(),
                        cap: 0,
                    })
                );
            } else {
                prop_assert_eq!(join_res, Ok(()));
                let declared: BTreeSet<String> = ["chat.history", "client.file.read"]
                    .into_iter()
                    .map(ToOwned::to_owned)
                    .collect();
                let new_refs = message_set(&PROVIDER_REGISTRY, &declared, &BTreeSet::new());
                let diff = compare(&BTreeSet::new(), &new_refs);
                let notice = notice_for_diff(
                    &world_id,
                    &PROVIDER_REGISTRY,
                    &declared,
                    &BTreeSet::new(),
                    &BTreeSet::new(),
                    &diff,
                    &[],
                    "deny",
                );
                let new_owned: BTreeSet<String> = new_refs.iter().map(|s| (*s).to_owned()).collect();
                let applied = apply_choice(
                    NoticeChoice::ConnectAndRemember,
                    &notice,
                    &new_owned,
                    &BTreeSet::new(),
                );
                prop_assert!(applied.connects);
                let remembered = applied.remembered.unwrap();
                baselines.insert(CapBaseline::establish(
                    &world_id,
                    "rel-1",
                    remembered.clone(),
                    CAP_CLASS_TABLE_VERSION,
                    BaselineHistoryKind::Accept,
                    AT_ISO,
                ));
                let listing = grant_page_listing(&baselines);
                prop_assert_eq!(listing.len(), 1);
                prop_assert_eq!(listing[0].world_id.as_str(), world_id.as_str());
                prop_assert_eq!(listing[0].current.len(), remembered.len());
                prop_assert!(listing[0].current.iter().all(|l| !l.message.is_empty()));
            }
        } else {
            prop_assert_eq!(world.presence().len(), 0);
        }
    }
}
