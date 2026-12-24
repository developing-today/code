#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::shared_review` (Run 38, 20261223-184845z).

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedDecision, SharedEditQueue, SharedOp,
    SpendCharger, SurfaceSpend, requesting_agents, surface_delta, surface_refusal_digests,
};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, ItemDraft, SurfaceActor, SurfaceError,
    WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;
const BOARD: &str = "work";
const DOC: &str = "notes";

fn agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn hex(byte: u8) -> String {
    agent(byte).to_hex()
}

fn actor(byte: u8, role: &str) -> SurfaceActor {
    SurfaceActor::agent(agent(byte), role)
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn draft(title: &str) -> ItemDraft {
    ItemDraft {
        title: title.to_owned(),
        ..ItemDraft::default()
    }
}

fn setup() -> (RoleRegistry, WorkSurfaces) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [
        (1, "participant"),
        (2, "participant"),
        (3, "archivist-editor"),
        (5, "observer"),
    ] {
        let _ = registry.grant(role, agent(byte), "owner", T0);
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    let _ = surfaces.define_board(&owner(), BoardDefinition::starter(BOARD), T0);
    let _ = surfaces.define_document(
        &owner(),
        DocumentDefinition {
            name: DOC.to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::new(),
        },
        T0,
    );
    (registry, surfaces)
}

fn ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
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

proptest! {
    #[test]
    fn offer_rejects_non_agent_queueing_off_and_duplicate_hold(
        ttl_secs in 1u64..10_000u64,
        offset in 1u64..5_000u64,
    ) {
        let (registry, mut surfaces) = setup();
        let mut queue = SharedEditQueue::new(ttl_secs);
        let editor = actor(3, "archivist-editor");
        let observer = actor(5, "observer");
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft("queued"),
        };

        // Non-agent actor is always refused with NotAnAgent.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &owner(), op.clone(), T0 + offset),
            Err(OfferRefusal::NotAnAgent)
        );

        // Role with queueing disabled (observer) is refused with QueueingOff.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &observer, op.clone(), T0 + offset),
            Err(OfferRefusal::QueueingOff)
        );

        // Without a matching latest not_permitted refusal, offer returns NotACeilingRefusal.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &editor, op.clone(), T0 + offset),
            Err(OfferRefusal::NotACeilingRefusal)
        );

        // Trigger the ceiling refusal on the board.
        let refused = surfaces.create_item(&registry, &editor, BOARD, draft("queued"), T0 + offset);
        prop_assert_eq!(refused, Err(SurfaceError::NotPermitted));

        // First offer succeeds; offering the same refusal index again returns AlreadyHeld.
        let held_id = queue.offer(&surfaces, &registry, "owner", &editor, op.clone(), T0 + offset);
        let Ok(id) = held_id else {
            return Err(TestCaseError::fail("expected first offer to succeed"));
        };
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &editor, op, T0 + offset),
            Err(OfferRefusal::AlreadyHeld { request_id: id })
        );
        prop_assert_eq!(queue.pending().len(), 1);
    }

    #[test]
    fn approve_and_deny_enforce_owner_ttl_and_one_shot_resolution(
        ttl_secs in 10u64..1_000u64,
        hold_offset in 1u64..1_000u64,
        decide_delta in 0u64..1_500u64,
        do_approve in any::<bool>(),
    ) {
        let (registry, mut surfaces) = setup();
        let mut queue = SharedEditQueue::new(ttl_secs);
        let editor = actor(3, "archivist-editor");
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft("decision-test"),
        };
        let held_at = T0 + hold_offset;
        let _ = surfaces.create_item(&registry, &editor, BOARD, draft("decision-test"), held_at);
        let Ok(id) = queue.offer(&surfaces, &registry, "owner", &editor, op, held_at) else {
            return Err(TestCaseError::fail("expected offer to succeed"));
        };

        let now = held_at + decide_delta;
        let expired = now >= held_at.saturating_add(ttl_secs);

        // Wrong approver fails with NotOwner (unless already expired).
        let wrong = queue.deny(id, "intruder", now);
        if expired {
            prop_assert_eq!(wrong, Err(DecideError::Expired));
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert_eq!(queue.resolutions()[0].decision, SharedDecision::Expired);
            // Subsequent decision is NotPending.
            prop_assert_eq!(queue.deny(id, "owner", now), Err(DecideError::NotPending));
            return Ok(());
        }
        prop_assert_eq!(
            wrong,
            Err(DecideError::NotOwner {
                owner: "owner".to_owned(),
            })
        );

        if do_approve {
            let outcome = queue.approve(id, "owner", &mut surfaces, &registry, now);
            prop_assert!(matches!(outcome, Ok(Ok(_))));
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert!(matches!(
                queue.resolutions()[0].decision,
                SharedDecision::Approved { executed: true, .. }
            ), "expected SharedDecision");
            let requesters = requesting_agents(queue.resolutions());
            prop_assert!(requesters.contains(&hex(3)));
        } else {
            prop_assert_eq!(queue.deny(id, "owner", now), Ok(()));
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert_eq!(queue.resolutions()[0].decision, SharedDecision::Denied);
        }

        // One-shot: a second decision always fails with NotPending.
        prop_assert_eq!(queue.deny(id, "owner", now), Err(DecideError::NotPending));
    }

    #[test]
    fn refusal_digests_respect_role_threshold_and_descending_order(
        editor_refusals in 0usize..12usize,
        observer_refusals in 0usize..15usize,
    ) {
        let (registry, mut surfaces) = setup();
        let editor = actor(3, "archivist-editor");
        let observer = actor(5, "observer");

        for i in 0..editor_refusals {
            let _ = surfaces.create_item(
                &registry,
                &editor,
                BOARD,
                draft("e"),
                T0 + 1 + i as u64,
            );
        }
        for i in 0..observer_refusals {
            let _ = surfaces.create_item(
                &registry,
                &observer,
                BOARD,
                draft("o"),
                T0 + 100 + i as u64,
            );
        }

        let digests = surface_refusal_digests(surfaces.events(), &registry, T0);
        // Archivist-editor digests at >= 5; observer digests at >= 10.
        let has_editor = digests.iter().any(|d| d.role == "archivist-editor");
        let has_observer = digests.iter().any(|d| d.role == "observer");
        prop_assert_eq!(has_editor, editor_refusals >= 5);
        prop_assert_eq!(has_observer, observer_refusals >= 10);

        // Digests are sorted by descending count and render non-empty text.
        for pair in digests.windows(2) {
            prop_assert!(pair[0].count >= pair[1].count);
        }
        for d in &digests {
            prop_assert!(!d.render().is_empty());
        }
    }

    #[test]
    fn spend_charger_is_cursor_idempotent_and_reports_unpaid_acts(
        acts in 1usize..8usize,
        budget_calls in 0u64..8u64,
        has_ledger in any::<bool>(),
    ) {
        let (registry, mut surfaces) = setup();
        let participant = actor(1, "participant");
        for i in 0..acts {
            let _ = surfaces.create_item(
                &registry,
                &participant,
                BOARD,
                draft("work"),
                T0 + 1 + i as u64,
            );
        }

        // Audit spend matches acts * SURFACE_ACT_CHARGE for participant.
        let audit = SurfaceSpend::from_audit(surfaces.events(), &[], SURFACE_ACT_CHARGE);
        prop_assert_eq!(audit.agent(&hex(1)).tool_calls, acts as u64);
        prop_assert_eq!(audit.role("participant").tool_calls, acts as u64);

        // Surface delta is quiet strictly after the last event timestamp.
        let after = T0 + 1 + acts as u64;
        prop_assert!(surface_delta(&surfaces, Some(after), after + 10).is_quiet());

        let mut ledgers = BTreeMap::new();
        if has_ledger {
            ledgers.insert(hex(1), ledger(1, "participant", budget_calls));
        }

        let mut charger = SpendCharger::new();
        let unpaid_first =
            charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, after);
        prop_assert_eq!(charger.cursor(), surfaces.events().len());

        let expected_unpaid = if has_ledger {
            acts.saturating_sub(budget_calls as usize)
        } else {
            acts
        };
        prop_assert_eq!(unpaid_first.len(), expected_unpaid);
        if !has_ledger {
            prop_assert!(unpaid_first.iter().all(|u| u.reason == "no_ledger"));
        }

        // Re-running with no new events is idempotent and charges nothing.
        let unpaid_second =
            charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, after + 1);
        prop_assert!(unpaid_second.is_empty());
    }
}
