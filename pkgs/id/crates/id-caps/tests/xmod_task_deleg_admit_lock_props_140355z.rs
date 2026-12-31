//! Cross-module property-based tests for `task_delegation` and `admission_lock`
//! in `id-caps` (`Refs #20785`, `Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references,
};
use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, EVENT_TASK_CLAIM, EVENT_TASK_OWNER_RELEASE, MAX_REASON_BYTES,
    TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const T0: u64 = 1_800_000_000;

fn make_agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn make_actor(byte: u8, role: &str) -> SurfaceActor {
    SurfaceActor::agent(make_agent(byte), role)
}

fn make_owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn make_ledger(byte: u8, world: &str, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        world,
        role,
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        T0,
    )
}

fn make_world_env() -> Result<(RoleRegistry, WorkSurfaces, TaskDelegation), String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [
        (1u8, "participant"),
        (2u8, "participant"),
        (3u8, "participant"),
        (5u8, "observer"),
    ] {
        let outcome = registry.grant(role, make_agent(byte), "owner", T0);
        if outcome.decision.is_err() {
            return Err(format!("failed to grant {role} to agent {byte}"));
        }
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    surfaces
        .define_board(&make_owner(), delegation_board(BOARD), T0)
        .map_err(|e| format!("define_board failed: {e:?}"))?;
    Ok((registry, surfaces, TaskDelegation::new(WORLD)))
}

fn item_version(
    surfaces: &mut WorkSurfaces,
    registry: &RoleRegistry,
    item: u64,
) -> Result<u64, String> {
    let view = surfaces
        .board(registry, &make_owner(), BOARD, T0)
        .map_err(|e| format!("board read failed: {e:?}"))?;
    view.items
        .iter()
        .find(|i| i.id == item)
        .map(|i| i.version)
        .ok_or_else(|| "item missing from board".to_owned())
}

fn hex_encode(bytes: &[u8; 32], uppercase: bool) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = if uppercase {
            write!(out, "{b:02X}")
        } else {
            write!(out, "{b:02x}")
        };
    }
    out
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_scope_name() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("join"),
        Just("chat"),
        Just("input"),
        Just("delegate"),
        Just("history"),
        Just("builder"),
        Just("moderator"),
    ]
}

proptest! {
    #[test]
    fn task_delegation_ledger_admission_and_zero_charge_on_refusal(
        agent_byte in 1u8..=3u8,
        failure_kind in 0u8..5u8,
    ) {
        let (registry, mut surfaces, mut deleg) =
            make_world_env().map_err(TestCaseError::fail)?;
        let actor = make_actor(agent_byte, "participant");
        let draft = ItemDraft {
            title: "audit task".to_owned(),
            ..ItemDraft::default()
        };

        match failure_kind {
            0 => {
                // Missing ledger for agent actor -> LedgerMismatch.
                let res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    None,
                    BOARD,
                    draft,
                    Assignee::role("participant"),
                    T0,
                );
                prop_assert_eq!(res, Err(DelegationError::LedgerMismatch));
            }
            1 => {
                // Wrong agent ledger -> LedgerMismatch.
                let other_byte = if agent_byte == 1 { 2 } else { 1 };
                let mut wrong = make_ledger(other_byte, WORLD, "participant", 5);
                let res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    Some(&mut wrong),
                    BOARD,
                    draft,
                    Assignee::role("participant"),
                    T0,
                );
                prop_assert_eq!(res, Err(DelegationError::LedgerMismatch));
            }
            2 => {
                // Zero-budget ledger -> QuotaExhausted.
                let mut empty = make_ledger(agent_byte, WORLD, "participant", 0);
                let res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    Some(&mut empty),
                    BOARD,
                    draft,
                    Assignee::role("participant"),
                    T0,
                );
                prop_assert!(matches!(res, Err(DelegationError::QuotaExhausted(_))));
            }
            3 => {
                // Unknown assignee role -> UnknownRole, zero ledger charge.
                let mut led = make_ledger(agent_byte, WORLD, "participant", 1);
                let res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    Some(&mut led),
                    BOARD,
                    draft,
                    Assignee::role("nonexistent-role"),
                    T0,
                );
                prop_assert_eq!(res, Err(DelegationError::UnknownRole));
                // Ledger still has its 1 tool call available because refusal charged nothing.
                let ok_draft = ItemDraft {
                    title: "valid".to_owned(),
                    ..ItemDraft::default()
                };
                let ok_res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    Some(&mut led),
                    BOARD,
                    ok_draft,
                    Assignee::role("participant"),
                    T0,
                );
                prop_assert!(ok_res.is_ok());
            }
            _ => {
                // Observer role cannot claim -> AssigneeCannotClaim, zero ledger charge.
                let mut led = make_ledger(agent_byte, WORLD, "participant", 1);
                let res = deleg.create(
                    &mut surfaces,
                    &registry,
                    &actor,
                    Some(&mut led),
                    BOARD,
                    draft,
                    Assignee::role("observer"),
                    T0,
                );
                prop_assert_eq!(res, Err(DelegationError::AssigneeCannotClaim));
            }
        }

        let first_event = deleg
            .events()
            .first()
            .ok_or_else(|| TestCaseError::fail("refusal must emit an audit event"))?;
        prop_assert_eq!(first_event.charged, Quota::zero());
        prop_assert!(first_event.outcome.starts_with("refused:"));
    }

    #[test]
    fn task_delegation_assignee_claim_exclusivity_and_role_check(
        pin_specific_agent in any::<bool>(),
        claimer_byte in 1u8..=3u8,
    ) {
        let (registry, mut surfaces, mut deleg) =
            make_world_env().map_err(TestCaseError::fail)?;
        let assignee = if pin_specific_agent {
            Assignee::Agent {
                agent: make_agent(2).to_hex(),
                role: "participant".to_owned(),
            }
        } else {
            Assignee::role("participant")
        };

        let mut creator_led = make_ledger(1, WORLD, "participant", 5);
        let item = deleg
            .create(
                &mut surfaces,
                &registry,
                &make_actor(1, "participant"),
                Some(&mut creator_led),
                BOARD,
                ItemDraft {
                    title: "task".to_owned(),
                    ..ItemDraft::default()
                },
                assignee,
                T0,
            )
            .map_err(|e| TestCaseError::fail(format!("create failed: {e:?}")))?;

        let ver = item_version(&mut surfaces, &registry, item).map_err(TestCaseError::fail)?;
        let claimer = make_actor(claimer_byte, "participant");
        let mut claimer_led = make_ledger(claimer_byte, WORLD, "participant", 5);
        let res = deleg.claim(
            &mut surfaces,
            &registry,
            &claimer,
            Some(&mut claimer_led),
            BOARD,
            item,
            ver,
            T0,
        );

        let should_admit = !pin_specific_agent || claimer_byte == 2;
        if should_admit {
            prop_assert_eq!(res, Ok(()));
            let assign = deleg
                .assignment(BOARD, item)
                .ok_or_else(|| TestCaseError::fail("missing assignment"))?;
            prop_assert_eq!(assign.claimant.as_ref(), Some(&claimer));
            let ev = deleg
                .events()
                .last()
                .ok_or_else(|| TestCaseError::fail("missing claim event"))?;
            prop_assert_eq!(ev.kind.as_str(), EVENT_TASK_CLAIM);
            prop_assert_eq!(ev.outcome.as_str(), "executed");
            prop_assert_eq!(ev.charged, TASK_ACT_CHARGE);
        } else {
            prop_assert_eq!(res, Err(DelegationError::NotAssignee));
            let ev = deleg
                .events()
                .last()
                .ok_or_else(|| TestCaseError::fail("missing refusal event"))?;
            prop_assert_eq!(ev.charged, Quota::zero());
            prop_assert_eq!(ev.outcome.as_str(), "refused:not_assignee");
        }
    }

    #[test]
    fn task_delegation_owner_release_reason_bounds_and_audit_claimant(
        is_owner in any::<bool>(),
        reason_case in 0u8..4u8,
    ) {
        let (registry, mut surfaces, mut deleg) =
            make_world_env().map_err(TestCaseError::fail)?;
        let mut led = make_ledger(1, WORLD, "participant", 10);
        let actor = make_actor(1, "participant");
        let item = deleg
            .create(
                &mut surfaces,
                &registry,
                &actor,
                Some(&mut led),
                BOARD,
                ItemDraft {
                    title: "releasable".to_owned(),
                    ..ItemDraft::default()
                },
                Assignee::role("participant"),
                T0,
            )
            .map_err(|e| TestCaseError::fail(format!("create failed: {e:?}")))?;
        let ver = item_version(&mut surfaces, &registry, item).map_err(TestCaseError::fail)?;
        deleg
            .claim(&mut surfaces, &registry, &actor, Some(&mut led), BOARD, item, ver, T0)
            .map_err(|e| TestCaseError::fail(format!("claim failed: {e:?}")))?;

        let reason = match reason_case {
            0 => "   ".to_owned(),
            1 => "x".repeat(MAX_REASON_BYTES + 1),
            2 => "x".repeat(MAX_REASON_BYTES),
            _ => "claimant parked without progress".to_owned(),
        };
        let caller = if is_owner { make_owner() } else { actor };
        let res = deleg.owner_release(&mut surfaces, &registry, &caller, BOARD, item, &reason, T0);

        if !is_owner {
            prop_assert_eq!(res, Err(DelegationError::NotOwner));
        } else if reason.trim().is_empty() || reason.len() > MAX_REASON_BYTES {
            prop_assert_eq!(res, Err(DelegationError::BadReason));
        } else {
            prop_assert_eq!(res, Ok(()));
            let assign = deleg
                .assignment(BOARD, item)
                .ok_or_else(|| TestCaseError::fail("assignment must remain after release"))?;
            prop_assert_eq!(assign.claimant.as_ref(), None);
            let ev = deleg
                .events()
                .last()
                .ok_or_else(|| TestCaseError::fail("missing release event"))?;
            prop_assert_eq!(ev.kind.as_str(), EVENT_TASK_OWNER_RELEASE);
            prop_assert_eq!(ev.outcome.as_str(), "executed");
            prop_assert!(ev.claimant.is_some());
        }
    }

    #[test]
    fn task_delegation_assignee_json_roundtrip_and_acting_role(
        is_agent in any::<bool>(),
        role in "[a-z][a-z0-9_-]{1,14}",
        key_bytes in any::<[u8; 32]>(),
    ) {
        let assignee = if is_agent {
            Assignee::Agent {
                agent: hex_encode(&key_bytes, false),
                role: role.clone(),
            }
        } else {
            Assignee::role(&role)
        };
        prop_assert_eq!(assignee.acting_role(), role.as_str());
        let json = serde_json::to_string(&assignee)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let decoded: Assignee = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(decoded, assignee);
    }

    #[test]
    fn admission_lock_decode_key_hex_and_verb_scope_roundtrip(
        bytes in any::<[u8; 32]>(),
        uppercase in any::<bool>(),
        bad_len in 0usize..63usize,
        verb in arb_verb(),
    ) {
        let encoded = hex_encode(&bytes, uppercase);
        prop_assert_eq!(decode_key_hex(&encoded), Some(bytes));
        prop_assert_eq!(decode_key_hex(&encoded[..bad_len]), None);
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert_eq!(verb.scope().bits().count_ones(), 1);
    }

    #[test]
    fn admission_lock_validate_bounds_names_and_negation_ban(
        depth in 1usize..=16usize,
        width in 0usize..=135usize,
        scope_name in arb_scope_name(),
        negate_scope in any::<bool>(),
    ) {
        // Depth check: nested Not(Not(...(Const(true)))) has exact depth `depth`.
        let mut deep = LockExpr::Const(true);
        for _ in 1..depth {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert_eq!(deep.depth(), depth);
        if depth > MAX_LOCK_DEPTH {
            prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));
        } else {
            prop_assert_eq!(validate_lock(&deep), Ok(()));
        }

        // Node count check: AllOf with `width` Const leaves has `1 + width` nodes.
        let wide = LockExpr::AllOf(vec![LockExpr::Const(true); width]);
        prop_assert_eq!(wide.node_count(), 1 + width);
        if 1 + width > MAX_LOCK_NODES {
            prop_assert_eq!(validate_lock(&wide), Err(LockError::TooManyNodes));
        } else {
            prop_assert_eq!(validate_lock(&wide), Ok(()));
        }

        // Negation over subject-presented Scope or indirect Lock is always refused.
        let forbidden = if negate_scope {
            LockExpr::Scope(scope_name.to_owned())
        } else {
            LockExpr::Lock(LockRef {
                domain: "room:stage".to_owned(),
                verb: Verb::Speak,
            })
        };
        let negated = LockExpr::Not(Box::new(LockExpr::AllOf(vec![forbidden])));
        prop_assert_eq!(validate_lock(&negated), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn admission_lock_validate_references_cycle_and_hop_limits(
        chain_hops in 1usize..=6usize,
        close_cycle in any::<bool>(),
        verb in arb_verb(),
    ) {
        let mut locks: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for idx in 1..chain_hops {
            locks.insert(
                LockRef {
                    domain: format!("d{idx}"),
                    verb,
                },
                LockExpr::Lock(LockRef {
                    domain: format!("d{}", idx + 1),
                    verb,
                }),
            );
        }
        if close_cycle {
            locks.insert(
                LockRef {
                    domain: format!("d{chain_hops}"),
                    verb,
                },
                LockExpr::Lock(LockRef {
                    domain: "d0".to_owned(),
                    verb,
                }),
            );
        } else {
            locks.insert(
                LockRef {
                    domain: format!("d{chain_hops}"),
                    verb,
                },
                LockExpr::Const(true),
            );
        }

        let root_ref = LockRef {
            domain: "d0".to_owned(),
            verb,
        };
        let root_lock = LockExpr::Lock(LockRef {
            domain: "d1".to_owned(),
            verb,
        });
        let res = validate_references(&root_ref, &root_lock, &locks);
        if close_cycle && chain_hops <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(res, Err(LockError::Cycle(root_ref)));
        } else if chain_hops > MAX_INDIRECT_HOPS {
            prop_assert_eq!(res, Err(LockError::TooManyHops));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn admission_lock_evaluate_boolean_semantics_and_fail_closed(
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
        scope_name in arb_scope_name(),
        present_scope in any::<bool>(),
    ) {
        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert("mod".to_owned());
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert("muted".to_owned());
        }
        let want_scope = scope_by_name(scope_name)
            .ok_or_else(|| TestCaseError::fail("known scope name must resolve"))?;
        let facts = AdmissionFacts {
            agent: [7u8; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: if present_scope {
                Some(want_scope)
            } else {
                Some(WorldScopes::EMPTY)
            },
        };

        // Empty combinators.
        let empty_all = evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(empty_all.admitted);
        prop_assert_eq!(empty_all.deciding, None);

        let empty_any = evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks);
        prop_assert!(!empty_any.admitted);
        prop_assert_eq!(empty_any.deciding, None);

        // Compound expression: (role("mod") OR NOT tag("muted")) AND scope(scope_name).
        let expr = LockExpr::AllOf(vec![
            LockExpr::AnyOf(vec![
                LockExpr::Role("mod".to_owned()),
                LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
            ]),
            LockExpr::Scope(scope_name.to_owned()),
        ]);
        prop_assert_eq!(validate_lock(&expr), Ok(()));
        let dec = evaluate(&expr, &facts, &NoLocks);
        prop_assert_eq!(dec.admitted, (has_role || !has_tag) && present_scope);

        // Missing indirect lock always fails closed.
        let dangling = LockExpr::Lock(LockRef {
            domain: "missing".to_owned(),
            verb: Verb::Enter,
        });
        let missing_dec = evaluate(&dangling, &facts, &NoLocks);
        prop_assert!(!missing_dec.admitted);
        prop_assert_eq!(missing_dec.deciding, Some(dangling));
    }

    #[test]
    fn admission_lock_parse_lock_doc_size_limit_and_toml_valid(
        verb in arb_verb(),
        role in "[a-z][a-z0-9_-]{1,16}",
        tag in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let doc = format!(
            "[lock.{}]\nany-of = [ {{ role = \"{role}\" }}, {{ not = {{ tag = \"{tag}\" }} }} ]\n",
            verb.name()
        );
        let parsed = parse_lock_doc(&doc)
            .map_err(|e| TestCaseError::fail(format!("valid lock doc failed: {e}")))?;
        let expected = LockExpr::AnyOf(vec![
            LockExpr::Role(role),
            LockExpr::Not(Box::new(LockExpr::Tag(tag))),
        ]);
        prop_assert_eq!(parsed.get(&verb), Some(&expected));

        let oversized = "#".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    }
}
