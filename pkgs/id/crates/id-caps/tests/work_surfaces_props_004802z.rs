#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::work_surfaces` invariants,
//! contention/expiry semantics, document history reconstruction, and
//! catch-up retention boundaries.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, CatchUp, Claim, ConflictModel, DocumentDefinition,
    DocumentPermissions, EVENT_BOARD_DEFINE, EVENT_CLAIM_EXPIRE, EVENT_SURFACE_READ, EditOp,
    ItemDraft, MAX_TITLE_BYTES, Priority, ReviewState, SemanticDiff, SurfaceActor, SurfaceChange,
    SurfaceError, SurfaceEvent, SurfaceId, SurfaceView, TaskItem, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "prop-world";
const BASE_TIME: u64 = 1_800_000_000;

fn make_agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn make_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", BASE_TIME);
    let _ = registry.grant("participant", make_agent(1), "owner", BASE_TIME);
    let _ = registry.grant("participant", make_agent(2), "owner", BASE_TIME);
    let _ = registry.grant("observer", make_agent(3), "owner", BASE_TIME);
    registry
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn worker(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(make_agent(byte), "participant")
}

fn arb_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

fn arb_priority() -> impl Strategy<Value = Priority> {
    prop_oneof![
        Just(Priority::Low),
        Just(Priority::Normal),
        Just(Priority::High),
        Just(Priority::Urgent),
    ]
}

fn arb_review_state() -> impl Strategy<Value = ReviewState> {
    prop_oneof![
        Just(ReviewState::Draft),
        Just(ReviewState::InReview),
        Just(ReviewState::ChangesRequested),
        Just(ReviewState::Approved),
    ]
}

fn arb_non_empty_text() -> impl Strategy<Value = String> {
    "[A-Za-z0-9 .,;:_-]{1,48}"
}

fn arb_edit_op() -> impl Strategy<Value = EditOp> {
    prop_oneof![
        arb_non_empty_text().prop_map(|text| EditOp::Append { text }),
        arb_non_empty_text().prop_map(|text| EditOp::Replace { text }),
    ]
}

proptest! {
    #[test]
    fn board_definition_validation_and_version_monotonicity(
        name in arb_name(),
        lease1 in 1_u64..=86_400,
        lease2 in 1_u64..=86_400,
        now in 0_u64..=u64::MAX - 10,
    ) {
        let mut ws = WorkSurfaces::new(WORLD);
        let actor = owner();

        let mut def = BoardDefinition::starter(&name);
        def.claim_lease_secs = lease1;
        let Ok(v1) = ws.define_board(&actor, def.clone(), now) else {
            return Err(TestCaseError::fail("valid starter board should succeed"));
        };
        prop_assert_eq!(v1, 1);
        prop_assert_eq!(ws.revision(), 1);

        def.claim_lease_secs = lease2;
        let Ok(v2) = ws.define_board(&actor, def.clone(), now + 1) else {
            return Err(TestCaseError::fail("redefining board should succeed"));
        };
        prop_assert_eq!(v2, 2);
        prop_assert_eq!(ws.revision(), 2);

        // Non-owner cannot define a board.
        let non_owner_res = ws.define_board(&worker(1), def.clone(), now + 2);
        prop_assert_eq!(non_owner_res, Err(SurfaceError::NotPermitted));
        prop_assert_eq!(ws.revision(), 2);

        // Zero lease is rejected and audited without advancing revision.
        let mut zero_lease = def.clone();
        zero_lease.claim_lease_secs = 0;
        let zero_res = ws.define_board(&actor, zero_lease, now + 3);
        prop_assert_eq!(zero_res, Err(SurfaceError::BadDefinition));
        prop_assert_eq!(ws.revision(), 2);

        // Closing state equal to first state is rejected.
        let mut close_first = def.clone();
        close_first.closing_states = vec!["todo".to_owned()];
        prop_assert_eq!(
            ws.define_board(&actor, close_first, now + 4),
            Err(SurfaceError::BadDefinition)
        );

        // Closing state not in states is rejected.
        let mut unknown_close = def.clone();
        unknown_close.closing_states = vec!["ghost".to_owned()];
        prop_assert_eq!(
            ws.define_board(&actor, unknown_close, now + 5),
            Err(SurfaceError::BadDefinition)
        );

        // Duplicate state is rejected.
        let mut dup_state = def;
        dup_state.states.push("todo".to_owned());
        prop_assert_eq!(
            ws.define_board(&actor, dup_state, now + 6),
            Err(SurfaceError::BadDefinition)
        );

        let last_event = ws.events().last();
        prop_assert!(last_event.is_some());
        if let Some(ev) = last_event {
            prop_assert_eq!(ev.kind.as_str(), EVENT_BOARD_DEFINE);
            prop_assert_eq!(ev.outcome.as_str(), "refused:bad_definition");
        }
    }

    #[test]
    fn item_claim_contention_move_and_lease_expiry_restores_state(
        title in "[A-Za-z0-9][A-Za-z0-9 _-]{0,30}",
        priority in arb_priority(),
        lease in 1_u64..=3_600,
        start_time in 1_000_u64..=10_000_000,
    ) {
        let registry = make_registry();
        let mut ws = WorkSurfaces::new(WORLD);
        let mut def = BoardDefinition::starter("sprint");
        def.claim_lease_secs = lease;
        let Ok(_) = ws.define_board(&owner(), def, start_time) else {
            return Err(TestCaseError::fail("define_board should succeed"));
        };

        let w1 = worker(1);
        let w2 = worker(2);
        let draft = ItemDraft {
            title: title.clone(),
            description: String::new(),
            priority,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let Ok(item_id) = ws.create_item(&registry, &w1, "sprint", draft, start_time) else {
            return Err(TestCaseError::fail("create_item should succeed"));
        };
        prop_assert_eq!(item_id, 1);

        // Claim with stale version fails with Stale carrying current version 1.
        let stale_res = ws.claim(&registry, &w1, "sprint", item_id, 0, start_time);
        prop_assert!(matches!(
            stale_res,
            Err(SurfaceError::Stale { seen: 0, current: 1, .. })
        ), "expected SurfaceError");

        // Claim with current version 1 succeeds.
        let Ok(claim) = ws.claim(&registry, &w1, "sprint", item_id, 1, start_time) else {
            return Err(TestCaseError::fail("claim should succeed"));
        };
        prop_assert_eq!(claim.epoch, 1);
        prop_assert_eq!(claim.expires_at, start_time.saturating_add(lease));
        prop_assert_eq!(claim.state_at_claim.as_str(), "todo");

        // Second worker is contended while lease is live.
        let contended = ws.claim(&registry, &w2, "sprint", item_id, 2, start_time);
        prop_assert_eq!(contended, Err(SurfaceError::Contended { holder: w1.clone() }));

        // Holder moves item from todo -> doing.
        let Ok(v_after_move) =
            ws.move_item(&registry, &w1, "sprint", item_id, "doing", 2, start_time)
        else {
            return Err(TestCaseError::fail("holder move_item should succeed"));
        };
        prop_assert_eq!(v_after_move, 3);

        // Moving to same state is rejected as BadState.
        prop_assert_eq!(
            ws.move_item(&registry, &w1, "sprint", item_id, "doing", 3, start_time),
            Err(SurfaceError::BadState)
        );

        // Participant cannot move into closing state ("done").
        prop_assert_eq!(
            ws.move_item(&registry, &w1, "sprint", item_id, "done", 3, start_time),
            Err(SurfaceError::NotPermitted)
        );

        // Expiry before deadline expires nothing.
        prop_assert!(ws.expire_claims(claim.expires_at - 1).is_empty());

        // Expiry at exact deadline restores state_at_claim ("todo") and is idempotent.
        let expired = ws.expire_claims(claim.expires_at);
        prop_assert_eq!(expired, vec![("sprint".to_owned(), item_id)]);
        prop_assert!(ws.expire_claims(claim.expires_at).is_empty());

        let Ok(view) = ws.board(&registry, &owner(), "sprint", claim.expires_at) else {
            return Err(TestCaseError::fail("owner board read should succeed"));
        };
        prop_assert_eq!(view.items.len(), 1);
        prop_assert_eq!(view.items[0].state.as_str(), "todo");
        prop_assert!(view.items[0].claim.is_none());
        prop_assert_eq!(view.items[0].version, 4);

        let last_event = ws.events().last();
        prop_assert!(last_event.is_some());
        if let Some(ev) = last_event {
            prop_assert_eq!(ev.kind.as_str(), EVENT_CLAIM_EXPIRE);
            prop_assert_eq!(ev.actor.as_str(), "host");
            prop_assert_eq!(ev.outcome.as_str(), "executed");
        }
    }

    #[test]
    fn claim_expiry_saturates_at_u64_max_and_title_length_boundary(
        lease in 1_u64..=10_000,
    ) {
        let registry = make_registry();
        let mut ws = WorkSurfaces::new(WORLD);
        let mut def = BoardDefinition::starter("sat");
        def.claim_lease_secs = lease;
        let Ok(_) = ws.define_board(&owner(), def, 0) else {
            return Err(TestCaseError::fail("define_board should succeed"));
        };

        // Title > MAX_TITLE_BYTES is rejected.
        let overlong = ItemDraft {
            title: "x".repeat(MAX_TITLE_BYTES + 1),
            ..ItemDraft::default()
        };
        prop_assert_eq!(
            ws.create_item(&registry, &owner(), "sat", overlong, 0),
            Err(SurfaceError::BadInput)
        );

        // Exact MAX_TITLE_BYTES is accepted.
        let exact = ItemDraft {
            title: "x".repeat(MAX_TITLE_BYTES),
            ..ItemDraft::default()
        };
        let Ok(item_id) = ws.create_item(&registry, &owner(), "sat", exact, 0) else {
            return Err(TestCaseError::fail("exact MAX_TITLE_BYTES title should succeed"));
        };

        // Claiming at u64::MAX saturates expires_at to u64::MAX without overflow.
        let Ok(claim) = ws.claim(&registry, &owner(), "sat", item_id, 1, u64::MAX) else {
            return Err(TestCaseError::fail("claim at u64::MAX should succeed"));
        };
        prop_assert_eq!(claim.expires_at, u64::MAX);
    }

    #[test]
    fn document_history_reconstruction_and_append_only_guard(
        ops in prop::collection::vec(arb_edit_op(), 1..=8),
        review in arb_review_state(),
    ) {
        let registry = make_registry();
        let mut ws = WorkSurfaces::new(WORLD);
        let doc_def = DocumentDefinition {
            name: "spec".to_owned(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        let Ok(_) = ws.define_document(&owner(), doc_def.clone(), BASE_TIME) else {
            return Err(TestCaseError::fail("define_document should succeed"));
        };

        let mut expected_snapshots = vec![String::new()];
        let mut current = String::new();
        let mut has_replace = false;

        for (idx, op) in ops.iter().enumerate() {
            let rev_before = idx as u64;
            let now = BASE_TIME + rev_before + 1;
            let Ok(new_rev) =
                ws.edit_document(&registry, &worker(1), "spec", op.clone(), rev_before, now)
            else {
                return Err(TestCaseError::fail("edit_document should succeed"));
            };
            prop_assert_eq!(new_rev, rev_before + 1);

            match op {
                EditOp::Append { text } => current.push_str(text),
                EditOp::Replace { text } => {
                    has_replace = true;
                    current.clone_from(text);
                }
            }
            expected_snapshots.push(current.clone());

            // Review succeeds at current revision, then next edit resets to Draft.
            let Ok(()) = ws.review_document(&registry, &worker(1), "spec", review, new_rev, now)
            else {
                return Err(TestCaseError::fail("review_document at current rev should succeed"));
            };
        }

        let total_revs = ops.len() as u64;
        let Ok(view) = ws.document(&registry, &worker(1), "spec", BASE_TIME + 100) else {
            return Err(TestCaseError::fail("document read should succeed"));
        };
        prop_assert_eq!(view.revision, total_revs);
        prop_assert_eq!(view.content.as_str(), current.as_str());
        prop_assert_eq!(view.history.len(), ops.len());

        // Every payload_hash is 64-char lowercase hex.
        for edit in &view.history {
            prop_assert_eq!(edit.payload_hash.len(), 64);
            prop_assert!(
                edit.payload_hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }

        // document_at rebuilds every historical revision 0..=total_revs exactly.
        for (rev, expected) in expected_snapshots.iter().enumerate() {
            let Ok(rebuilt) =
                ws.document_at(&registry, &worker(1), "spec", rev as u64, BASE_TIME + 100)
            else {
                return Err(TestCaseError::fail("document_at should succeed for valid rev"));
            };
            prop_assert_eq!(rebuilt.as_str(), expected.as_str());
        }

        // Revision beyond head is rejected with BadInput.
        prop_assert_eq!(
            ws.document_at(&registry, &worker(1), "spec", total_revs + 1, BASE_TIME + 100),
            Err(SurfaceError::BadInput)
        );

        // Stale edit against rev 0 reports all missed edits.
        let stale = ws.edit_document(
            &registry,
            &worker(1),
            "spec",
            EditOp::Append {
                text: "late".to_owned(),
            },
            0,
            BASE_TIME + 101,
        );
        match stale {
            Err(SurfaceError::StaleDecision(sd)) => {
                prop_assert_eq!(sd.decided_against, 0);
                prop_assert_eq!(sd.current, total_revs);
                prop_assert_eq!(sd.missed.len(), ops.len());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleDecision, got {other:?}"
                )));
            }
        }

        // Switching to AppendOnly fails with WrongModel iff any Replace occurred.
        let mut append_only_def = doc_def;
        append_only_def.conflict_model = ConflictModel::AppendOnly;
        let switch_res = ws.define_document(&owner(), append_only_def, BASE_TIME + 102);
        if has_replace {
            prop_assert_eq!(switch_res, Err(SurfaceError::WrongModel));
        } else {
            prop_assert_eq!(switch_res, Ok(2));
        }
    }

    #[test]
    fn catch_up_retention_diffs_vs_snapshot_and_auth_enforcement(
        retained in 0_usize..=6,
        item_count in 1_usize..=8,
        since in 0_u64..=10,
    ) {
        let registry = make_registry();
        let mut ws = WorkSurfaces::with_retention(WORLD, retained);
        let Ok(_) = ws.define_board(&owner(), BoardDefinition::starter("ops"), BASE_TIME) else {
            return Err(TestCaseError::fail("define_board should succeed"));
        };

        for idx in 0..item_count {
            let draft = ItemDraft {
                title: format!("task-{idx}"),
                ..ItemDraft::default()
            };
            let Ok(_) = ws.create_item(
                &registry,
                &owner(),
                "ops",
                draft,
                BASE_TIME + idx as u64 + 1,
            ) else {
                return Err(TestCaseError::fail("create_item should succeed"));
            };
        }

        let total_rev = ws.revision();
        prop_assert_eq!(total_rev, 1 + item_count as u64);
        let expected_pruned_through = total_rev.saturating_sub(retained as u64);
        let surface = SurfaceId::Board("ops".to_owned());

        let Ok(catch_up) = ws.catch_up(&registry, &owner(), &surface, since, BASE_TIME + 50) else {
            return Err(TestCaseError::fail("owner catch_up should succeed"));
        };
        if since >= expected_pruned_through {
            match catch_up {
                CatchUp::Diffs { through, changes } => {
                    prop_assert_eq!(through, total_rev);
                    for pair in changes.windows(2) {
                        prop_assert!(pair[0].rev < pair[1].rev);
                    }
                    for ch in &changes {
                        prop_assert!(ch.rev > since);
                        prop_assert_eq!(&ch.surface, &surface);
                    }
                    let expected_len = total_rev.saturating_sub(since) as usize;
                    prop_assert_eq!(changes.len(), expected_len);
                }
                CatchUp::Snapshot { .. } => {
                    return Err(TestCaseError::fail("expected Diffs when since >= pruned_through"));
                }
            }
        } else {
            match catch_up {
                CatchUp::Snapshot { through, view } => {
                    prop_assert_eq!(through, total_rev);
                    match view {
                        SurfaceView::Board(board) => {
                            prop_assert_eq!(board.items.len(), item_count);
                        }
                        SurfaceView::Document(_) => {
                            return Err(TestCaseError::fail("expected Board snapshot"));
                        }
                    }
                }
                CatchUp::Diffs { .. } => {
                    return Err(TestCaseError::fail("expected Snapshot when since < pruned_through"));
                }
            }
        }

        // SurfaceActor::Host cannot read via catch_up; refusal is audited.
        let host_res = ws.catch_up(&registry, &SurfaceActor::Host, &surface, 0, BASE_TIME + 51);
        prop_assert_eq!(host_res, Err(SurfaceError::NotPermitted));
        if let Some(ev) = ws.events().last() {
            prop_assert_eq!(ev.kind.as_str(), EVENT_SURFACE_READ);
            prop_assert_eq!(ev.outcome.as_str(), "refused:not_permitted");
        }

        // Ungranted agent is refused with UngrantedRole.
        let rogue = SurfaceActor::agent(make_agent(99), "participant");
        prop_assert_eq!(
            ws.catch_up(&registry, &rogue, &surface, 0, BASE_TIME + 52),
            Err(SurfaceError::UngrantedRole)
        );
    }

    #[test]
    fn surface_types_json_roundtrip(
        name in arb_name(),
        title in arb_non_empty_text(),
        priority in arb_priority(),
        review in arb_review_state(),
        op in arb_edit_op(),
        rev in 1_u64..=10_000,
        at in 0_u64..=10_000_000,
    ) {
        let board_def = BoardDefinition::starter(&name);
        let Ok(json) = serde_json::to_string(&board_def) else {
            return Err(TestCaseError::fail("BoardDefinition serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<BoardDefinition>(&json) else {
            return Err(TestCaseError::fail("BoardDefinition deserialize failed"));
        };
        prop_assert_eq!(board_def, decoded);

        let item = TaskItem {
            id: 1,
            title,
            description: String::new(),
            state: "todo".to_owned(),
            creator: owner(),
            priority,
            blocked_by: BTreeSet::new(),
            artifacts: vec!["art-1".to_owned()],
            claim: Some(Claim {
                holder: worker(1),
                epoch: 1,
                expires_at: at.saturating_add(60),
                state_at_claim: "todo".to_owned(),
            }),
            claim_epoch: 1,
            version: 2,
        };
        let Ok(item_json) = serde_json::to_string(&item) else {
            return Err(TestCaseError::fail("TaskItem serialize failed"));
        };
        let Ok(item_dec) = serde_json::from_str::<TaskItem>(&item_json) else {
            return Err(TestCaseError::fail("TaskItem deserialize failed"));
        };
        prop_assert_eq!(item, item_dec);

        let change = SurfaceChange {
            rev,
            surface: SurfaceId::Document(name.clone()),
            diff: SemanticDiff::ReviewChanged { review },
            actor: worker(1),
            at,
        };
        let Ok(ch_json) = serde_json::to_string(&change) else {
            return Err(TestCaseError::fail("SurfaceChange serialize failed"));
        };
        let Ok(ch_dec) = serde_json::from_str::<SurfaceChange>(&ch_json) else {
            return Err(TestCaseError::fail("SurfaceChange deserialize failed"));
        };
        prop_assert_eq!(change, ch_dec);

        let event = SurfaceEvent {
            kind: EVENT_BOARD_DEFINE.to_owned(),
            world: WORLD.to_owned(),
            surface: SurfaceId::Board(name),
            item: Some(1),
            actor: "owner:owner".to_owned(),
            outcome: "executed".to_owned(),
            at,
        };
        let Ok(ev_json) = serde_json::to_string(&event) else {
            return Err(TestCaseError::fail("SurfaceEvent serialize failed"));
        };
        let Ok(ev_dec) = serde_json::from_str::<SurfaceEvent>(&ev_json) else {
            return Err(TestCaseError::fail("SurfaceEvent deserialize failed"));
        };
        prop_assert_eq!(event, ev_dec);

        let Ok(op_json) = serde_json::to_string(&op) else {
            return Err(TestCaseError::fail("EditOp serialize failed"));
        };
        let Ok(op_dec) = serde_json::from_str::<EditOp>(&op_json) else {
            return Err(TestCaseError::fail("EditOp deserialize failed"));
        };
        prop_assert_eq!(op, op_dec);

        // BoardPermissions default has all flags false.
        let perms = BoardPermissions::default();
        prop_assert!(!perms.read && !perms.create && !perms.claim && !perms.move_items && !perms.close);
    }
}
