#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::QuotaClass;
use id_caps::role_config::RoleRegistry;
use id_caps::task_delegation::{Assignee, DELEGATION_STATES, TaskDelegation, delegation_board};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceActor, WorkSurfaces};

#[test]
fn task_delegation_create_claim_transition_and_owner_release() {
    assert_eq!(DELEGATION_STATES[0], "open");

    let mut registry = RoleRegistry::new("studio");
    registry.install_starters("owner", 100);
    let agent_id = AgentId([1_u8; 32]);
    assert!(
        registry
            .grant("participant", agent_id, "owner", 100)
            .decision
            .is_ok()
    );

    let owner = SurfaceActor::Owner {
        label: "owner".to_owned(),
    };
    let agent_actor = SurfaceActor::Agent {
        agent: agent_id.to_hex(),
        role: "participant".to_owned(),
    };

    let mut surfaces = WorkSurfaces::new("studio");
    surfaces
        .define_board(&owner, delegation_board("work"), 100)
        .unwrap();

    let mut td = TaskDelegation::new("studio");
    let draft = ItemDraft {
        title: "Verify patch series".to_owned(),
        description: "Run cargo test".to_owned(),
        priority: Priority::Normal,
        blocked_by: BTreeSet::new(),
        artifacts: Vec::new(),
    };
    let item_id = td
        .create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "work",
            draft,
            Assignee::role("participant"),
            101,
        )
        .unwrap();
    assert!(td.assignment("work", item_id).is_some());

    let seen_ver = surfaces
        .board(&registry, &owner, "work", 101)
        .unwrap()
        .items
        .iter()
        .find(|i| i.id == item_id)
        .unwrap()
        .version;
    // Current contract: an agent's claim/transition charges the agent's
    // own quota ledger; None is a LedgerMismatch.
    let mut agent_ledger = AgentQuotaLedger::open(
        agent_id.0,
        "studio",
        "participant",
        QuotaClass {
            budget: Quota {
                frames: 100_000,
                tool_calls: 100_000,
                program_invocations: 100_000,
            },
            replenishment: None,
        },
        100,
    );
    td.claim(
        &mut surfaces,
        &registry,
        &agent_actor,
        Some(&mut agent_ledger),
        "work",
        item_id,
        seen_ver,
        102,
    )
    .unwrap();

    let ver_after_claim = surfaces
        .board(&registry, &agent_actor, "work", 102)
        .unwrap()
        .items
        .iter()
        .find(|i| i.id == item_id)
        .unwrap()
        .version;
    let ver_after_move = td
        .transition(
            &mut surfaces,
            &registry,
            &agent_actor,
            Some(&mut agent_ledger),
            "work",
            item_id,
            "in-progress",
            ver_after_claim,
            103,
        )
        .unwrap();
    assert!(ver_after_move > ver_after_claim);

    td.owner_release(
        &mut surfaces,
        &registry,
        &owner,
        "work",
        item_id,
        "reassigning to another worker",
        104,
    )
    .unwrap();
    assert!(td.assignment("work", item_id).unwrap().claimant.is_none());
    assert!(td.events().len() >= 4);
}
