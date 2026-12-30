//! Cross-module property-based tests for `agent_majority` and `shared_review`
//! (`2026-12-26T19:50:10Z`, Refs #4403, Refs #25105).

use id_caps::agent_majority::{
    Entrant, ParticipantKind, PresenceRoster, ProfileStore, ReviewProminence, VisitorDefaults,
    VisitorSummary, WorldProfile, starter_visitor_role, visitor_summary,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedDecision, SharedEditResolution, SurfaceSpend,
    requesting_agents, surface_refusal_digests,
};
use id_caps::work_surfaces::{EVENT_CLAIM_EXPIRE, EVENT_ITEM_CREATE, SurfaceEvent, SurfaceId};
use id_caps::world_agents::AgentPresence;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn make_event(
    idx: u8,
    at: u64,
    executed: bool,
    is_agent: bool,
    is_expire: bool,
    is_board: bool,
) -> SurfaceEvent {
    let surface = if is_board {
        SurfaceId::Board(format!("board-{}", idx % 3))
    } else {
        SurfaceId::Document(format!("doc-{}", idx % 3))
    };
    let kind = if is_expire {
        EVENT_CLAIM_EXPIRE.to_owned()
    } else {
        EVENT_ITEM_CREATE.to_owned()
    };
    let actor = if is_agent {
        format!("agent:a{:02}/visitor", idx % 4)
    } else {
        "owner:alice".to_owned()
    };
    let outcome = if executed {
        "executed".to_owned()
    } else {
        NOT_PERMITTED.to_owned()
    };
    SurfaceEvent {
        kind,
        world: "w".to_owned(),
        surface,
        item: Some(u64::from(idx) + 1),
        actor,
        outcome,
        at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_visitor_summary_and_refusal_digests_window_agreement(
        raw in prop::collection::vec((0u8..12, 0u64..400, any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()), 0..24),
        since in 0u64..200,
        span in 0u64..250,
    ) {
        let through = since.saturating_add(span);
        let events: Vec<SurfaceEvent> = raw
            .iter()
            .map(|&(idx, at, exec, is_agent, is_expire, is_board)| {
                make_event(idx, at, exec, is_agent, is_expire, is_board)
            })
            .collect();

        let summary = visitor_summary(&events, Some(since), through);
        let expected_in_window: usize = events
            .iter()
            .filter(|e| e.at > since && e.at <= through)
            .count();

        let counted: u64 = summary
            .surfaces
            .values()
            .map(|d| d.refused + d.executed.values().sum::<u64>())
            .sum();

        prop_assert_eq!(counted, expected_in_window as u64);
        prop_assert_eq!(summary.is_quiet(), expected_in_window == 0);

        let serialized = serde_json::to_string(&summary);
        prop_assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            let decoded: Result<VisitorSummary, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(summary));
        }

        let mut registry = RoleRegistry::new("w");
        let _ = registry.upsert(starter_visitor_role(), "owner:alice", 1);
        let digests = surface_refusal_digests(&events, &registry, since);
        for d in &digests {
            prop_assert!(d.first_at >= since);
            prop_assert!(d.first_at <= d.last_at);
            prop_assert!(d.count >= 1);
            prop_assert_eq!(d.role.as_str(), "visitor");
        }
    }

    #[test]
    fn prop_visitor_summary_monotonic_through_and_stalled_items(
        raw in prop::collection::vec((0u8..16, 1u64..300, any::<bool>(), any::<bool>()), 0..20),
        t1 in 1u64..150,
        delta in 0u64..150,
    ) {
        let t2 = t1.saturating_add(delta);
        let events: Vec<SurfaceEvent> = raw
            .iter()
            .map(|&(idx, at, exec, is_expire)| make_event(idx, at, exec, true, is_expire, true))
            .collect();

        let s1 = visitor_summary(&events, None, t1);
        let s2 = visitor_summary(&events, None, t2);

        let total_exec = |s: &VisitorSummary| -> u64 {
            s.surfaces.values().map(|d| d.executed.values().sum::<u64>()).sum()
        };
        let total_ref = |s: &VisitorSummary| -> u64 {
            s.surfaces.values().map(|d| d.refused).sum()
        };
        let total_stalled = |s: &VisitorSummary| -> usize {
            s.surfaces.values().map(|d| d.stalled_items.len()).sum()
        };

        prop_assert!(total_exec(&s2) >= total_exec(&s1));
        prop_assert!(total_ref(&s2) >= total_ref(&s1));
        prop_assert!(total_stalled(&s2) >= total_stalled(&s1));

        for e in events.iter().filter(|e| e.at <= t2 && e.outcome == "executed" && e.kind == EVENT_CLAIM_EXPIRE) {
            if let Some(item) = e.item {
                let present = s2
                    .surfaces
                    .get(&e.surface)
                    .is_some_and(|d| d.stalled_items.contains(&item));
                prop_assert!(present);
            }
        }
    }

    #[test]
    fn prop_surface_spend_and_requesting_agents_accounting(
        raw in prop::collection::vec((0u8..4, any::<bool>(), any::<bool>()), 0..24),
        res_agents in prop::collection::vec(0u8..6, 0..16),
    ) {
        let events: Vec<SurfaceEvent> = raw
            .iter()
            .enumerate()
            .map(|(i, &(idx, exec, is_agent))| {
                make_event(idx, (i as u64) + 10, exec, is_agent, false, true)
            })
            .collect();

        let spend = SurfaceSpend::from_audit(&events, &[], SURFACE_ACT_CHARGE);
        let mut expected_agent_calls = [0u64; 4];
        let mut expected_visitor_calls = 0u64;
        for &(idx, exec, is_agent) in &raw {
            if exec && is_agent {
                expected_agent_calls[usize::from(idx)] += SURFACE_ACT_CHARGE.tool_calls;
                expected_visitor_calls += SURFACE_ACT_CHARGE.tool_calls;
            }
        }
        for (i, &calls) in expected_agent_calls.iter().enumerate() {
            let label = format!("a{:02}", i);
            prop_assert_eq!(spend.agent(&label).tool_calls, calls);
        }
        prop_assert_eq!(spend.role("visitor").tool_calls, expected_visitor_calls);

        let resolutions: Vec<SharedEditResolution> = res_agents
            .iter()
            .enumerate()
            .map(|(i, &a)| SharedEditResolution {
                request_id: (i as u64) + 1,
                agent: format!("agent-{a}"),
                role: "visitor".to_owned(),
                kind: EVENT_ITEM_CREATE.to_owned(),
                surface: SurfaceId::Board("main".to_owned()),
                decision: SharedDecision::Denied,
                by: Some("owner:alice".to_owned()),
                at: 100 + (i as u64),
                executed_index: None,
            })
            .collect();
        let expected_set: BTreeSet<String> = res_agents.iter().map(|a| format!("agent-{a}")).collect();
        prop_assert_eq!(requesting_agents(&resolutions), expected_set);
    }

    #[test]
    fn prop_world_profile_and_presence_roster_ordering(
        agent_majority_flag in any::<bool>(),
        presence_emphasis in any::<bool>(),
        human_count in 0u8..5,
        agent_count in 0u8..5,
    ) {
        let mut profile = WorldProfile::ordinary();
        profile.agent_majority = agent_majority_flag;
        profile.visitor_defaults = VisitorDefaults {
            presence_emphasis,
            summary_cadence_secs: 900,
            review_prominence: ReviewProminence::Prominent,
        };

        let store = ProfileStore::new("w", "alice");
        prop_assert_eq!(store.version(), 0);

        let mut registry = RoleRegistry::new("w");
        let _ = registry.upsert(starter_visitor_role(), "owner:alice", 1);

        let mut roster = PresenceRoster::new("w");
        for h in 0..human_count {
            let mut key = [0u8; 32];
            key[0] = 1;
            key[1] = h;
            let res = roster.enter(
                &registry,
                Entrant::Human {
                    key,
                    name: format!("human-{h}"),
                    role: "visitor".to_owned(),
                },
                10 + u64::from(h),
            );
            prop_assert!(res.is_ok());
        }
        for a in 0..agent_count {
            let mut key = [0u8; 32];
            key[0] = 2;
            key[1] = a;
            let res = roster.enter(
                &registry,
                Entrant::Agent(AgentPresence {
                    agent_key: key,
                    agent_label: format!("bot-{a}"),
                    owner: "alice".to_owned(),
                    role: "visitor".to_owned(),
                }),
                100 + u64::from(a),
            );
            prop_assert!(res.is_ok());
        }

        let view = roster.view(&profile);
        prop_assert_eq!(view.humans, usize::from(human_count));
        prop_assert_eq!(view.agents, usize::from(agent_count));
        prop_assert_eq!(view.humans + view.agents, view.lines.len());

        if agent_majority_flag && presence_emphasis {
            let mut seen_agent = false;
            for line in &view.lines {
                if line.kind == ParticipantKind::Agent {
                    seen_agent = true;
                } else {
                    prop_assert!(!seen_agent);
                }
            }
        }
    }
}
