#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    ItemOp, ProfileStore, VisitorAct, VisitorError, Visitors, WorldProfile, starter_visitor_role,
};
use id_caps::population_budget::{
    Charge, EventBudget, EventMeter, MAX_WINDOW_SECS, PopulationPolicy, PopulationRefusal,
    StandingPopulation,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, ItemDraft, SurfaceActor, SurfaceId, WorkSurfaces,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "studio";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn setup_registry(agent_byte: u8) -> RoleRegistry {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    let _ = registry.upsert(starter_visitor_role(), OWNER, T0);
    let mut contributor = starter_visitor_role();
    contributor.name = "contributor".to_owned();
    contributor.ceiling = WorldScopes::GUEST;
    let _ = registry.upsert(contributor, OWNER, T0);
    let _ = registry.grant("participant", AgentId([agent_byte; 32]), OWNER, T0);
    registry
}

fn arb_item_op() -> impl Strategy<Value = ItemOp> {
    prop_oneof![
        Just(ItemOp::Claim),
        Just(ItemOp::Release),
        Just(ItemOp::Move),
    ]
}

proptest! {
    #[test]
    fn profile_store_population_caps_and_standing_population_invariants(
        cap in 0u32..=6,
        lower_cap in 0u32..=3,
        extra_keys in 1usize..=4,
    ) {
        let registry = setup_registry(1);
        let mut store = ProfileStore::new(WORLD, OWNER);

        let mut profile = WorldProfile::agent_majority();
        profile.population.population_caps.insert("participant".to_owned(), cap);
        prop_assert_eq!(store.set(&registry, OWNER, profile, T0), Ok(1));

        let mut pop = StandingPopulation::new();
        for i in 0..usize::try_from(cap).unwrap_or(0) {
            let key = format!("agent-{i}");
            prop_assert_eq!(pop.admit(&store.profile().population, "participant", &key), Ok(()));
            // Re-admitting an already-standing key never trips the cap.
            prop_assert_eq!(pop.admit(&store.profile().population, "participant", &key), Ok(()));
        }
        prop_assert_eq!(pop.count("participant"), usize::try_from(cap).unwrap_or(0));

        // Any new key beyond cap is refused with CapReached.
        for j in 0..extra_keys {
            let key = format!("overflow-{j}");
            prop_assert_eq!(
                pop.admit(&store.profile().population, "participant", &key),
                Err(PopulationRefusal::CapReached {
                    role: "participant".to_owned(),
                    cap,
                })
            );
        }

        // Lowering the cap via ProfileStore reports over_cap without evicting members.
        if lower_cap < cap {
            let mut narrower = store.profile().clone();
            narrower
                .population
                .population_caps
                .insert("participant".to_owned(), lower_cap);
            prop_assert_eq!(store.set(&registry, OWNER, narrower, T0 + 1), Ok(2));
            let over = pop.over_cap(&store.profile().population);
            prop_assert_eq!(
                over,
                vec![(
                    "participant".to_owned(),
                    usize::try_from(cap).unwrap_or(0),
                    lower_cap,
                )]
            );
            // Releasing members down to lower_cap clears over_cap.
            let to_release = usize::try_from(cap - lower_cap).unwrap_or(0);
            for i in 0..to_release {
                prop_assert!(pop.release("participant", &format!("agent-{i}")), "expected match");
            }
            prop_assert!(pop.over_cap(&store.profile().population).is_empty());
        }
    }

    #[test]
    fn event_meter_window_alignment_exhaustion_and_reset(
        limit in 1u32..=8,
        window_secs in 1u64..=MAX_WINDOW_SECS,
        offset in 0u64..=100_000,
    ) {
        let registry = setup_registry(1);
        let mut store = ProfileStore::new(WORLD, OWNER);
        let mut policy = PopulationPolicy::default();
        policy.event_budgets.insert(
            "participant".to_owned(),
            EventBudget {
                events: limit,
                window_secs,
            },
        );
        let mut profile = WorldProfile::agent_majority();
        profile.population = policy;
        prop_assert_eq!(store.set(&registry, OWNER, profile, T0), Ok(1));

        let now = T0.saturating_add(offset);
        let window_start = now - (now % window_secs);
        let expected_reset = window_start.saturating_add(window_secs);
        let mut meter = EventMeter::new();

        // Unlimited role is never charged.
        prop_assert_eq!(
            meter.charge(&store.profile().population, "visitor", now),
            Charge::Unlimited
        );

        // First `limit` events succeed with strictly decreasing remaining counts.
        for used in 1..=limit {
            prop_assert_eq!(
                meter.charge(&store.profile().population, "participant", now),
                Charge::Charged {
                    remaining: limit - used,
                }
            );
        }

        // Next event in the same window is exhausted and surfaces in `exhausted()`.
        let exhausted = meter.charge(&store.profile().population, "participant", now);
        prop_assert!(matches!(
            exhausted,
            Charge::Exhausted(ref n)
                if n.role == "participant"
                    && n.used == limit
                    && n.limit == limit
                    && n.resets_at_secs == expected_reset
        ));
        let notices = meter.exhausted(&store.profile().population, now);
        prop_assert_eq!(notices.len(), 1);
        prop_assert_eq!(notices[0].resets_at_secs, expected_reset);

        // Crossing into the next aligned window resets the meter.
        prop_assert_eq!(
            meter.charge(&store.profile().population, "participant", expected_reset),
            Charge::Charged {
                remaining: limit - 1,
            }
        );
        prop_assert_eq!(meter.exhausted(&store.profile().population, expected_reset).is_empty(), limit > 1);
    }

    #[test]
    fn agent_claim_blocks_visitor_until_owner_override_and_updates_summary(
        agent_byte in 1u8..=100,
        human_byte in 101u8..=250,
        op in arb_item_op(),
        reason in "[a-zA-Z0-9 ]{1,40}".prop_filter("non-blank reason", |s| !s.trim().is_empty()),
    ) {
        let registry = setup_registry(agent_byte);
        let mut surfaces = WorkSurfaces::new(WORLD);
        let mut board = BoardDefinition::starter("work");
        board.roles.insert(
            "contributor".to_owned(),
            BoardPermissions {
                read: true,
                claim: true,
                ..BoardPermissions::default()
            },
        );
        prop_assert!(surfaces.define_board(&SurfaceActor::owner(OWNER), board, T0).is_ok());

        let worker = SurfaceActor::agent(AgentId([agent_byte; 32]), "participant");
        let created = surfaces.create_item(
            &registry,
            &worker,
            "work",
            ItemDraft {
                title: "triage queue".to_owned(),
                ..ItemDraft::default()
            },
            T0 + 1,
        );
        prop_assert!(created.is_ok());
        let item_id = created.unwrap_or(1);
        prop_assert!(surfaces.claim(&registry, &worker, "work", item_id, 1, T0 + 2).is_ok());

        let mut visitors = Visitors::new(WORLD, OWNER);
        let human_key = [human_byte; 32];
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, human_key, "contributor", T0 + 2),
            Ok(())
        );

        // Visitor cannot act on the agent-held item.
        prop_assert_eq!(
            visitors.act(
                &registry,
                &human_key,
                &VisitorAct::Item {
                    board: "work".to_owned(),
                    item: item_id,
                    op,
                    holder: Some(worker.clone()),
                },
                T0 + 3,
            ),
            Err(VisitorError::AgentWorkHeld { holder: worker })
        );

        // Owner override releases the claim on WorkSurfaces.
        prop_assert_eq!(
            visitors.owner_override(
                &mut surfaces,
                &registry,
                OWNER,
                "work",
                item_id,
                &reason,
                T0 + 4,
            ),
            Ok(())
        );

        // Now unheld, the contributor's act succeeds.
        prop_assert_eq!(
            visitors.act(
                &registry,
                &human_key,
                &VisitorAct::Item {
                    board: "work".to_owned(),
                    item: item_id,
                    op,
                    holder: None,
                },
                T0 + 5,
            ),
            Ok(())
        );

        // Visitor summary captures all executed surface events through T0 + 5.
        let summary_res = visitors.arrive(&human_key, surfaces.events(), T0 + 5);
        prop_assert!(summary_res.is_ok());
        if let Ok(summary) = summary_res {
            prop_assert!(!summary.is_quiet());
            let delta = summary.surfaces.get(&SurfaceId::Board("work".to_owned()));
            prop_assert!(delta.is_some());
            if let Some(work_delta) = delta {
                let exec_total: u64 = work_delta.executed.values().sum();
                prop_assert!(exec_total >= 4);
            }
        }
    }

    #[test]
    fn expired_work_surface_claim_surfaces_as_stalled_in_visitor_summary(
        agent_byte in 1u8..=100,
        human_byte in 101u8..=250,
        extra_secs in 0u64..=3_600,
    ) {
        let registry = setup_registry(agent_byte);
        let mut surfaces = WorkSurfaces::new(WORLD);
        let board = BoardDefinition::starter("work");
        let lease_secs = board.claim_lease_secs;
        prop_assert!(surfaces.define_board(&SurfaceActor::owner(OWNER), board, T0).is_ok());

        let worker = SurfaceActor::agent(AgentId([agent_byte; 32]), "participant");
        let item_id = surfaces
            .create_item(
                &registry,
                &worker,
                "work",
                ItemDraft {
                    title: "background job".to_owned(),
                    ..ItemDraft::default()
                },
                T0 + 1,
            )
            .unwrap_or(1);
        prop_assert!(surfaces.claim(&registry, &worker, "work", item_id, 1, T0 + 2).is_ok());

        let mut visitors = Visitors::new(WORLD, OWNER);
        let human_key = [human_byte; 32];
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, human_key, "visitor", T0 + 2),
            Ok(())
        );
        visitors.depart(&human_key, T0 + 2);

        let expire_at = T0 + 2 + lease_secs + extra_secs;
        surfaces.expire_claims(expire_at);

        let summary_res = visitors.arrive(&human_key, surfaces.events(), expire_at + 1);
        prop_assert!(summary_res.is_ok());
        if let Ok(summary) = summary_res {
            prop_assert!(!summary.is_quiet());
            let work_delta = summary.surfaces.get(&SurfaceId::Board("work".to_owned()));
            prop_assert!(work_delta.is_some());
            if let Some(delta) = work_delta {
                prop_assert!(delta.stalled_items.contains(&item_id));
            }
            prop_assert!(summary.to_text().contains(&format!("stalled #{item_id}")), "expected match");
        }
    }
}
