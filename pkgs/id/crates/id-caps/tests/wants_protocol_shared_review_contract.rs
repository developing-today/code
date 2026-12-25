//! Contract tests pinning `id_caps::shared_review` (#10053, parent #6302)
//! against `WANTS_PROTOCOL.md`.
//!
//! `pkgs/id/crates/id-caps/src/shared_review.rs` is publicly exported by
//! `id-caps` while `WANTS_PROTOCOL.md` currently has zero mentions of
//! `shared_review`, `SharedEditQueue`, `surface_delta`,
//! `surface_refusal_digests`, `SurfaceSpend`, or `SpendCharger`. These
//! contract tests pin the wire constants, error codes, `SharedOp` metadata,
//! one-shot owner approval/denial/expiry semantics, refusal digest thresholds
//! and fix rendering, and audit-keyed quota attribution/charging.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::visitor_summary;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::shared_review::{
    DecideError, NOT_PERMITTED, OfferRefusal, SURFACE_ACT_CHARGE, SharedDecision, SharedEditQueue,
    SharedOp, SpendCharger, SurfacePermissionEdit, SurfaceSpend, requesting_agents, surface_delta,
    surface_refusal_digests,
};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, EVENT_DOCUMENT_EDIT, EVENT_DOCUMENT_REVIEW,
    EVENT_ITEM_CLAIM, EVENT_ITEM_CREATE, EVENT_ITEM_MOVE, EditOp, ItemDraft, ReviewState,
    SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};

type TestResult = Result<(), Box<dyn Error>>;

const WORLD: &str = "studio";
const OWNER: &str = "owner";
const BOARD: &str = "work";
const DOC: &str = "notes";
const T0: u64 = 1_800_000_000;

fn agent_id(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn agent_hex(byte: u8) -> String {
    agent_id(byte).to_hex()
}

fn actor(byte: u8, role: &str) -> SurfaceActor {
    SurfaceActor::agent(agent_id(byte), role)
}

fn owner_actor() -> SurfaceActor {
    SurfaceActor::owner(OWNER)
}

fn draft(title: &str) -> ItemDraft {
    ItemDraft {
        title: String::from(title),
        ..ItemDraft::default()
    }
}

fn open_ledger(byte: u8, world: &str, role: &str, tool_calls: u64) -> AgentQuotaLedger {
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

fn setup_world() -> Result<(RoleRegistry, WorkSurfaces), String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    for (byte, role) in [
        (1, "participant"),
        (2, "participant"),
        (3, "archivist-editor"),
        (5, "observer"),
    ] {
        if let Err(err) = registry.grant(role, agent_id(byte), OWNER, T0).decision {
            return Err(format!("grant {role} failed: {err:?}"));
        }
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    surfaces
        .define_board(&owner_actor(), BoardDefinition::starter(BOARD), T0)
        .map_err(|err| format!("define_board failed: {err:?}"))?;
    surfaces
        .define_document(
            &owner_actor(),
            DocumentDefinition {
                name: String::from(DOC),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .map_err(|err| format!("define_document failed: {err:?}"))?;
    Ok((registry, surfaces))
}

fn current_item_version(
    surfaces: &mut WorkSurfaces,
    registry: &RoleRegistry,
    item_id: u64,
) -> Result<u64, String> {
    let board = surfaces
        .board(registry, &owner_actor(), BOARD, T0)
        .map_err(|err| format!("board read failed: {err:?}"))?;
    board
        .items
        .iter()
        .find(|item| item.id == item_id)
        .map(|item| item.version)
        .ok_or_else(|| format!("missing item {item_id}"))
}

#[test]
fn constants_error_codes_and_shared_op_accessors() {
    assert_eq!(NOT_PERMITTED, "refused:not_permitted");
    assert_eq!(
        SURFACE_ACT_CHARGE,
        Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        }
    );

    assert_eq!(OfferRefusal::NotAnAgent.code(), "not_an_agent");
    assert_eq!(OfferRefusal::QueueingOff.code(), "queueing_off");
    assert_eq!(
        OfferRefusal::NotACeilingRefusal.code(),
        "not_a_ceiling_refusal"
    );
    assert_eq!(
        OfferRefusal::AlreadyHeld { request_id: 1 }.code(),
        "already_held"
    );

    assert_eq!(DecideError::NotPending.code(), "not_pending");
    assert_eq!(DecideError::Expired.code(), "expired");
    assert_eq!(
        DecideError::NotOwner {
            owner: String::from(OWNER),
        }
        .code(),
        "not_owner"
    );

    let create_op = SharedOp::Create {
        board: String::from(BOARD),
        draft: draft("x"),
    };
    assert_eq!(create_op.event_kind(), EVENT_ITEM_CREATE);
    assert_eq!(create_op.surface(), SurfaceId::Board(String::from(BOARD)));
    assert_eq!(create_op.item(), None);

    let move_op = SharedOp::Move {
        board: String::from(BOARD),
        item: 7,
        to: String::from("doing"),
        seen_version: 1,
    };
    assert_eq!(move_op.event_kind(), EVENT_ITEM_MOVE);
    assert_eq!(move_op.surface(), SurfaceId::Board(String::from(BOARD)));
    assert_eq!(move_op.item(), Some(7));

    let edit_op = SharedOp::Edit {
        document: String::from(DOC),
        edit: EditOp::Append {
            text: String::from("line"),
        },
        decided_against: 0,
    };
    assert_eq!(edit_op.event_kind(), EVENT_DOCUMENT_EDIT);
    assert_eq!(edit_op.surface(), SurfaceId::Document(String::from(DOC)));
    assert_eq!(edit_op.item(), None);

    let review_op = SharedOp::Review {
        document: String::from(DOC),
        review: ReviewState::Approved,
        reviewed_revision: 1,
    };
    assert_eq!(review_op.event_kind(), EVENT_DOCUMENT_REVIEW);
    assert_eq!(review_op.surface(), SurfaceId::Document(String::from(DOC)));
    assert_eq!(review_op.item(), None);
}

#[test]
fn surface_delta_matches_visitor_summary_and_window_bounds() -> TestResult {
    let (registry, mut surfaces) = setup_world()?;
    let item = surfaces
        .create_item(
            &registry,
            &actor(1, "participant"),
            BOARD,
            draft("alpha"),
            T0 + 10,
        )
        .map_err(|err| format!("create_item failed: {err:?}"))?;
    let ver = current_item_version(&mut surfaces, &registry, item)?;
    surfaces
        .claim(
            &registry,
            &actor(1, "participant"),
            BOARD,
            item,
            ver,
            T0 + 11,
        )
        .map_err(|err| format!("claim failed: {err:?}"))?;
    let _ = surfaces.create_item(
        &registry,
        &actor(5, "observer"),
        BOARD,
        draft("blocked"),
        T0 + 12,
    );

    let delta = surface_delta(&surfaces, Some(T0 + 5), T0 + 20);
    assert_eq!(
        delta,
        visitor_summary(surfaces.events(), Some(T0 + 5), T0 + 20)
    );
    let board_delta = delta
        .surfaces
        .get(&SurfaceId::Board(String::from(BOARD)))
        .ok_or("expected board delta")?;
    assert_eq!(board_delta.executed.get(EVENT_ITEM_CREATE), Some(&1));
    assert_eq!(board_delta.executed.get(EVENT_ITEM_CLAIM), Some(&1));
    assert_eq!(board_delta.refused, 1);

    let quiet = surface_delta(&surfaces, Some(T0 + 20), T0 + 30);
    assert!(quiet.is_quiet());
    Ok(())
}

#[test]
fn shared_edit_queue_offer_approve_deny_expire_and_no_ceiling_drift() -> TestResult {
    let (registry, mut surfaces) = setup_world()?;
    let mut queue = SharedEditQueue::new(600);
    let editor = actor(3, "archivist-editor");
    let role_before = registry
        .record("archivist-editor")
        .ok_or("missing archivist-editor role")?
        .clone();
    let board_before = surfaces
        .board(&registry, &owner_actor(), BOARD, T0)
        .map_err(|err| format!("board read failed: {err:?}"))?
        .definition;

    let op = SharedOp::Create {
        board: String::from(BOARD),
        draft: draft("needs approval"),
    };
    assert_eq!(
        surfaces.create_item(&registry, &editor, BOARD, draft("needs approval"), T0 + 1,),
        Err(SurfaceError::NotPermitted)
    );

    assert_eq!(
        queue.offer(
            &surfaces,
            &registry,
            OWNER,
            &owner_actor(),
            op.clone(),
            T0 + 1
        ),
        Err(OfferRefusal::NotAnAgent)
    );
    assert_eq!(
        queue.offer(
            &surfaces,
            &registry,
            OWNER,
            &editor,
            SharedOp::Create {
                board: String::from("other-board"),
                draft: draft("x"),
            },
            T0 + 1,
        ),
        Err(OfferRefusal::NotACeilingRefusal)
    );

    let id = queue
        .offer(&surfaces, &registry, OWNER, &editor, op.clone(), T0 + 1)
        .map_err(|err| format!("offer failed: {err:?}"))?;
    assert_eq!(
        queue.offer(&surfaces, &registry, OWNER, &editor, op, T0 + 1),
        Err(OfferRefusal::AlreadyHeld { request_id: id })
    );

    // Observer has queueing off.
    let observer = actor(5, "observer");
    let _ = surfaces.create_item(&registry, &observer, BOARD, draft("obs"), T0 + 2);
    assert_eq!(
        queue.offer(
            &surfaces,
            &registry,
            OWNER,
            &observer,
            SharedOp::Create {
                board: String::from(BOARD),
                draft: draft("obs"),
            },
            T0 + 2,
        ),
        Err(OfferRefusal::QueueingOff)
    );

    // Non-owner cannot approve; owner approval executes once without editing role/board.
    assert_eq!(
        queue.approve(id, "mallory", &mut surfaces, &registry, T0 + 3),
        Err(DecideError::NotOwner {
            owner: String::from(OWNER),
        })
    );
    let inner = queue
        .approve(id, OWNER, &mut surfaces, &registry, T0 + 3)
        .map_err(|err| format!("approve failed: {err:?}"))?;
    let created_item = inner.map_err(|err| format!("inner create failed: {err:?}"))?;
    let last_event = surfaces
        .events()
        .last()
        .ok_or("expected executed surface event")?;
    assert_eq!(last_event.actor, "owner:owner");
    assert_eq!(last_event.outcome, "executed");
    assert_eq!(last_event.item, Some(created_item));

    assert_eq!(
        queue.approve(id, OWNER, &mut surfaces, &registry, T0 + 4),
        Err(DecideError::NotPending)
    );
    assert_eq!(
        surfaces.create_item(&registry, &editor, BOARD, draft("again"), T0 + 5),
        Err(SurfaceError::NotPermitted)
    );
    assert_eq!(registry.record("archivist-editor"), Some(&role_before));
    assert_eq!(
        surfaces
            .board(&registry, &owner_actor(), BOARD, T0 + 5)
            .map_err(|err| format!("board read failed: {err:?}"))?
            .definition,
        board_before
    );

    // Batch expire resolves due requests; deny resolves without executing.
    let exp_id = queue
        .offer(
            &surfaces,
            &registry,
            OWNER,
            &editor,
            SharedOp::Create {
                board: String::from(BOARD),
                draft: draft("again"),
            },
            T0 + 5,
        )
        .map_err(|err| format!("offer exp_id failed: {err:?}"))?;
    assert_eq!(queue.expire(T0 + 5 + 600), vec![exp_id]);

    let _ = surfaces.create_item(&registry, &editor, BOARD, draft("deny-me"), T0 + 700);
    let deny_id = queue
        .offer(
            &surfaces,
            &registry,
            OWNER,
            &editor,
            SharedOp::Create {
                board: String::from(BOARD),
                draft: draft("deny-me"),
            },
            T0 + 700,
        )
        .map_err(|err| format!("offer deny_id failed: {err:?}"))?;
    assert_eq!(queue.deny(deny_id, OWNER, T0 + 701), Ok(()));
    assert!(queue.pending().is_empty());
    assert_eq!(
        requesting_agents(queue.resolutions()),
        BTreeSet::from([agent_hex(3)])
    );
    Ok(())
}

#[test]
fn approved_document_edit_still_enforces_stale_revision_check() -> TestResult {
    let (registry, mut surfaces) = setup_world()?;
    let mut queue = SharedEditQueue::default();
    let editor = actor(3, "archivist-editor");
    let edit = EditOp::Append {
        text: String::from("proposed line"),
    };
    assert_eq!(
        surfaces.edit_document(&registry, &editor, DOC, edit.clone(), 0, T0 + 1),
        Err(SurfaceError::NotPermitted)
    );
    let id = queue
        .offer(
            &surfaces,
            &registry,
            OWNER,
            &editor,
            SharedOp::Edit {
                document: String::from(DOC),
                edit,
                decided_against: 0,
            },
            T0 + 1,
        )
        .map_err(|err| format!("offer edit failed: {err:?}"))?;

    // Advance the document revision before owner approves.
    surfaces
        .edit_document(
            &registry,
            &owner_actor(),
            DOC,
            EditOp::Append {
                text: String::from("concurrent line"),
            },
            0,
            T0 + 2,
        )
        .map_err(|err| format!("owner edit failed: {err:?}"))?;

    let outcome = queue
        .approve(id, OWNER, &mut surfaces, &registry, T0 + 3)
        .map_err(|err| format!("approve failed: {err:?}"))?;
    assert!(matches!(outcome, Err(SurfaceError::StaleDecision(_))));
    let resolution = queue
        .resolutions()
        .first()
        .ok_or("expected resolution entry")?;
    assert_eq!(
        resolution.decision,
        SharedDecision::Approved {
            executed: false,
            outcome: String::from("refused:stale_decision"),
        }
    );
    assert_eq!(resolution.executed_index, None);
    Ok(())
}

#[test]
fn surface_refusal_digests_threshold_and_permission_fix_rendering() -> TestResult {
    let (registry, mut surfaces) = setup_world()?;
    for i in 0..6 {
        let _ = surfaces.create_item(
            &registry,
            &actor(3, "archivist-editor"),
            BOARD,
            draft("x"),
            T0 + i,
        );
    }
    for i in 0..3 {
        let _ = surfaces.create_item(&registry, &actor(5, "observer"), BOARD, draft("y"), T0 + i);
    }

    let digests = surface_refusal_digests(surfaces.events(), &registry, T0);
    assert_eq!(digests.len(), 1);
    let first = &digests[0];
    assert_eq!(first.agent, agent_hex(3));
    assert_eq!(first.count, 6);
    assert_eq!(first.code, "not_permitted");
    assert_eq!(
        first.fix,
        Some(SurfacePermissionEdit {
            surface: SurfaceId::Board(String::from(BOARD)),
            role: String::from("archivist-editor"),
            permission: String::from("create"),
        })
    );
    let rendered = first.render();
    assert!(rendered.contains("give archivist-editor create on board work"));

    // A non-permission refusal (AlreadyClaimed) produces fix = None.
    let item = surfaces
        .create_item(
            &registry,
            &actor(1, "participant"),
            BOARD,
            draft("held"),
            T0 + 10,
        )
        .map_err(|err| format!("create_item failed: {err:?}"))?;
    let ver = current_item_version(&mut surfaces, &registry, item)?;
    surfaces
        .claim(
            &registry,
            &actor(1, "participant"),
            BOARD,
            item,
            ver,
            T0 + 11,
        )
        .map_err(|err| format!("claim failed: {err:?}"))?;
    for i in 0..10 {
        let _ = surfaces.claim(
            &registry,
            &actor(2, "participant"),
            BOARD,
            item,
            ver + 1,
            T0 + 12 + i,
        );
    }

    let later = surface_refusal_digests(surfaces.events(), &registry, T0 + 10);
    assert_eq!(later.len(), 1);
    assert_eq!(later[0].fix, None);
    assert!(later[0].render().ends_with("no role edit fixes this"));
    Ok(())
}

#[test]
fn surface_spend_and_spend_charger_attribution_handoff_and_idempotency() -> TestResult {
    let (registry, mut surfaces) = setup_world()?;
    let mut queue = SharedEditQueue::default();
    let a = actor(1, "participant");
    let b = actor(2, "participant");

    // Handoff: A creates, claims, releases (3); B claims, moves (2).
    let item = surfaces
        .create_item(&registry, &a, BOARD, draft("handoff"), T0 + 1)
        .map_err(|err| format!("create failed: {err:?}"))?;
    let ver = current_item_version(&mut surfaces, &registry, item)?;
    surfaces
        .claim(&registry, &a, BOARD, item, ver, T0 + 2)
        .map_err(|err| format!("claim A failed: {err:?}"))?;
    surfaces
        .release(&registry, &a, BOARD, item, T0 + 3)
        .map_err(|err| format!("release A failed: {err:?}"))?;
    let ver = current_item_version(&mut surfaces, &registry, item)?;
    surfaces
        .claim(&registry, &b, BOARD, item, ver, T0 + 4)
        .map_err(|err| format!("claim B failed: {err:?}"))?;
    let ver = current_item_version(&mut surfaces, &registry, item)?;
    surfaces
        .move_item(&registry, &b, BOARD, item, "doing", ver, T0 + 5)
        .map_err(|err| format!("move B failed: {err:?}"))?;

    // Approved above-ceiling edit is attributed to agent 3, not owner.
    let editor = actor(3, "archivist-editor");
    let _ = surfaces.create_item(&registry, &editor, BOARD, draft("held"), T0 + 6);
    let req_id = queue
        .offer(
            &surfaces,
            &registry,
            OWNER,
            &editor,
            SharedOp::Create {
                board: String::from(BOARD),
                draft: draft("held"),
            },
            T0 + 6,
        )
        .map_err(|err| format!("offer failed: {err:?}"))?;
    let approved = queue
        .approve(req_id, OWNER, &mut surfaces, &registry, T0 + 7)
        .map_err(|err| format!("approve failed: {err:?}"))?;
    approved.map_err(|err| format!("approved create failed: {err:?}"))?;

    // Owner's own create is charged to nobody.
    surfaces
        .create_item(&registry, &owner_actor(), BOARD, draft("owner-own"), T0 + 8)
        .map_err(|err| format!("owner create failed: {err:?}"))?;

    let spend =
        SurfaceSpend::from_audit(surfaces.events(), queue.resolutions(), SURFACE_ACT_CHARGE);
    assert_eq!(spend.agent(&agent_hex(1)).tool_calls, 3);
    assert_eq!(spend.agent(&agent_hex(2)).tool_calls, 2);
    assert_eq!(spend.agent(&agent_hex(3)).tool_calls, 1);
    assert_eq!(spend.role("participant").tool_calls, 5);
    assert_eq!(spend.role("archivist-editor").tool_calls, 1);
    assert_eq!(spend.charged.len(), 6);

    // SpendCharger charges once, reports exhausted axis and wrong-world/missing ledger.
    let mut ledgers = BTreeMap::from([
        (agent_hex(1), open_ledger(1, WORLD, "participant", 10)),
        (agent_hex(2), open_ledger(2, WORLD, "participant", 1)),
        (
            agent_hex(3),
            open_ledger(3, "other-world", "archivist-editor", 10),
        ),
    ]);
    let mut charger = SpendCharger::new();
    let unpaid = charger.charge(
        &surfaces,
        queue.resolutions(),
        &mut ledgers,
        SURFACE_ACT_CHARGE,
        T0 + 9,
    );
    assert_eq!(charger.cursor(), surfaces.events().len());
    assert_eq!(
        ledgers
            .get(&agent_hex(1))
            .map(|l| l.spend_at(T0 + 9).tool_calls),
        Some(3)
    );
    assert_eq!(
        ledgers
            .get(&agent_hex(2))
            .map(|l| l.spend_at(T0 + 9).tool_calls),
        Some(1)
    );
    let pairs: Vec<(&str, &str)> = unpaid
        .iter()
        .map(|u| (u.agent.as_str(), u.reason.as_str()))
        .collect();
    assert_eq!(pairs.len(), 2);
    assert!(pairs.contains(&(agent_hex(2).as_str(), "tool_calls")));
    assert!(pairs.contains(&(agent_hex(3).as_str(), "no_ledger")));

    // Re-running SpendCharger on the same audit log charges nothing twice.
    let second_pass = charger.charge(
        &surfaces,
        queue.resolutions(),
        &mut ledgers,
        SURFACE_ACT_CHARGE,
        T0 + 10,
    );
    assert!(second_pass.is_empty());
    assert_eq!(
        ledgers
            .get(&agent_hex(1))
            .map(|l| l.spend_at(T0 + 10).tool_calls),
        Some(3)
    );
    Ok(())
}
