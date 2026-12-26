#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, EVENT_OWNER_OVERRIDE, EVENT_PRESENCE_ENTER, EVENT_PROFILE_SET,
    EVENT_VISITOR_ACT, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, Entrant, ItemOp,
    MAX_REASON_BYTES, ParticipantKind, PresenceRoster, ProfileStore, ReviewProminence, VisitorAct,
    VisitorDefaults, VisitorError, Visitors, WorldProfile, starter_visitor_role, visitor_summary,
};
use id_caps::population_budget::{EventBudget, PopulationPolicy};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    EVENT_CLAIM_EXPIRE, SurfaceActor, SurfaceEvent, SurfaceId, WorkSurfaces,
};
use id_caps::world_agents::AgentPresence;
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "studio";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn base_registry(agent_byte: u8) -> RoleRegistry {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    let _ = registry.upsert(starter_visitor_role(), OWNER, T0);
    let _ = registry.grant("participant", AgentId([agent_byte; 32]), OWNER, T0);
    registry
}

fn arb_prominence() -> impl Strategy<Value = ReviewProminence> {
    prop_oneof![
        Just(ReviewProminence::Collapsed),
        Just(ReviewProminence::Normal),
        Just(ReviewProminence::Prominent),
    ]
}

fn arb_item_op() -> impl Strategy<Value = ItemOp> {
    prop_oneof![
        Just(ItemOp::Claim),
        Just(ItemOp::Release),
        Just(ItemOp::Move),
    ]
}

fn arb_surface_id() -> impl Strategy<Value = SurfaceId> {
    prop_oneof![
        "[a-z]{1,8}".prop_map(SurfaceId::Board),
        "[a-z]{1,8}".prop_map(SurfaceId::Document),
    ]
}

proptest! {
    #[test]
    fn world_profile_json_round_trip_and_unknown_field_rejection(
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
        cadence in 1u64..=86_400,
        review_prominence in arb_prominence(),
        cap_opt in proptest::option::of(0u32..=64),
        budget_events in proptest::option::of((1u32..=1000, 1u64..=3600)),
    ) {
        let mut population = PopulationPolicy::default();
        if let Some(cap) = cap_opt {
            population.population_caps.insert("visitor".to_owned(), cap);
        }
        if let Some((events, window_secs)) = budget_events {
            population.event_budgets.insert(
                "visitor".to_owned(),
                EventBudget { events, window_secs },
            );
        }
        let profile = WorldProfile {
            agent_majority,
            visitor_role: "visitor".to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence,
            },
            population,
        };

        let serialized = serde_json::to_value(&profile);
        prop_assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            prop_assert_eq!(
                json.get("population").is_none(),
                profile.population.is_unlimited()
            );
            let decoded: Result<WorldProfile, _> = serde_json::from_value(json.clone());
            prop_assert_eq!(decoded.ok(), Some(profile));

            let mut with_unknown = json;
            if let Some(obj) = with_unknown.as_object_mut() {
                obj.insert("transport".to_owned(), serde_json::json!("relay"));
            }
            prop_assert!(serde_json::from_value::<WorldProfile>(with_unknown).is_err());
        }
    }

    #[test]
    fn profile_store_enforces_owner_and_validation_with_audit(
        non_owner in "[a-z]{1,10}".prop_filter("must differ from owner", |s| s != OWNER),
        cadence in 1u64..=3600,
        agent_majority in any::<bool>(),
        now in 1u64..=2_000_000_000,
    ) {
        let registry = base_registry(1);
        let mut store = ProfileStore::new(WORLD, OWNER);
        prop_assert_eq!(store.version(), 0);

        let mut valid = WorldProfile::ordinary();
        valid.agent_majority = agent_majority;
        valid.visitor_defaults.summary_cadence_secs = cadence;

        let res_non_owner = store.set(&registry, &non_owner, valid.clone(), now);
        prop_assert_eq!(res_non_owner, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.version(), 0);

        let mut zero_cadence = valid.clone();
        zero_cadence.visitor_defaults.summary_cadence_secs = 0;
        prop_assert_eq!(
            store.set(&registry, OWNER, zero_cadence, now),
            Err(VisitorError::BadProfile)
        );

        let mut oversized_role = valid.clone();
        oversized_role.visitor_role = "a".repeat(MAX_NAME_BYTES + 1);
        prop_assert_eq!(
            store.set(&registry, OWNER, oversized_role, now),
            Err(VisitorError::BadProfile)
        );

        let mut unknown_role = valid.clone();
        unknown_role.visitor_role = "nonexistent_role".to_owned();
        prop_assert_eq!(
            store.set(&registry, OWNER, unknown_role, now),
            Err(VisitorError::UnknownRole)
        );

        let mut zero_window = valid.clone();
        zero_window.population.event_budgets.insert(
            "visitor".to_owned(),
            EventBudget {
                events: 10,
                window_secs: 0,
            },
        );
        prop_assert_eq!(
            store.set(&registry, OWNER, zero_window, now),
            Err(VisitorError::BadProfile)
        );
        prop_assert_eq!(store.version(), 0);

        let applied = store.set(&registry, OWNER, valid.clone(), now);
        prop_assert_eq!(applied, Ok(1));
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &valid);
        let store_json = store.to_json();
        prop_assert_eq!(store_json["version"].clone(), serde_json::json!(1));

        let events = store.events();
        prop_assert_eq!(events.len(), 6);
        prop_assert!(events.iter().all(|e| e.kind == EVENT_PROFILE_SET));
        prop_assert_eq!(events[0].outcome.as_str(), "refused:not_owner");
        prop_assert_eq!(events[5].outcome.as_str(), "executed");
    }

    #[test]
    fn visitor_act_matches_role_ceiling_and_blocks_agent_held_items(
        raw_bits in 0u8..=0b111_1111,
        op in arb_item_op(),
        item_id in 1u64..=1000,
        now in 1u64..=2_000_000_000,
    ) {
        let mut registry = base_registry(1);
        let mut custom = starter_visitor_role();
        custom.name = "custom_visitor".to_owned();
        if let Some(scopes) = WorldScopes::from_bits(raw_bits) {
            custom.ceiling = scopes;
        }
        let _ = registry.upsert(custom, OWNER, T0);

        let human_key = [0xB1; 32];
        let mut visitors = Visitors::new(WORLD, OWNER);
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, human_key, "custom_visitor", now),
            Ok(())
        );

        let effective = WorldScopes::from_bits(raw_bits)
            .map_or(WorldScopes::EMPTY, WorldScopes::implied);
        let agent_holder = SurfaceActor::agent(AgentId([1; 32]), "participant");

        let cases = [
            VisitorAct::Observe {
                surface: SurfaceId::Board("work".to_owned()),
            },
            VisitorAct::PostChat,
            VisitorAct::Item {
                board: "work".to_owned(),
                item: item_id,
                op,
                holder: None,
            },
            VisitorAct::Item {
                board: "work".to_owned(),
                item: item_id,
                op,
                holder: Some(agent_holder.clone()),
            },
            VisitorAct::Review {
                document: "spec".to_owned(),
            },
            VisitorAct::Override {
                board: "work".to_owned(),
                item: item_id,
            },
        ];

        for act in &cases {
            let expected = match act {
                VisitorAct::Override { .. } => Err(VisitorError::OwnerOnly),
                VisitorAct::Item {
                    holder: Some(holder @ SurfaceActor::Agent { .. }),
                    ..
                } => {
                    if effective.contains(WorldScopes::INPUT) {
                        Err(VisitorError::AgentWorkHeld {
                            holder: holder.clone(),
                        })
                    } else {
                        Err(VisitorError::OutsideCeiling {
                            needed: WorldScopes::INPUT,
                        })
                    }
                }
                _ => match act.needed_scope() {
                    Some(needed) if effective.contains(needed) => Ok(()),
                    Some(needed) => Err(VisitorError::OutsideCeiling { needed }),
                    None => Err(VisitorError::OwnerOnly),
                },
            };
            prop_assert_eq!(visitors.act(&registry, &human_key, act, now), expected);
        }

        let act_events: Vec<_> = visitors
            .events()
            .iter()
            .filter(|e| e.kind == EVENT_VISITOR_ACT)
            .collect();
        prop_assert_eq!(act_events.len(), cases.len());
    }

    #[test]
    fn visitor_grant_revoke_and_agent_key_isolation(
        agent_byte in 1u8..=120,
        human_byte in 121u8..=250,
        non_owner in "[a-z]{1,8}".prop_filter("must differ from owner", |s| s != OWNER),
        now in 10u64..=2_000_000_000,
    ) {
        let registry = base_registry(agent_byte);
        let mut visitors = Visitors::new(WORLD, OWNER);
        let agent_key = [agent_byte; 32];
        let human_key = [human_byte; 32];

        prop_assert_eq!(
            visitors.grant(&registry, &non_owner, human_key, "visitor", now),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, agent_key, "visitor", now),
            Err(VisitorError::AgentAsHuman)
        );
        prop_assert!(!visitors.is_visitor(&agent_key));

        prop_assert_eq!(
            visitors.grant(&registry, OWNER, human_key, "visitor", now),
            Ok(())
        );
        prop_assert!(visitors.is_visitor(&human_key));
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, human_key, "visitor", now),
            Err(VisitorError::AlreadyGranted)
        );

        prop_assert_eq!(
            visitors.revoke(&non_owner, &human_key, now),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(visitors.revoke(OWNER, &human_key, now), Ok(()));
        prop_assert!(!visitors.is_visitor(&human_key));
        prop_assert_eq!(
            visitors.revoke(OWNER, &human_key, now),
            Err(VisitorError::NotAVisitor)
        );
        prop_assert_eq!(
            visitors.arrive(&human_key, &[], now),
            Err(VisitorError::NotAVisitor)
        );

        let has_grant_ev = visitors.events().iter().any(|e| e.kind == EVENT_VISITOR_GRANT);
        let has_revoke_ev = visitors.events().iter().any(|e| e.kind == EVENT_VISITOR_REVOKE);
        prop_assert!(has_grant_ev);
        prop_assert!(has_revoke_ev);
    }

    #[test]
    fn owner_override_rejects_non_owner_and_bad_reason_boundaries(
        non_owner in "[a-z]{1,8}".prop_filter("must differ from owner", |s| s != OWNER),
        ws_len in 0usize..=16,
        excess in 1usize..=64,
        now in 1u64..=2_000_000_000,
    ) {
        let registry = base_registry(1);
        let mut surfaces = WorkSurfaces::new(WORLD);
        let mut visitors = Visitors::new(WORLD, OWNER);

        prop_assert_eq!(
            visitors.owner_override(&mut surfaces, &registry, &non_owner, "work", 1, "valid", now),
            Err(VisitorError::NotOwner)
        );
        let blank = " ".repeat(ws_len);
        prop_assert_eq!(
            visitors.owner_override(&mut surfaces, &registry, OWNER, "work", 1, &blank, now),
            Err(VisitorError::BadReason)
        );
        let too_long = "x".repeat(MAX_REASON_BYTES + excess);
        prop_assert_eq!(
            visitors.owner_override(&mut surfaces, &registry, OWNER, "work", 1, &too_long, now),
            Err(VisitorError::BadReason)
        );
        prop_assert_eq!(visitors.events().len(), 3);
        prop_assert!(
            visitors
                .events()
                .iter()
                .all(|e| e.kind == EVENT_OWNER_OVERRIDE && e.at == now)
        );
    }

    #[test]
    fn presence_roster_honesty_and_sorting_invariants(
        agent_names in prop::collection::vec("[a-z]{1,12}", 1..=5),
        human_names in prop::collection::vec("[a-z]{1,12}", 1..=5),
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
        now in 1u64..=2_000_000_000,
    ) {
        let registry = base_registry(1);
        let mut roster = PresenceRoster::new(WORLD);

        // Agent without owner is always refused.
        let missing_owner = AgentPresence {
            agent_key: [200; 32],
            agent_label: "bot".to_owned(),
            owner: "   ".to_owned(),
            role: "participant".to_owned(),
        };
        prop_assert_eq!(
            roster.enter(&registry, Entrant::Agent(missing_owner), now),
            Err(VisitorError::MissingOwner)
        );

        // Human with oversized name is refused.
        prop_assert_eq!(
            roster.enter(
                &registry,
                Entrant::Human {
                    key: [201; 32],
                    name: "h".repeat(MAX_NAME_BYTES + 1),
                    role: "visitor".to_owned(),
                },
                now,
            ),
            Err(VisitorError::BadName)
        );

        // Registered agent key cannot enter as human.
        prop_assert_eq!(
            roster.enter(
                &registry,
                Entrant::Human {
                    key: [1; 32],
                    name: "spoof".to_owned(),
                    role: "visitor".to_owned(),
                },
                now,
            ),
            Err(VisitorError::AgentAsHuman)
        );

        for (idx, label) in agent_names.iter().enumerate() {
            let key = [(idx as u8).saturating_add(10); 32];
            let owner_name = if idx % 2 == 0 { "Ada" } else { "Grace" };
            let presence = AgentPresence {
                agent_key: key,
                agent_label: label.clone(),
                owner: owner_name.to_owned(),
                role: "participant".to_owned(),
            };
            prop_assert_eq!(roster.enter(&registry, Entrant::Agent(presence), now), Ok(()));
            // Same key cannot re-enter as human while present as agent.
            prop_assert_eq!(
                roster.enter(
                    &registry,
                    Entrant::Human {
                        key,
                        name: "impostor".to_owned(),
                        role: "visitor".to_owned(),
                    },
                    now,
                ),
                Err(VisitorError::AgentAsHuman)
            );
        }

        for (idx, name) in human_names.iter().enumerate() {
            let key = [(idx as u8).saturating_add(100); 32];
            prop_assert_eq!(
                roster.enter(
                    &registry,
                    Entrant::Human {
                        key,
                        name: name.clone(),
                        role: "visitor".to_owned(),
                    },
                    now,
                ),
                Ok(())
            );
        }

        let profile = WorldProfile {
            agent_majority,
            visitor_role: "visitor".to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: DEFAULT_SUMMARY_CADENCE_SECS,
                review_prominence: ReviewProminence::Normal,
            },
            population: PopulationPolicy::default(),
        };
        let view = roster.view(&profile);
        prop_assert_eq!(view.agents, agent_names.len());
        prop_assert_eq!(view.humans, human_names.len());
        prop_assert_eq!(view.lines.len(), view.agents + view.humans);

        let grouped_total: usize = view.agents_by_owner.values().map(Vec::len).sum();
        prop_assert_eq!(grouped_total, view.agents);

        for line in &view.lines {
            match line.kind {
                ParticipantKind::Agent => {
                    prop_assert!(line.owner.is_some());
                    prop_assert!(line.display.contains("agent of "));
                }
                ParticipantKind::Human => {
                    prop_assert!(line.owner.is_none());
                }
            }
        }

        if agent_majority && presence_emphasis {
            let mut seen_agent = false;
            for line in &view.lines {
                if line.kind == ParticipantKind::Agent {
                    seen_agent = true;
                } else {
                    prop_assert!(!seen_agent);
                }
            }
        }

        prop_assert!(
            roster
                .events()
                .iter()
                .all(|e| e.kind == EVENT_PRESENCE_ENTER)
        );
    }

    #[test]
    fn visitor_summary_window_filtering_and_aggregation(
        events_data in prop::collection::vec(
            (
                arb_surface_id(),
                any::<bool>(),
                any::<bool>(),
                proptest::option::of(1u64..=50),
                0u64..=200,
                "[a-z]{1,6}",
            ),
            0..=30,
        ),
        since in proptest::option::of(0u64..=200),
        through in 0u64..=200,
    ) {
        let audit: Vec<SurfaceEvent> = events_data
            .into_iter()
            .map(|(surface, executed, is_expire, item, at, actor)| SurfaceEvent {
                kind: if is_expire {
                    EVENT_CLAIM_EXPIRE.to_owned()
                } else {
                    "surface.item.claim".to_owned()
                },
                world: WORLD.to_owned(),
                surface,
                item,
                actor,
                outcome: if executed {
                    "executed".to_owned()
                } else {
                    "refused:denied".to_owned()
                },
                at,
            })
            .collect();

        let summary = visitor_summary(&audit, since, through);
        prop_assert_eq!(summary.since, since);
        prop_assert_eq!(summary.through, through);

        let mut expected_exec: BTreeMap<SurfaceId, u64> = BTreeMap::new();
        let mut expected_refused: BTreeMap<SurfaceId, u64> = BTreeMap::new();
        let mut expected_stalled: BTreeMap<SurfaceId, BTreeSet<u64>> = BTreeMap::new();
        let mut in_window_count = 0usize;

        for ev in &audit {
            if since.is_some_and(|m| ev.at <= m) || ev.at > through {
                continue;
            }
            in_window_count += 1;
            if ev.outcome == "executed" {
                *expected_exec.entry(ev.surface.clone()).or_default() += 1;
                if ev.kind == EVENT_CLAIM_EXPIRE
                    && let Some(id) = ev.item
                {
                    expected_stalled
                        .entry(ev.surface.clone())
                        .or_default()
                        .insert(id);
                }
            } else {
                *expected_refused.entry(ev.surface.clone()).or_default() += 1;
            }
        }

        prop_assert_eq!(summary.is_quiet(), in_window_count == 0);
        if in_window_count == 0 {
            prop_assert_eq!(summary.to_text(), "nothing changed since your last visit");
        } else {
            let empty_stalled = BTreeSet::new();
            for (surface, delta) in &summary.surfaces {
                let exec_sum: u64 = delta.executed.values().sum();
                prop_assert_eq!(exec_sum, expected_exec.get(surface).copied().unwrap_or(0));
                prop_assert_eq!(
                    delta.refused,
                    expected_refused.get(surface).copied().unwrap_or(0)
                );
                prop_assert_eq!(
                    &delta.stalled_items,
                    expected_stalled.get(surface).unwrap_or(&empty_stalled)
                );
            }
        }
    }
}
