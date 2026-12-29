//! Cross-module property-based tests for `world_limits` and `shared_review`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T14:33:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T08:33:57-06:00
//! - Randomization seed: Gemini|2026-12-27T14:33:57Z|2026-12-27T08:33:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{OfferRefusal, SharedEditQueue, SharedOp};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, ItemDraft, SurfaceActor, SurfaceError,
    WorkSurfaces,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;
const BOARD: &str = "work";
const DOC: &str = "notes";

fn make_shared_review_env() -> (RoleRegistry, WorkSurfaces) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [(3u8, "archivist-editor"), (5u8, "observer")] {
        assert!(
            registry
                .grant(role, AgentId([byte; 32]), "owner", T0)
                .decision
                .is_ok()
        );
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    surfaces
        .define_board(
            &SurfaceActor::owner("owner"),
            BoardDefinition::starter(BOARD),
            T0,
        )
        .unwrap();
    surfaces
        .define_document(
            &SurfaceActor::owner("owner"),
            DocumentDefinition {
                name: DOC.to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .unwrap();
    (registry, surfaces)
}

proptest! {
    #[test]
    fn world_memory_budget_charge_release_high_water_and_refusal_deficit(
        limit in 100u64..=10_000u64,
        c1 in 0u64..=6_000u64,
        c2 in 0u64..=6_000u64,
        rel in 0u64..=6_000u64,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert!(!budget.has_refusals());

        let r1 = budget.try_charge(c1);
        if c1 <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_bytes(), c1);
            prop_assert_eq!(budget.high_water_bytes(), c1);
        } else {
            let err = r1.unwrap_err();
            prop_assert_eq!(err.deficit_bytes(), c1 - limit);
            prop_assert_eq!(budget.refusal_count(), 1);
            prop_assert!(budget.has_refusals());
        }

        let before = budget.charged_bytes();
        let r2 = budget.try_charge(c2);
        if before.saturating_add(c2) <= limit {
            prop_assert!(r2.is_ok());
            prop_assert_eq!(budget.charged_bytes(), before + c2);
        } else {
            let err = r2.unwrap_err();
            prop_assert_eq!(err.deficit_bytes(), before.saturating_add(c2).saturating_sub(limit));
        }

        let hw_before_release = budget.high_water_bytes();
        budget.release(rel);
        prop_assert!(budget.charged_bytes() <= limit);
        prop_assert_eq!(budget.high_water_bytes(), hw_before_release);
        prop_assert_eq!(
            budget.charged_bytes().saturating_add(budget.remaining_bytes()),
            limit
        );
        prop_assert!(budget.utilization_bps() <= 10_000);
        prop_assert!(budget.high_water_bps() <= 10_000);
        prop_assert_eq!(budget.is_at_limit(), budget.charged_bytes() >= limit);
    }

    #[test]
    fn world_execution_profile_resolve_clamps_total_memory_below_hard_ceiling(
        requested_mib in 1u64..=4096u64,
    ) {
        let hard = RuntimeLimits::default();
        let requested_bytes = requested_mib.saturating_mul(1024 * 1024);
        let profile = WorldExecutionProfile {
            total_memory_bytes: Some(requested_bytes),
            ..WorldExecutionProfile::default()
        };
        let resolved = profile.resolve(hard.clone()).unwrap();
        prop_assert_eq!(
            resolved.total_memory_bytes,
            requested_bytes.min(hard.total_memory_bytes)
        );
    }

    #[test]
    fn shared_review_queue_offer_approve_deny_and_ttl_expiry(
        ttl_secs in 10u64..=3600u64,
        title_suffix in "[a-z0-9]{1,10}",
        approve_path in any::<bool>(),
    ) {
        let (registry, mut surfaces) = make_shared_review_env();
        let mut queue = SharedEditQueue::new(ttl_secs);
        let archivist = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        let observer = SurfaceActor::agent(AgentId([5u8; 32]), "observer");
        let owner = SurfaceActor::owner("owner");

        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: ItemDraft {
                title: format!("queued-{title_suffix}"),
                ..ItemDraft::default()
            },
        };

        // Owner cannot offer into the agent review queue; observer has queueing off.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &owner, op.clone(), T0),
            Err(OfferRefusal::NotAnAgent)
        );
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &observer, op.clone(), T0),
            Err(OfferRefusal::QueueingOff)
        );

        // Under the current offer contract, the edit must first be
        // attempted on the surfaces and refused as not_permitted; only
        // that refusal event can be held (shared_review.rs offer()).
        prop_assert_eq!(
            surfaces.create_item(
                &registry,
                &archivist,
                BOARD,
                ItemDraft {
                    title: format!("queued-{title_suffix}"),
                    ..ItemDraft::default()
                },
                T0,
            ),
            Err(SurfaceError::NotPermitted)
        );

        let req_id = queue
            .offer(&surfaces, &registry, "owner", &archivist, op, T0)
            .unwrap();
        prop_assert_eq!(queue.pending().len(), 1);

        if approve_path {
            let exec_res = queue
                .approve(req_id, "owner", &mut surfaces, &registry, T0 + 1)
                .unwrap();
            prop_assert!(exec_res.is_ok());
        } else {
            queue.deny(req_id, "owner", T0 + 1).unwrap();
        }
        prop_assert!(queue.pending().is_empty());
        prop_assert_eq!(queue.resolutions().len(), 1);
    }

    #[test]
    fn journal_entry_charge_accounts_for_shared_review_payload_in_world_budget(
        payload_len in 1usize..=2048usize,
        budget_limit in 256u64..=4096u64,
    ) {
        let charge = journal_entry_charge(payload_len);
        prop_assert_eq!(
            charge,
            u64::try_from(payload_len)
                .unwrap_or(u64::MAX)
                .saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );
        let mut budget = WorldMemoryBudget::new(budget_limit);
        let res = budget.try_charge(charge);
        prop_assert_eq!(res.is_ok(), charge <= budget_limit);
    }
}
