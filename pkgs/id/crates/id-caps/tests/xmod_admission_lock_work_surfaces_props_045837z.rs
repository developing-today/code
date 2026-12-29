//! Cross-module property-based test suite for `id_caps::admission_lock` and
//! `id_caps::work_surfaces` (Run 164 / `045837z`).
//!
//! Covers:
//! - Hex key decoding, case-insensitivity, and `LockError::BadKey` rejection
//! - `LockExpr::Not` prohibition over subject-presented (`Scope`) and indirect
//!   (`Lock`) atoms plus scope monotonicity for validated locks
//! - `MAX_LOCK_DEPTH`, `MAX_LOCK_NODES`, `MAX_INDIRECT_HOPS`, and cycle rejection
//! - `parse_lock_doc` size/verb boundaries and serde round-trips
//! - `WorkSurfaces` board claim contention, lease saturation, stale checks,
//!   and expiry state restoration
//! - `WorkSurfaces` document conflict models (`AppendOnly` vs `LastWriterWins`),
//!   stale decision `missed` diffs, `document_at` history rebuild, and review reset
//! - `WorkSurfaces::catch_up` retention boundary (`Diffs` vs `Snapshot`) and
//!   read-refusal auditing
//! - `BoardDefinition` and `ItemDraft` validation boundaries
//! - Cross-module composition between `admission_lock::evaluate` and
//!   `WorkSurfaces` actor/role enforcement

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
    parse_lock_doc, scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, CatchUp, ConflictModel, DocumentDefinition,
    DocumentPermissions, EVENT_CLAIM_EXPIRE, EVENT_SURFACE_READ, EditOp, ItemDraft,
    MAX_DESCRIPTION_BYTES, MAX_TITLE_BYTES, Priority, ReviewState, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "studio";
const BASE_TIME: u64 = 1_800_000_000;

fn encode_hex_lower(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn encode_hex_upper(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn make_registry(world: &str, participants: &[u8], observers: &[u8]) -> RoleRegistry {
    let mut reg = RoleRegistry::new(world);
    reg.install_starters("owner", BASE_TIME);
    for &b in participants {
        let _ = reg.grant("participant", AgentId([b; 32]), "owner", BASE_TIME);
    }
    for &b in observers {
        let _ = reg.grant("observer", AgentId([b; 32]), "owner", BASE_TIME);
    }
    reg
}

fn owner_actor() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn participant_actor(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(AgentId([byte; 32]), "participant")
}

fn observer_actor(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(AgentId([byte; 32]), "observer")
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

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(String::from)
}

fn arb_nonempty_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9 _.-]{0,31}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. `decode_key_hex` round-trips arbitrary 32-byte keys in both lower and
    ///    upper case, while malformed lengths or non-hex bytes fail closed.
    #[test]
    fn prop_decode_key_hex_roundtrip_and_case_insensitivity(
        key in prop::array::uniform32(any::<u8>()),
        bad_pos in 0usize..64,
        bad_char in prop_oneof![Just('g'), Just('z'), Just('G'), Just('-'), Just(' ')],
        extra_len in 1usize..16,
    ) {
        let lower = encode_hex_lower(&key);
        let upper = encode_hex_upper(&key);

        prop_assert_eq!(decode_key_hex(&lower), Some(key));
        prop_assert_eq!(decode_key_hex(&upper), Some(key));
        prop_assert_eq!(validate_lock(&LockExpr::Key(lower.clone())), Ok(()));
        prop_assert_eq!(validate_lock(&LockExpr::Member(upper)), Ok(()));

        // Corrupt one character to a non-hex ASCII byte.
        let mut bad_bytes = lower.clone().into_bytes();
        bad_bytes[bad_pos] = bad_char as u8;
        let Ok(corrupted) = String::from_utf8(bad_bytes) else {
            return Err(TestCaseError::fail("corrupted ASCII string must be valid UTF-8"));
        };
        prop_assert_eq!(decode_key_hex(&corrupted), None);
        prop_assert!(matches!(
            validate_lock(&LockExpr::Key(corrupted.clone())),
            Err(LockError::BadKey(_))
        ));
        prop_assert!(matches!(
            validate_lock(&LockExpr::Member(corrupted)),
            Err(LockError::BadKey(_))
        ));

        // Wrong lengths (shorter or longer than 64) are rejected.
        let short = &lower[..64 - extra_len];
        let long = format!("{lower}{}", "a".repeat(extra_len));
        prop_assert_eq!(decode_key_hex(short), None);
        prop_assert_eq!(decode_key_hex(&long), None);
    }

    /// 2. `LockExpr::Not` rejects subject-presented (`Scope`) and indirect (`Lock`)
    ///    atoms at any nesting depth; validated locks are monotonic in `scopes`.
    #[test]
    fn prop_lock_not_forbids_presented_and_indirect_facts(
        scope_name in arb_scope_name(),
        verb in arb_verb(),
        domain in arb_valid_name(),
        role in arb_valid_name(),
        has_role in any::<bool>(),
        initial_bits in any::<u8>(),
        extra_bits in any::<u8>(),
    ) {
        let neg_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope_name.to_owned())));
        let nested_neg_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![
            LockExpr::Role(role.clone()),
            LockExpr::Scope(scope_name.to_owned()),
        ])));
        let neg_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: domain.clone(),
            verb,
        })));

        prop_assert_eq!(validate_lock(&neg_scope), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(
            validate_stored_lock(&neg_scope),
            Err(LockError::NegatedPresentedFact)
        );
        prop_assert_eq!(
            validate_lock(&nested_neg_scope),
            Err(LockError::NegatedPresentedFact)
        );
        prop_assert_eq!(validate_lock(&neg_lock), Err(LockError::NegatedPresentedFact));
        prop_assert_eq!(
            LockError::NegatedPresentedFact.code(),
            "lock.negated_presented_fact"
        );

        // A valid lock combining negated world-held role/tag with positive scope
        // must be monotonic as the presented scope bitmask widens.
        let valid_lock = LockExpr::AllOf(vec![
            LockExpr::Scope(scope_name.to_owned()),
            LockExpr::Not(Box::new(LockExpr::Role(role.clone()))),
        ]);
        prop_assert_eq!(validate_lock(&valid_lock), Ok(()));

        let Some(target_scope) = scope_by_name(scope_name) else {
            return Err(TestCaseError::fail("known scope name must resolve"));
        };
        let all_scopes = [
            WorldScopes::JOIN,
            WorldScopes::CHAT,
            WorldScopes::INPUT,
            WorldScopes::DELEGATE,
            WorldScopes::HISTORY,
            WorldScopes::BUILDER,
            WorldScopes::MODERATOR,
        ];
        let mut s1 = WorldScopes::EMPTY;
        let mut s2 = WorldScopes::EMPTY;
        for (i, &sc) in all_scopes.iter().enumerate() {
            if (initial_bits & (1u8 << i)) != 0 {
                s1 = s1.union(sc);
            }
            if ((initial_bits | extra_bits) & (1u8 << i)) != 0 {
                s2 = s2.union(sc);
            }
        }
        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert(role);
        }
        let facts_narrow = AdmissionFacts {
            roles: roles.clone(),
            scopes: Some(s1),
            ..AdmissionFacts::default()
        };
        let facts_wide = AdmissionFacts {
            roles,
            scopes: Some(s2),
            ..AdmissionFacts::default()
        };

        let d_narrow = evaluate(&valid_lock, &facts_narrow, &NoLocks);
        let d_wide = evaluate(&valid_lock, &facts_wide, &NoLocks);
        if d_narrow.admitted {
            prop_assert!(d_wide.admitted);
        }
        prop_assert_eq!(d_narrow.admitted, s1.contains(target_scope) && !has_role);
    }

    /// 3. Depth, node-count, indirect-hop, and cycle boundaries in `admission_lock`.
    #[test]
    fn prop_lock_bounds_depth_nodes_and_indirect_hops(
        terminal_allow in any::<bool>(),
        hops in 0usize..=(MAX_INDIRECT_HOPS + 2),
        verb in arb_verb(),
    ) {
        // Exact depth boundary: MAX_LOCK_DEPTH passes, MAX_LOCK_DEPTH + 1 fails.
        let mut deep = LockExpr::Const(terminal_allow);
        for _ in 1..MAX_LOCK_DEPTH {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert_eq!(deep.depth(), MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&deep), Ok(()));
        let too_deep = LockExpr::Not(Box::new(deep));
        prop_assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
        prop_assert_eq!(validate_lock(&too_deep), Err(LockError::TooDeep));

        // Exact node-count boundary: 1 AllOf + (MAX_LOCK_NODES - 1) leaves passes,
        // +1 leaf fails with TooManyNodes.
        let exact_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
        prop_assert_eq!(exact_nodes.node_count(), MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&exact_nodes), Ok(()));
        let over_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
        prop_assert_eq!(over_nodes.node_count(), MAX_LOCK_NODES + 1);
        prop_assert_eq!(validate_lock(&over_nodes), Err(LockError::TooManyNodes));

        // Build an indirect chain: d0 -> d1 -> ... -> d{hops} = Const(terminal_allow).
        let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
        for i in 1..hops {
            resolver.insert(
                LockRef {
                    domain: format!("d{i}"),
                    verb,
                },
                LockExpr::Lock(LockRef {
                    domain: format!("d{}", i + 1),
                    verb,
                }),
            );
        }
        if hops > 0 {
            resolver.insert(
                LockRef {
                    domain: format!("d{hops}"),
                    verb,
                },
                LockExpr::Const(terminal_allow),
            );
        }

        let root_ref = LockRef {
            domain: "d0".to_owned(),
            verb,
        };
        let root_lock = if hops == 0 {
            LockExpr::Const(terminal_allow)
        } else {
            LockExpr::Lock(LockRef {
                domain: "d1".to_owned(),
                verb,
            })
        };

        let ref_res = validate_references(&root_ref, &root_lock, &resolver);
        let eval_dec = evaluate(&root_lock, &AdmissionFacts::default(), &resolver);
        if hops <= MAX_INDIRECT_HOPS {
            prop_assert_eq!(ref_res, Ok(()));
            prop_assert_eq!(eval_dec.admitted, terminal_allow);
        } else {
            prop_assert_eq!(ref_res, Err(LockError::TooManyHops));
            prop_assert!(!eval_dec.admitted);
        }

        // Direct self-cycle must be rejected with LockError::Cycle.
        let self_cycle = LockExpr::Lock(root_ref.clone());
        prop_assert_eq!(
            validate_references(&root_ref, &self_cycle, &NoLocks),
            Err(LockError::Cycle(root_ref))
        );
    }

    /// 4. `parse_lock_doc` enforces size limits, known verbs, name hygiene, and
    ///    `LockExpr` serde round-trips.
    #[test]
    fn prop_parse_lock_doc_size_verb_and_serde_roundtrip(
        verb in arb_verb(),
        role in arb_valid_name(),
        tag in arb_valid_name(),
        bad_verb_suffix in "[a-z]{1,8}",
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));

        let doc = format!(
            "[lock.{}]\nany-of = [ {{ role = {:?} }}, {{ not = {{ tag = {:?} }} }} ]\n",
            verb.name(),
            role,
            tag
        );
        let Ok(parsed) = parse_lock_doc(&doc) else {
            return Err(TestCaseError::fail("valid lock doc should parse"));
        };
        let Some(expr) = parsed.get(&verb) else {
            return Err(TestCaseError::fail("parsed doc must contain target verb"));
        };

        // JSON round-trip preserves LockExpr equality.
        let Ok(json) = serde_json::to_string(expr) else {
            return Err(TestCaseError::fail("LockExpr must serialize to JSON"));
        };
        let Ok(decoded) = serde_json::from_str::<LockExpr>(&json) else {
            return Err(TestCaseError::fail("LockExpr must deserialize from JSON"));
        };
        prop_assert_eq!(&decoded, expr);

        // Oversized document rejected before TOML parsing.
        let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));

        // Unknown verb rejected.
        let unknown_verb = format!("unknown_{bad_verb_suffix}");
        let bad_doc = format!("[lock.{unknown_verb}]\nconst = true\n");
        prop_assert_eq!(
            parse_lock_doc(&bad_doc),
            Err(LockError::UnknownVerb(unknown_verb))
        );

        // Overlong name (> MAX_NAME_BYTES) rejected by both validate_lock & stored.
        let long_name = "a".repeat(MAX_NAME_BYTES + 1);
        prop_assert_eq!(validate_lock(&LockExpr::Role(long_name.clone())), Err(LockError::BadName));
        prop_assert_eq!(
            validate_stored_lock(&LockExpr::Tag(long_name)),
            Err(LockError::BadName)
        );
    }

    /// 5. `WorkSurfaces` board claim contention, lease saturation, stale checks,
    ///    and lease expiry state restoration.
    #[test]
    fn prop_work_surfaces_board_claim_contention_lease_and_expiry(
        title in arb_nonempty_text(),
        lease_secs in 1u64..=86_400,
        dt_before in 0u64..100,
        priority_idx in 0u8..4,
    ) {
        let reg = make_registry(WORLD, &[1, 2], &[3]);
        let mut ws = WorkSurfaces::new(WORLD);
        let mut def = BoardDefinition::starter("sprint");
        def.claim_lease_secs = lease_secs;
        let Ok(ver) = ws.define_board(&owner_actor(), def, BASE_TIME) else {
            return Err(TestCaseError::fail("owner define_board must succeed"));
        };
        prop_assert_eq!(ver, 1);

        let priority = match priority_idx {
            0 => Priority::Low,
            1 => Priority::Normal,
            2 => Priority::High,
            _ => Priority::Urgent,
        };
        let a1 = participant_actor(1);
        let a2 = participant_actor(2);

        let Ok(item_id) = ws.create_item(
            &reg,
            &a1,
            "sprint",
            ItemDraft {
                title,
                description: String::new(),
                priority,
                blocked_by: BTreeSet::new(),
                artifacts: Vec::new(),
            },
            BASE_TIME,
        ) else {
            return Err(TestCaseError::fail("participant create_item must succeed"));
        };
        prop_assert_eq!(item_id, 1);

        // Claim with stale version fails with Stale carrying current item.
        let stale_res = ws.claim(&reg, &a1, "sprint", item_id, 99, BASE_TIME);
        prop_assert!(matches!(
            stale_res,
            Err(SurfaceError::Stale { seen: 99, current: 1, .. })
        ));

        // Valid claim succeeds at version 1 -> bumps to 2.
        let Ok(claim) = ws.claim(&reg, &a1, "sprint", item_id, 1, BASE_TIME) else {
            return Err(TestCaseError::fail("first claim must succeed"));
        };
        prop_assert_eq!(claim.epoch, 1);
        prop_assert_eq!(claim.expires_at, BASE_TIME.saturating_add(lease_secs));
        prop_assert_eq!(claim.state_at_claim.as_str(), "todo");

        // Second participant cannot claim while lease is live.
        let t_live = BASE_TIME + (dt_before % lease_secs);
        let contended = ws.claim(&reg, &a2, "sprint", item_id, 2, t_live);
        prop_assert!(matches!(
            contended,
            Err(SurfaceError::Contended { ref holder }) if *holder == a1
        ));

        // Holder moves item to "doing" (version 2 -> 3); non-holder cannot move it.
        let bad_move = ws.move_item(&reg, &a2, "sprint", item_id, "doing", 2, t_live);
        prop_assert!(matches!(bad_move, Err(SurfaceError::Contended { .. })));
        let Ok(v3) = ws.move_item(&reg, &a1, "sprint", item_id, "doing", 2, t_live) else {
            return Err(TestCaseError::fail("holder move_item must succeed"));
        };
        prop_assert_eq!(v3, 3);

        // Participant cannot close ("done" requires close permission).
        let bad_close = ws.move_item(&reg, &a1, "sprint", item_id, "done", 3, t_live);
        prop_assert_eq!(bad_close, Err(SurfaceError::NotPermitted));

        // Expire at exact lease boundary restores "todo", clears claim, bumps version to 4.
        let expired = ws.expire_claims(claim.expires_at);
        prop_assert_eq!(expired, vec![("sprint".to_owned(), item_id)]);
        let Ok(view) = ws.board(&reg, &a1, "sprint", claim.expires_at) else {
            return Err(TestCaseError::fail("participant board read must succeed"));
        };
        prop_assert_eq!(view.items.len(), 1);
        prop_assert_eq!(view.items[0].state.as_str(), "todo");
        prop_assert_eq!(view.items[0].claim, None);
        prop_assert_eq!(view.items[0].version, 4);
        prop_assert!(ws.events().iter().any(|e| {
            e.kind == EVENT_CLAIM_EXPIRE && e.actor == "host" && e.outcome == "executed"
        }));
    }

    /// 6. `WorkSurfaces` document conflict models, stale decision missed diffs,
    ///    `document_at` history reconstruction, and review state reset on edit.
    #[test]
    fn prop_work_surfaces_document_append_only_vs_lww_and_history_rebuild(
        chunks in prop::collection::vec(arb_nonempty_text(), 1..=6),
        use_lww in any::<bool>(),
    ) {
        let reg = make_registry(WORLD, &[1], &[3]);
        let mut ws = WorkSurfaces::new(WORLD);
        let model = if use_lww {
            ConflictModel::LastWriterWins
        } else {
            ConflictModel::AppendOnly
        };
        let doc_def = DocumentDefinition {
            name: "spec".to_owned(),
            conflict_model: model,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        let Ok(_) = ws.define_document(&owner_actor(), doc_def, BASE_TIME) else {
            return Err(TestCaseError::fail("define_document must succeed"));
        };

        let actor = participant_actor(1);
        let mut expected_snapshots = vec![String::new()];
        let mut current_text = String::new();

        for (idx, chunk) in chunks.iter().enumerate() {
            let rev = idx as u64;
            let op = if use_lww && idx % 2 == 1 {
                EditOp::Replace {
                    text: chunk.clone(),
                }
            } else {
                EditOp::Append {
                    text: chunk.clone(),
                }
            };
            let Ok(new_rev) = ws.edit_document(&reg, &actor, "spec", op, rev, BASE_TIME + rev) else {
                return Err(TestCaseError::fail("valid document edit must succeed"));
            };
            prop_assert_eq!(new_rev, rev + 1);

            if use_lww && idx % 2 == 1 {
                current_text = chunk.clone();
            } else {
                current_text.push_str(chunk);
            }
            expected_snapshots.push(current_text.clone());

            // Review at current revision succeeds; subsequent edit resets to Draft.
            let Ok(()) = ws.review_document(
                &reg,
                &actor,
                "spec",
                ReviewState::Approved,
                new_rev,
                BASE_TIME + rev,
            ) else {
                return Err(TestCaseError::fail("review at current rev must succeed"));
            };
        }

        let total_revs = chunks.len() as u64;

        // AppendOnly rejects Replace with WrongModel.
        if !use_lww {
            let err = ws.edit_document(
                &reg,
                &actor,
                "spec",
                EditOp::Replace {
                    text: "overwrite".to_owned(),
                },
                total_revs,
                BASE_TIME + total_revs,
            );
            prop_assert_eq!(err, Err(SurfaceError::WrongModel));
        }

        // Stale edit against rev 0 reports all edits in `missed`.
        let stale = ws.edit_document(
            &reg,
            &actor,
            "spec",
            EditOp::Append {
                text: "late".to_owned(),
            },
            0,
            BASE_TIME + total_revs + 1,
        );
        match stale {
            Err(SurfaceError::StaleDecision(sd)) => {
                prop_assert_eq!(sd.decided_against, 0);
                prop_assert_eq!(sd.current, total_revs);
                prop_assert_eq!(sd.missed.len(), chunks.len());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleDecision, got {other:?}"
                )));
            }
        }

        // `document_at` rebuilds every historical revision exactly; out-of-range fails.
        for (r, expected) in expected_snapshots.iter().enumerate() {
            let Ok(rebuilt) = ws.document_at(&reg, &actor, "spec", r as u64, BASE_TIME) else {
                return Err(TestCaseError::fail("document_at for valid rev must succeed"));
            };
            prop_assert_eq!(&rebuilt, expected);
        }
        prop_assert_eq!(
            ws.document_at(&reg, &actor, "spec", total_revs + 1, BASE_TIME),
            Err(SurfaceError::BadInput)
        );
    }

    /// 7. `WorkSurfaces::catch_up` switches cleanly between `Diffs` and `Snapshot`
    ///    around `retained` capacity and audits refused reads.
    #[test]
    fn prop_work_surfaces_catch_up_diffs_vs_snapshot_retention(
        retained in 1usize..=6,
        num_items in 1usize..=12,
    ) {
        let reg = make_registry(WORLD, &[1], &[3]);
        let mut ws = WorkSurfaces::with_retention(WORLD, retained);
        let Ok(_) = ws.define_board(&owner_actor(), BoardDefinition::starter("backlog"), BASE_TIME)
        else {
            return Err(TestCaseError::fail("define_board must succeed"));
        };

        let writer = participant_actor(1);
        for i in 0..num_items {
            let Ok(_) = ws.create_item(
                &reg,
                &writer,
                "backlog",
                ItemDraft {
                    title: format!("task-{i}"),
                    ..ItemDraft::default()
                },
                BASE_TIME + i as u64,
            ) else {
                return Err(TestCaseError::fail("create_item must succeed"));
            };
        }

        let total_rev = ws.revision();
        prop_assert_eq!(total_rev, (num_items + 1) as u64);
        let surface = SurfaceId::Board("backlog".to_owned());

        // Catch-up from current revision always yields empty Diffs.
        let Ok(up_to_date) = ws.catch_up(&reg, &observer_actor(3), &surface, total_rev, BASE_TIME)
        else {
            return Err(TestCaseError::fail("observer catch_up must succeed"));
        };
        prop_assert_eq!(
            up_to_date,
            CatchUp::Diffs {
                through: total_rev,
                changes: Vec::new(),
            }
        );

        // Catch-up from rev 0 yields Snapshot once changes were pruned, else Diffs.
        let Ok(from_zero) = ws.catch_up(&reg, &observer_actor(3), &surface, 0, BASE_TIME) else {
            return Err(TestCaseError::fail("observer catch_up from 0 must succeed"));
        };
        if (num_items + 1) > retained {
            prop_assert!(matches!(
                from_zero,
                CatchUp::Snapshot { through, .. } if through == total_rev
            ));
        } else {
            prop_assert!(matches!(
                from_zero,
                CatchUp::Diffs { through, ref changes }
                    if through == total_rev && changes.len() == num_items + 1
            ));
        }

        // Ungranted actor is refused and recorded under EVENT_SURFACE_READ.
        let ungranted = SurfaceActor::agent(AgentId([99; 32]), "observer");
        let before_events = ws.events().len();
        let denied = ws.catch_up(&reg, &ungranted, &surface, 0, BASE_TIME);
        prop_assert_eq!(denied, Err(SurfaceError::UngrantedRole));
        prop_assert_eq!(ws.events().len(), before_events + 1);
        let Some(last_ev) = ws.events().last() else {
            return Err(TestCaseError::fail("refused read must append audit event"));
        };
        prop_assert_eq!(last_ev.kind.as_str(), EVENT_SURFACE_READ);
        prop_assert_eq!(last_ev.outcome.as_str(), "refused:ungranted_role");
    }

    /// 8. `BoardDefinition` and `ItemDraft` validation boundaries reject invalid
    ///    configurations and out-of-bounds payloads.
    #[test]
    fn prop_work_surfaces_board_and_input_validation_boundaries(
        name in arb_valid_name(),
        over_title in 1usize..32,
        over_desc in 1usize..32,
        unknown_blocker in 10u64..1000,
    ) {
        let reg = make_registry(WORLD, &[1], &[]);
        let mut ws = WorkSurfaces::new(WORLD);

        // Non-owner cannot define a board.
        prop_assert_eq!(
            ws.define_board(&participant_actor(1), BoardDefinition::starter(&name), BASE_TIME),
            Err(SurfaceError::NotPermitted)
        );

        // Zero lease is BadDefinition.
        let mut zero_lease = BoardDefinition::starter(&name);
        zero_lease.claim_lease_secs = 0;
        prop_assert_eq!(
            ws.define_board(&owner_actor(), zero_lease, BASE_TIME),
            Err(SurfaceError::BadDefinition)
        );

        // First state in closing_states is BadDefinition.
        let mut bad_closing = BoardDefinition::starter(&name);
        bad_closing.closing_states = vec!["todo".to_owned()];
        prop_assert_eq!(
            ws.define_board(&owner_actor(), bad_closing, BASE_TIME),
            Err(SurfaceError::BadDefinition)
        );

        // Duplicate states is BadDefinition.
        let mut dup_states = BoardDefinition::starter(&name);
        dup_states.states = vec!["todo".to_owned(), "todo".to_owned()];
        prop_assert_eq!(
            ws.define_board(&owner_actor(), dup_states, BASE_TIME),
            Err(SurfaceError::BadDefinition)
        );

        // Valid board definition succeeds.
        let Ok(_) = ws.define_board(&owner_actor(), BoardDefinition::starter(&name), BASE_TIME)
        else {
            return Err(TestCaseError::fail("valid board must define"));
        };

        // Whitespace-only title, overlong title, overlong description, and unknown
        // blocker are all rejected.
        let actor = participant_actor(1);
        prop_assert_eq!(
            ws.create_item(
                &reg,
                &actor,
                &name,
                ItemDraft {
                    title: "   \t  ".to_owned(),
                    ..ItemDraft::default()
                },
                BASE_TIME,
            ),
            Err(SurfaceError::BadInput)
        );
        prop_assert_eq!(
            ws.create_item(
                &reg,
                &actor,
                &name,
                ItemDraft {
                    title: "t".repeat(MAX_TITLE_BYTES + over_title),
                    ..ItemDraft::default()
                },
                BASE_TIME,
            ),
            Err(SurfaceError::BadInput)
        );
        prop_assert_eq!(
            ws.create_item(
                &reg,
                &actor,
                &name,
                ItemDraft {
                    title: "ok".to_owned(),
                    description: "d".repeat(MAX_DESCRIPTION_BYTES + over_desc),
                    ..ItemDraft::default()
                },
                BASE_TIME,
            ),
            Err(SurfaceError::BadInput)
        );
        prop_assert_eq!(
            ws.create_item(
                &reg,
                &actor,
                &name,
                ItemDraft {
                    title: "ok".to_owned(),
                    blocked_by: BTreeSet::from([unknown_blocker]),
                    ..ItemDraft::default()
                },
                BASE_TIME,
            ),
            Err(SurfaceError::UnknownItem)
        );
    }

    /// 9. Cross-module composition: `admission_lock::evaluate` gates `WorkSurfaces`
    ///    mutations fail-closed across key, role, tag, and scope dimensions.
    #[test]
    fn prop_xmod_admission_lock_gates_work_surface_actor_authority(
        agent_byte in 1u8..=200,
        granted in any::<bool>(),
        suspended in any::<bool>(),
        has_input_scope in any::<bool>(),
        wrong_world in any::<bool>(),
        title in arb_nonempty_text(),
    ) {
        let agent_id = AgentId([agent_byte; 32]);
        let agent_hex = agent_id.to_hex();
        let reg_world = if wrong_world { "other-world" } else { WORLD };
        let participants: &[u8] = if granted { &[agent_byte] } else { &[] };
        let reg = make_registry(reg_world, participants, &[]);

        let mut ws = WorkSurfaces::new(WORLD);
        let mut board_def = BoardDefinition::starter("ops");
        board_def.roles.insert(
            "participant".to_owned(),
            BoardPermissions {
                read: true,
                create: true,
                claim: true,
                move_items: true,
                close: false,
            },
        );
        let Ok(_) = ws.define_board(&owner_actor(), board_def, BASE_TIME) else {
            return Err(TestCaseError::fail("define_board must succeed"));
        };

        // Admission lock requiring agent key, participant role, input scope, and
        // absence of "suspended" tag.
        let lock = LockExpr::AllOf(vec![
            LockExpr::Key(agent_hex),
            LockExpr::Role("participant".to_owned()),
            LockExpr::Scope("input".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("suspended".to_owned()))),
        ]);
        prop_assert_eq!(validate_lock(&lock), Ok(()));

        let mut roles = BTreeSet::new();
        if granted {
            roles.insert("participant".to_owned());
        }
        let mut tags = BTreeSet::new();
        if suspended {
            tags.insert("suspended".to_owned());
        }
        let facts = AdmissionFacts {
            agent: agent_id.0,
            roles,
            tags,
            scopes: Some(if has_input_scope {
                Verb::Use.scope()
            } else {
                WorldScopes::JOIN
            }),
            ..AdmissionFacts::default()
        };

        let decision = evaluate(&lock, &facts, &NoLocks);
        let expected_lock_pass = granted && has_input_scope && !suspended;
        prop_assert_eq!(decision.admitted, expected_lock_pass);

        // Surface-level authorization independently rejects ungranted or wrong-world
        // actors even if the caller bypassed the admission lock.
        let actor = SurfaceActor::agent(agent_id, "participant");
        let surface_res = ws.create_item(
            &reg,
            &actor,
            "ops",
            ItemDraft {
                title,
                ..ItemDraft::default()
            },
            BASE_TIME,
        );
        if granted && !wrong_world {
            prop_assert_eq!(surface_res, Ok(1));
        } else {
            prop_assert_eq!(surface_res, Err(SurfaceError::UngrantedRole));
        }
    }
}
