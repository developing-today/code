//! Contract tests for `id_caps::work_surfaces` against `WANTS_PROTOCOL.md`.
//!
//! Tracks the drift gap where `work_surfaces` (#10049, #10050, parent #6302) is
//! a public `id-caps` module defining shared task boards, shared documents,
//! checked-version claims/moves, lease expiry, role-gated authority, audit
//! events, and diff/snapshot catch-up while
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` has zero mentions of
//! `work_surfaces`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, CatchUp, ConflictModel, DEFAULT_RETAINED_CHANGES,
    DocumentDefinition, DocumentPermissions, EVENT_BOARD_DEFINE, EVENT_CLAIM_EXPIRE,
    EVENT_DOCUMENT_DEFINE, EVENT_DOCUMENT_EDIT, EVENT_DOCUMENT_REVIEW, EVENT_ITEM_CLAIM,
    EVENT_ITEM_CREATE, EVENT_ITEM_MOVE, EVENT_ITEM_RELEASE, EVENT_SURFACE_READ, EditOp, ItemDraft,
    MAX_DESCRIPTION_BYTES, MAX_DOCUMENT_BYTES, MAX_TITLE_BYTES, Priority, ReviewState,
    SemanticDiff, StaleDecision, SurfaceActor, SurfaceError, SurfaceId, SurfaceView, TaskItem,
    WorkSurfaces,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn ok_or_err<T>(res: Result<T, SurfaceError>) -> Result<T, String> {
    res.map_err(|err| format!("unexpected SurfaceError: {err:?} ({})", err.code()))
}

fn agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn worker(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(agent(byte), "participant")
}

fn observer() -> SurfaceActor {
    SurfaceActor::agent(agent(3), "observer")
}

fn reviewer() -> SurfaceActor {
    SurfaceActor::agent(agent(4), "reviewer")
}

fn build_registry() -> Result<RoleRegistry, String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let record = registry
        .record("participant")
        .ok_or_else(|| String::from("missing participant starter role"))?;
    let mut reviewer_def = record.definition.clone();
    reviewer_def.name = String::from("reviewer");
    if registry.upsert(reviewer_def, "owner", T0).decision.is_err() {
        return Err(String::from("failed to upsert reviewer role"));
    }
    for (byte, role) in [
        (1, "participant"),
        (2, "participant"),
        (3, "observer"),
        (4, "reviewer"),
    ] {
        if registry
            .grant(role, agent(byte), "owner", T0)
            .decision
            .is_err()
        {
            return Err(format!("failed to grant role {role} to agent {byte}"));
        }
    }
    Ok(registry)
}

fn build_surfaces() -> Result<WorkSurfaces, String> {
    let mut surfaces = WorkSurfaces::new(WORLD);
    let board_ver = ok_or_err(surfaces.define_board(
        &owner(),
        BoardDefinition::starter("work"),
        T0,
    ))?;
    if board_ver != 1 {
        return Err(format!("expected board version 1, got {board_ver}"));
    }
    let doc_ver = ok_or_err(surfaces.define_document(
        &owner(),
        DocumentDefinition {
            name: String::from("notes"),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([
                (
                    String::from("participant"),
                    DocumentPermissions {
                        read: true,
                        edit: true,
                        review: false,
                    },
                ),
                (
                    String::from("reviewer"),
                    DocumentPermissions {
                        read: true,
                        edit: false,
                        review: true,
                    },
                ),
            ]),
        },
        T0,
    ))?;
    if doc_ver != 1 {
        return Err(format!("expected document version 1, got {doc_ver}"));
    }
    Ok(surfaces)
}

fn find_item(
    surfaces: &mut WorkSurfaces,
    registry: &RoleRegistry,
    id: u64,
) -> Result<TaskItem, String> {
    let view = ok_or_err(surfaces.board(registry, &owner(), "work", T0))?;
    view.items
        .into_iter()
        .find(|item| item.id == id)
        .ok_or_else(|| format!("missing item {id}"))
}

#[test]
fn constants_and_error_codes_match_wire_contract() {
    assert_eq!(EVENT_BOARD_DEFINE, "surface.board.define");
    assert_eq!(EVENT_ITEM_CREATE, "surface.item.create");
    assert_eq!(EVENT_ITEM_CLAIM, "surface.item.claim");
    assert_eq!(EVENT_ITEM_MOVE, "surface.item.move");
    assert_eq!(EVENT_ITEM_RELEASE, "surface.item.release");
    assert_eq!(EVENT_CLAIM_EXPIRE, "surface.item.claim_expire");
    assert_eq!(EVENT_DOCUMENT_DEFINE, "surface.document.define");
    assert_eq!(EVENT_DOCUMENT_EDIT, "surface.document.edit");
    assert_eq!(EVENT_DOCUMENT_REVIEW, "surface.document.review");
    assert_eq!(EVENT_SURFACE_READ, "surface.read");

    assert_eq!(MAX_TITLE_BYTES, 200);
    assert_eq!(MAX_DESCRIPTION_BYTES, 8 * 1024);
    assert_eq!(MAX_DOCUMENT_BYTES, 256 * 1024);
    assert_eq!(DEFAULT_RETAINED_CHANGES, 1024);

    assert_eq!(SurfaceError::BadDefinition.code(), "bad_definition");
    assert_eq!(SurfaceError::BadInput.code(), "bad_input");
    assert_eq!(SurfaceError::UnknownSurface.code(), "unknown_surface");
    assert_eq!(SurfaceError::UnknownItem.code(), "unknown_item");
    assert_eq!(SurfaceError::UngrantedRole.code(), "ungranted_role");
    assert_eq!(SurfaceError::NotPermitted.code(), "not_permitted");
    assert_eq!(
        SurfaceError::Contended { holder: worker(1) }.code(),
        "contended"
    );
    assert_eq!(SurfaceError::Closed.code(), "closed");
    assert_eq!(SurfaceError::NotHolder.code(), "not_holder");
    assert_eq!(SurfaceError::BadState.code(), "bad_state");
    assert_eq!(SurfaceError::WrongModel.code(), "wrong_model");
    assert_eq!(
        SurfaceError::StaleDecision(Box::new(StaleDecision {
            surface: SurfaceId::Document(String::from("notes")),
            decided_against: 0,
            current: 1,
            missed: Vec::new(),
        }))
        .code(),
        "stale_decision"
    );
    assert_eq!(
        SurfaceError::HostCannotSerialize.code(),
        "host_cannot_serialize"
    );
}

#[test]
fn board_definition_validation_and_owner_only_configuration() -> TestResult {
    let mut surfaces = WorkSurfaces::new(WORLD);
    assert_eq!(surfaces.world(), WORLD);
    assert_eq!(surfaces.revision(), 0);

    // Non-owner cannot define a board.
    assert_eq!(
        surfaces.define_board(&worker(1), BoardDefinition::starter("work"), T0),
        Err(SurfaceError::NotPermitted)
    );
    assert_eq!(
        surfaces.events().last().map(|e| e.outcome.as_str()),
        Some("refused:not_permitted")
    );

    // Invalid definitions are rejected.
    let mut empty_states = BoardDefinition::starter("bad");
    empty_states.states.clear();
    assert_eq!(
        surfaces.define_board(&owner(), empty_states, T0),
        Err(SurfaceError::BadDefinition)
    );

    let mut closing_first = BoardDefinition::starter("bad");
    closing_first.closing_states = vec![String::from("todo")];
    assert_eq!(
        surfaces.define_board(&owner(), closing_first, T0),
        Err(SurfaceError::BadDefinition)
    );

    let mut zero_lease = BoardDefinition::starter("bad");
    zero_lease.claim_lease_secs = 0;
    assert_eq!(
        surfaces.define_board(&owner(), zero_lease, T0),
        Err(SurfaceError::BadDefinition)
    );

    // Valid definition and re-definition bump version.
    assert_eq!(
        ok_or_err(surfaces.define_board(
            &owner(),
            BoardDefinition::starter("work"),
            T0,
        ))?,
        1
    );
    assert_eq!(
        ok_or_err(surfaces.define_board(
            &owner(),
            BoardDefinition::starter("work"),
            T0 + 1,
        ))?,
        2
    );

    let starter = BoardDefinition::starter("work");
    let json = serde_json::to_string(&starter)?;
    let roundtrip: BoardDefinition = serde_json::from_str(&json)?;
    assert_eq!(roundtrip, starter);
    let unknown_field: Result<BoardDefinition, _> =
        serde_json::from_str(r#"{"name":"x","states":["todo"],"claim_lease_secs":1,"extra":true}"#);
    assert!(unknown_field.is_err());
    Ok(())
}

#[test]
fn board_item_lifecycle_checked_claims_expiry_and_close_permissions() -> TestResult {
    let registry = build_registry()?;
    let mut surfaces = build_surfaces()?;

    let id1 = ok_or_err(surfaces.create_item(
        &registry,
        &worker(1),
        "work",
        ItemDraft {
            title: String::from("audit spec"),
            description: String::from("line-by-line drift check"),
            priority: Priority::High,
            blocked_by: BTreeSet::new(),
            artifacts: vec![String::from("doc:notes")],
        },
        T0,
    ))?;
    let item1 = find_item(&mut surfaces, &registry, id1)?;
    assert_eq!(item1.state, "todo");
    assert_eq!(item1.version, 1);
    assert_eq!(item1.priority, Priority::High);
    assert!(item1.claim.is_none());

    // Unknown blocker and blank title fail.
    assert_eq!(
        surfaces.create_item(
            &registry,
            &worker(1),
            "work",
            ItemDraft {
                title: String::from("blocked"),
                blocked_by: BTreeSet::from([999]),
                ..ItemDraft::default()
            },
            T0,
        ),
        Err(SurfaceError::UnknownItem)
    );
    assert_eq!(
        surfaces.create_item(
            &registry,
            &worker(1),
            "work",
            ItemDraft {
                title: String::from("   "),
                ..ItemDraft::default()
            },
            T0,
        ),
        Err(SurfaceError::BadInput)
    );

    // Worker 1 claims item 1 at version 1.
    let claim1 = ok_or_err(surfaces.claim(&registry, &worker(1), "work", id1, 1, T0 + 1))?;
    assert_eq!(claim1.epoch, 1);
    assert_eq!(claim1.holder, worker(1));
    assert_eq!(claim1.state_at_claim, "todo");

    // Stale claim by worker 2 at version 1 fails with Stale carrying current item.
    match surfaces.claim(&registry, &worker(2), "work", id1, 1, T0 + 2) {
        Err(SurfaceError::Stale {
            seen,
            current,
            item,
        }) => {
            assert_eq!(seen, 1);
            assert_eq!(current, 2);
            assert_eq!(item.id, id1);
        }
        other => return Err(format!("expected Stale, got {other:?}").into()),
    }

    // Current-version claim by worker 2 fails as Contended.
    assert_eq!(
        surfaces.claim(&registry, &worker(2), "work", id1, 2, T0 + 3),
        Err(SurfaceError::Contended { holder: worker(1) })
    );

    // Worker 1 moves item to doing; lease expiry restores it to state_at_claim ("todo").
    let v_doing = ok_or_err(surfaces.move_item(
        &registry,
        &worker(1),
        "work",
        id1,
        "doing",
        2,
        T0 + 10,
    ))?;
    assert_eq!(v_doing, 3);
    assert!(surfaces.expire_claims(T0 + 3_600).is_empty());
    let expired = surfaces.expire_claims(T0 + 3_601);
    assert_eq!(expired, vec![(String::from("work"), id1)]);
    let restored = find_item(&mut surfaces, &registry, id1)?;
    assert_eq!(restored.state, "todo");
    assert!(restored.claim.is_none());

    // Participant cannot close ("done"), owner can close, and closed item cannot be claimed.
    assert_eq!(
        surfaces.move_item(&registry, &worker(1), "work", id1, "done", restored.version, T0 + 3_602),
        Err(SurfaceError::NotPermitted)
    );
    let v_done = ok_or_err(surfaces.move_item(
        &registry,
        &owner(),
        "work",
        id1,
        "done",
        restored.version,
        T0 + 3_603,
    ))?;
    assert_eq!(
        surfaces.claim(&registry, &worker(2), "work", id1, v_done, T0 + 3_604),
        Err(SurfaceError::Closed)
    );
    Ok(())
}

#[test]
fn document_edits_stale_decisions_review_reset_and_append_only_guard() -> TestResult {
    let registry = build_registry()?;
    let mut surfaces = build_surfaces()?;

    let r1 = ok_or_err(surfaces.edit_document(
        &registry,
        &worker(1),
        "notes",
        EditOp::Append {
            text: String::from("hello "),
        },
        0,
        T0,
    ))?;
    assert_eq!(r1, 1);

    let r2 = ok_or_err(surfaces.edit_document(
        &registry,
        &worker(2),
        "notes",
        EditOp::Replace {
            text: String::from("world"),
        },
        1,
        T0 + 1,
    ))?;
    assert_eq!(r2, 2);

    // Stale edit against revision 0 returns StaleDecision with both missed edits.
    match surfaces.edit_document(
        &registry,
        &worker(1),
        "notes",
        EditOp::Append {
            text: String::from("!"),
        },
        0,
        T0 + 2,
    ) {
        Err(SurfaceError::StaleDecision(stale)) => {
            assert_eq!(stale.decided_against, 0);
            assert_eq!(stale.current, 2);
            assert_eq!(stale.missed.len(), 2);
        }
        other => return Err(format!("expected StaleDecision, got {other:?}").into()),
    }

    // Past revisions rebuild cleanly from history.
    assert_eq!(
        ok_or_err(surfaces.document_at(&registry, &worker(1), "notes", 0, T0 + 2))?,
        ""
    );
    assert_eq!(
        ok_or_err(surfaces.document_at(&registry, &worker(1), "notes", 1, T0 + 2))?,
        "hello "
    );
    assert_eq!(
        ok_or_err(surfaces.document_at(&registry, &worker(1), "notes", 2, T0 + 2))?,
        "world"
    );

    // Cannot convert a document with replaced history to AppendOnly.
    assert_eq!(
        surfaces.define_document(
            &owner(),
            DocumentDefinition {
                name: String::from("notes"),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0 + 3,
        ),
        Err(SurfaceError::WrongModel)
    );

    // Reviewer approves rev 2; a subsequent edit resets review state to Draft.
    ok_or_err(surfaces.review_document(
        &registry,
        &reviewer(),
        "notes",
        ReviewState::Approved,
        2,
        T0 + 4,
    ))?;
    assert_eq!(
        ok_or_err(surfaces.document(&registry, &reviewer(), "notes", T0 + 4))?.review,
        ReviewState::Approved
    );
    ok_or_err(surfaces.edit_document(
        &registry,
        &worker(1),
        "notes",
        EditOp::Append {
            text: String::from(" v2"),
        },
        2,
        T0 + 5,
    ))?;
    assert_eq!(
        ok_or_err(surfaces.document(&registry, &reviewer(), "notes", T0 + 5))?.review,
        ReviewState::Draft
    );

    // Observer without read permission is refused and audited on both document() and catch_up().
    assert_eq!(
        surfaces.document(&registry, &observer(), "notes", T0 + 6),
        Err(SurfaceError::NotPermitted)
    );
    assert_eq!(
        surfaces.events().last().map(|e| e.kind.as_str()),
        Some(EVENT_SURFACE_READ)
    );
    Ok(())
}

#[test]
fn catch_up_returns_semantic_diffs_then_snapshot_after_retention_pruning() -> TestResult {
    let registry = build_registry()?;
    let mut surfaces = WorkSurfaces::with_retention(WORLD, 2);
    ok_or_err(surfaces.define_board(
        &owner(),
        BoardDefinition::starter("work"),
        T0,
    ))?;
    let start_rev = surfaces.revision();
    let board_id = SurfaceId::Board(String::from("work"));

    let id1 = ok_or_err(surfaces.create_item(
        &registry,
        &worker(1),
        "work",
        ItemDraft {
            title: String::from("one"),
            ..ItemDraft::default()
        },
        T0 + 1,
    ))?;

    match ok_or_err(surfaces.catch_up(&registry, &observer(), &board_id, start_rev, T0 + 2))? {
        CatchUp::Diffs { through, changes } => {
            assert_eq!(through, surfaces.revision());
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].diff, SemanticDiff::ItemCreated { item: id1 });
        }
        other => return Err(format!("expected CatchUp::Diffs, got {other:?}").into()),
    }

    // Push past retention=2 to trigger snapshot fallback.
    for idx in 2..=4 {
        ok_or_err(surfaces.create_item(
            &registry,
            &worker(2),
            "work",
            ItemDraft {
                title: format!("item {idx}"),
                ..ItemDraft::default()
            },
            T0 + idx,
        ))?;
    }

    match ok_or_err(surfaces.catch_up(&registry, &observer(), &board_id, start_rev, T0 + 10))? {
        CatchUp::Snapshot { through, view } => {
            assert_eq!(through, surfaces.revision());
            match view {
                SurfaceView::Board(board_view) => assert_eq!(board_view.items.len(), 4),
                other => return Err(format!("expected Board view, got {other:?}").into()),
            }
        }
        other => return Err(format!("expected CatchUp::Snapshot, got {other:?}").into()),
    }

    // Revoking observer read permission denies catch-up too.
    let mut restricted = BoardDefinition::starter("work");
    restricted.roles.insert(
        String::from("observer"),
        BoardPermissions::default(),
    );
    ok_or_err(surfaces.define_board(&owner(), restricted, T0 + 11))?;
    assert_eq!(
        surfaces.catch_up(&registry, &observer(), &board_id, start_rev, T0 + 12),
        Err(SurfaceError::NotPermitted)
    );
    Ok(())
}
