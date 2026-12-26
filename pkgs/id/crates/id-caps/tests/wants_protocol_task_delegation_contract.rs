//! Contract tests for `id_caps::task_delegation` against `WANTS_PROTOCOL.md`.
//!
//! Tracks the drift gap where `task_delegation` (#10051, parent #6302) is a
//! public `id-caps` module defining agent-to-agent task assignment as world
//! state (`TaskDelegation`, `Assignee`, `Assignment`, `DelegationEvent`,
//! `DelegationError`, `delegation_board`, `TASK_ACT_CHARGE`) while
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` has zero mentions of
//! `task_delegation`.

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, EVENT_TASK_ASSIGN, EVENT_TASK_CLAIM,
    EVENT_TASK_CREATE, EVENT_TASK_EXPIRE, EVENT_TASK_OWNER_RELEASE, EVENT_TASK_TRANSITION,
    MAX_REASON_BYTES, TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, SurfaceError, WorkSurfaces};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const T0: u64 = 1_800_000_000;

fn ok_del<T>(res: Result<T, DelegationError>) -> Result<T, String> {
    res.map_err(|err| format!("unexpected DelegationError: {err:?} ({})", err.code()))
}

fn ok_surf<T>(res: Result<T, SurfaceError>) -> Result<T, String> {
    res.map_err(|err| format!("unexpected SurfaceError: {err:?} ({})", err.code()))
}

fn agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn actor(byte: u8, role: &str) -> SurfaceActor {
    SurfaceActor::agent(agent(byte), role)
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn make_ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        WORLD,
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

fn make_draft(title: &str) -> ItemDraft {
    ItemDraft {
        title: String::from(title),
        ..ItemDraft::default()
    }
}

fn setup() -> Result<(RoleRegistry, WorkSurfaces, TaskDelegation), String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let record = registry
        .record("participant")
        .ok_or_else(|| String::from("missing participant starter"))?;
    let mut reviewer = record.definition.clone();
    reviewer.name = String::from("reviewer");
    if registry.upsert(reviewer, "owner", T0).decision.is_err() {
        return Err(String::from("failed to upsert reviewer"));
    }
    for (byte, role) in [
        (1, "participant"),
        (2, "participant"),
        (3, "participant"),
        (4, "reviewer"),
        (5, "observer"),
    ] {
        if registry
            .grant(role, agent(byte), "owner", T0)
            .decision
            .is_err()
        {
            return Err(format!("failed to grant {role} to agent {byte}"));
        }
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    ok_surf(surfaces.define_board(&owner(), delegation_board(BOARD), T0))?;
    Ok((registry, surfaces, TaskDelegation::new(WORLD)))
}

fn item_version(
    surfaces: &mut WorkSurfaces,
    registry: &RoleRegistry,
    item: u64,
) -> Result<u64, String> {
    let view = ok_surf(surfaces.board(registry, &owner(), BOARD, T0))?;
    view.items
        .into_iter()
        .find(|entry| entry.id == item)
        .map(|entry| entry.version)
        .ok_or_else(|| format!("missing item {item}"))
}

#[test]
fn constants_starter_board_and_error_codes_match_contract() {
    assert_eq!(EVENT_TASK_CREATE, "task.create");
    assert_eq!(EVENT_TASK_ASSIGN, "task.assign");
    assert_eq!(EVENT_TASK_CLAIM, "task.claim");
    assert_eq!(EVENT_TASK_TRANSITION, "task.transition");
    assert_eq!(EVENT_TASK_OWNER_RELEASE, "task.owner_release");
    assert_eq!(EVENT_TASK_EXPIRE, "task.expire");
    assert_eq!(MAX_REASON_BYTES, 1024);
    assert_eq!(
        TASK_ACT_CHARGE,
        Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        }
    );
    assert_eq!(
        DELEGATION_STATES,
        ["open", "in-progress", "review", "done", "blocked"]
    );

    let board = delegation_board(BOARD);
    assert_eq!(board.states, DELEGATION_STATES);
    assert_eq!(board.closing_states, vec![String::from("done")]);
    assert!(
        board
            .roles
            .get("reviewer")
            .is_some_and(|p| p.close && p.claim)
    );
    assert!(
        board
            .roles
            .get("participant")
            .is_some_and(|p| p.create && !p.close)
    );
    assert!(
        board
            .roles
            .get("observer")
            .is_some_and(|p| p.read && !p.claim)
    );

    assert_eq!(DelegationError::UnknownRole.code(), "unknown_role");
    assert_eq!(
        DelegationError::AssigneeCannotClaim.code(),
        "assignee_cannot_claim"
    );
    assert_eq!(DelegationError::Unassigned.code(), "unassigned");
    assert_eq!(DelegationError::NotAssignee.code(), "not_assignee");
    assert_eq!(DelegationError::NotPermitted.code(), "not_permitted");
    assert_eq!(DelegationError::LedgerMismatch.code(), "ledger_mismatch");
    assert_eq!(DelegationError::NotOwner.code(), "not_owner");
    assert_eq!(DelegationError::BadReason.code(), "bad_reason");
    assert_eq!(DelegationError::from(SurfaceError::Closed).code(), "closed");
}

#[test]
fn create_assigns_world_state_without_granting_authority_and_validates_assignee() -> TestResult {
    let (registry, mut surfaces, mut tasks) = setup()?;
    let grants_before: Vec<_> = registry.list_grants().into_iter().cloned().collect();
    let mut l1 = make_ledger(1, "participant", 10);

    let item = ok_del(tasks.create(
        &mut surfaces,
        &registry,
        &actor(1, "participant"),
        Some(&mut l1),
        BOARD,
        make_draft("index archive"),
        Assignee::role("reviewer"),
        T0,
    ))?;
    let assignment = tasks
        .assignment(BOARD, item)
        .ok_or_else(|| String::from("expected assignment"))?;
    assert_eq!(assignment.assignee, Assignee::role("reviewer"));
    assert_eq!(assignment.assignee.acting_role(), "reviewer");
    assert_eq!(assignment.assigned_by, actor(1, "participant"));
    assert!(assignment.claimant.is_none());
    assert_eq!(l1.spend_at(T0), TASK_ACT_CHARGE);

    // Assigner cannot claim under its own role or an ungranted role.
    let v = item_version(&mut surfaces, &registry, item)?;
    assert_eq!(
        tasks.claim(
            &mut surfaces,
            &registry,
            &actor(1, "participant"),
            Some(&mut l1),
            BOARD,
            item,
            v,
            T0 + 1,
        ),
        Err(DelegationError::NotAssignee)
    );
    assert_eq!(
        tasks.claim(
            &mut surfaces,
            &registry,
            &actor(1, "reviewer"),
            Some(&mut l1),
            BOARD,
            item,
            v,
            T0 + 1,
        ),
        Err(DelegationError::Surface(SurfaceError::UngrantedRole))
    );
    let grants_after: Vec<_> = registry.list_grants().into_iter().cloned().collect();
    assert_eq!(grants_before, grants_after);

    // Invalid assignees are refused with zero charge.
    assert_eq!(
        tasks.create(
            &mut surfaces,
            &registry,
            &actor(1, "participant"),
            Some(&mut l1),
            BOARD,
            make_draft("observer cannot claim"),
            Assignee::role("observer"),
            T0 + 2,
        ),
        Err(DelegationError::AssigneeCannotClaim)
    );
    assert_eq!(
        tasks.create(
            &mut surfaces,
            &registry,
            &actor(1, "participant"),
            Some(&mut l1),
            BOARD,
            make_draft("unknown role"),
            Assignee::role("ghost"),
            T0 + 2,
        ),
        Err(DelegationError::UnknownRole)
    );
    assert_eq!(
        tasks.create(
            &mut surfaces,
            &registry,
            &actor(1, "participant"),
            Some(&mut l1),
            BOARD,
            make_draft("bad hex"),
            Assignee::Agent {
                agent: String::from("NOT-VALID-HEX"),
                role: String::from("participant"),
            },
            T0 + 2,
        ),
        Err(DelegationError::NotAssignee)
    );
    assert_eq!(l1.spend_at(T0 + 2), TASK_ACT_CHARGE);
    Ok(())
}

#[test]
fn ledger_ownership_exhaustion_owner_release_and_timeout_expiry() -> TestResult {
    let (registry, mut surfaces, mut tasks) = setup()?;
    let mut l2 = make_ledger(2, "participant", 2);
    let mut l3 = make_ledger(3, "participant", 10);

    let a = ok_del(tasks.create(
        &mut surfaces,
        &registry,
        &owner(),
        None,
        BOARD,
        make_draft("named task"),
        Assignee::Agent {
            agent: agent(2).to_hex(),
            role: String::from("participant"),
        },
        T0,
    ))?;
    let b = ok_del(tasks.create(
        &mut surfaces,
        &registry,
        &owner(),
        None,
        BOARD,
        make_draft("role task"),
        Assignee::role("participant"),
        T0,
    ))?;

    // Wrong ledger is refused without charging.
    let va = item_version(&mut surfaces, &registry, a)?;
    assert_eq!(
        tasks.claim(
            &mut surfaces,
            &registry,
            &actor(2, "participant"),
            Some(&mut l3),
            BOARD,
            a,
            va,
            T0,
        ),
        Err(DelegationError::LedgerMismatch)
    );
    assert_eq!(l3.spend_at(T0), Quota::zero());

    // Agent 2 claims both tasks, exhausting its 2-call quota.
    for item in [a, b] {
        let v = item_version(&mut surfaces, &registry, item)?;
        ok_del(tasks.claim(
            &mut surfaces,
            &registry,
            &actor(2, "participant"),
            Some(&mut l2),
            BOARD,
            item,
            v,
            T0 + 1,
        ))?;
    }
    let vb = item_version(&mut surfaces, &registry, b)?;
    assert!(matches!(
        tasks.transition(
            &mut surfaces,
            &registry,
            &actor(2, "participant"),
            Some(&mut l2),
            BOARD,
            b,
            "in-progress",
            vb,
            T0 + 2,
        ),
        Err(DelegationError::QuotaExhausted(_))
    ));

    // Owner release requires owner actor and non-blank reason <= MAX_REASON_BYTES.
    assert_eq!(
        tasks.owner_release(
            &mut surfaces,
            &registry,
            &actor(3, "participant"),
            BOARD,
            a,
            "take",
            T0 + 3
        ),
        Err(DelegationError::NotOwner)
    );
    assert_eq!(
        tasks.owner_release(&mut surfaces, &registry, &owner(), BOARD, a, "   ", T0 + 3),
        Err(DelegationError::BadReason)
    );
    ok_del(tasks.owner_release(
        &mut surfaces,
        &registry,
        &owner(),
        BOARD,
        a,
        "claimant out of quota",
        T0 + 3,
    ))?;
    assert!(
        tasks
            .assignment(BOARD, a)
            .is_some_and(|asgn| asgn.claimant.is_none())
    );
    let release_ev = tasks
        .events()
        .last()
        .ok_or_else(|| String::from("expected release event"))?;
    assert_eq!(release_ev.kind, EVENT_TASK_OWNER_RELEASE);
    assert_eq!(release_ev.note.as_deref(), Some("claimant out of quota"));
    assert!(release_ev.claimant.is_some());

    // Lease expiry clears claimant on task b and logs EVENT_TASK_EXPIRE.
    let lease = delegation_board(BOARD).claim_lease_secs;
    let expired = tasks.expire(&mut surfaces, T0 + 1 + lease);
    assert_eq!(expired, vec![(String::from(BOARD), b)]);
    assert_eq!(
        tasks.events().last().map(|e| e.kind.as_str()),
        Some(EVENT_TASK_EXPIRE)
    );
    assert!(
        tasks
            .assignment(BOARD, b)
            .is_some_and(|asgn| asgn.claimant.is_none())
    );
    Ok(())
}

#[test]
fn full_lifecycle_handoff_to_reviewer_and_closed_reassignment_refusal() -> TestResult {
    let (registry, mut surfaces, mut tasks) = setup()?;
    let mut l1 = make_ledger(1, "participant", 20);
    let mut l2 = make_ledger(2, "participant", 20);
    let mut l4 = make_ledger(4, "reviewer", 20);

    let item = ok_del(tasks.create(
        &mut surfaces,
        &registry,
        &actor(1, "participant"),
        Some(&mut l1),
        BOARD,
        make_draft("ship patch"),
        Assignee::role("participant"),
        T0,
    ))?;
    let v = item_version(&mut surfaces, &registry, item)?;
    ok_del(tasks.claim(
        &mut surfaces,
        &registry,
        &actor(2, "participant"),
        Some(&mut l2),
        BOARD,
        item,
        v,
        T0 + 1,
    ))?;
    let v = item_version(&mut surfaces, &registry, item)?;
    let v = ok_del(tasks.transition(
        &mut surfaces,
        &registry,
        &actor(2, "participant"),
        Some(&mut l2),
        BOARD,
        item,
        "review",
        v,
        T0 + 2,
    ))?;
    // Participant cannot close; owner releases and participant reassigns to reviewer.
    assert!(
        tasks
            .transition(
                &mut surfaces,
                &registry,
                &actor(2, "participant"),
                Some(&mut l2),
                BOARD,
                item,
                "done",
                v,
                T0 + 3,
            )
            .is_err()
    );
    ok_del(tasks.owner_release(
        &mut surfaces,
        &registry,
        &owner(),
        BOARD,
        item,
        "ready for reviewer",
        T0 + 3,
    ))?;
    ok_del(tasks.assign(
        &mut surfaces,
        &registry,
        &actor(1, "participant"),
        Some(&mut l1),
        BOARD,
        item,
        Assignee::role("reviewer"),
        T0 + 4,
    ))?;
    let v = item_version(&mut surfaces, &registry, item)?;
    ok_del(tasks.claim(
        &mut surfaces,
        &registry,
        &actor(4, "reviewer"),
        Some(&mut l4),
        BOARD,
        item,
        v,
        T0 + 5,
    ))?;
    let v = item_version(&mut surfaces, &registry, item)?;
    ok_del(tasks.transition(
        &mut surfaces,
        &registry,
        &actor(4, "reviewer"),
        Some(&mut l4),
        BOARD,
        item,
        "done",
        v,
        T0 + 6,
    ))?;

    // Reassigning a closed task is refused with NotPermitted.
    assert_eq!(
        tasks.assign(
            &mut surfaces,
            &registry,
            &actor(1, "participant"),
            Some(&mut l1),
            BOARD,
            item,
            Assignee::role("participant"),
            T0 + 7,
        ),
        Err(DelegationError::NotPermitted)
    );
    // Each actor paid only for its own executed acts.
    assert_eq!(l1.spend_at(T0 + 7).tool_calls, 2);
    assert_eq!(l2.spend_at(T0 + 7).tool_calls, 2);
    assert_eq!(l4.spend_at(T0 + 7).tool_calls, 2);
    Ok(())
}
