#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::agent_majority::{
    Entrant, PresenceRoster, ProfileStore, VISITOR_ROLE, VisitorError, WorldProfile,
    starter_visitor_role,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{DecideError, SURFACE_ACT_CHARGE, SharedEditQueue};
use id_caps::world_agents::AgentPresence;
use proptest::prelude::*;

proptest! {
    #[test]
    fn abuse_terms_rate_bounds_and_validation(
        burst in 0_u32..=(MAX_BURST + 50),
        window_secs in 0_u32..=(MAX_WINDOW_SECS + 50),
    ) {
        prop_assert!(AbuseTerms::default().validate().is_ok());

        let rate = RateTerms::new(burst, window_secs);
        // Current production rule: burst must also be >= window_secs
        // (a smaller burst would never refill).
        let valid = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;
        prop_assert_eq!(rate.validate().is_ok(), valid);
        if valid {
            let terms = AbuseTerms { chat: rate };
            prop_assert!(terms.validate().is_ok());
            let _limits = rate.bucket_limits();
            let _policy = terms.chat_policy();
        }
    }

    #[test]
    fn shared_review_queue_empty_invariants_and_charge(
        ttl in 1_u64..3_600,
        req_id in 1_u64..1_000,
        now in 100_u64..10_000,
    ) {
        prop_assert!(SURFACE_ACT_CHARGE.tool_calls > 0);
        let mut queue = SharedEditQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.expire(now).is_empty());

        let err = queue.deny(req_id, "owner-1", now).unwrap_err();
        prop_assert_eq!(err.clone(), DecideError::NotPending);
        prop_assert_eq!(err.code(), "not_pending");
    }

    #[test]
    fn agent_majority_profile_store_and_presence_roster_invariants(
        human_key_byte in 1_u8..120,
        agent_key_byte in 121_u8..250,
        now in 100_u64..10_000,
    ) {
        let store = ProfileStore::new("world-maj", "owner-1");
        prop_assert_eq!(store.version(), 0);
        prop_assert!(!store.profile().agent_majority);

        let maj = WorldProfile::agent_majority();
        prop_assert!(maj.agent_majority);
        prop_assert_eq!(maj.visitor_role.as_str(), VISITOR_ROLE);

        let mut roles = RoleRegistry::new("world-maj");
        roles.install_starters("owner-1", now);
        roles.upsert(starter_visitor_role(), "owner-1", now);

        let mut roster = PresenceRoster::new("world-maj");

        // Empty human name is refused with BadName.
        let bad_human = roster.enter(
            &roles,
            Entrant::Human {
                key: [human_key_byte; 32],
                name: "   ".to_owned(),
                role: VISITOR_ROLE.to_owned(),
            },
            now,
        );
        prop_assert_eq!(bad_human, Err(VisitorError::BadName));

        // Agent with empty owner is refused with MissingOwner.
        let bad_agent = roster.enter(
            &roles,
            Entrant::Agent(AgentPresence {
                agent_key: [agent_key_byte; 32],
                agent_label: "bot-1".to_owned(),
                owner: "  ".to_owned(),
                role: VISITOR_ROLE.to_owned(),
            }),
            now + 1,
        );
        prop_assert_eq!(bad_agent, Err(VisitorError::MissingOwner));

        // Valid human and valid agent both enter and appear in PresenceView.
        roster
            .enter(
                &roles,
                Entrant::Human {
                    key: [human_key_byte; 32],
                    name: "Alice".to_owned(),
                    role: VISITOR_ROLE.to_owned(),
                },
                now + 2,
            )
            .unwrap();
        roster
            .enter(
                &roles,
                Entrant::Agent(AgentPresence {
                    agent_key: [agent_key_byte; 32],
                    agent_label: "bot-1".to_owned(),
                    owner: "owner-1".to_owned(),
                    role: VISITOR_ROLE.to_owned(),
                }),
                now + 3,
            )
            .unwrap();

        let view = roster.view(&maj);
        prop_assert_eq!(view.humans, 1);
        prop_assert_eq!(view.agents, 1);
        prop_assert_eq!(view.lines.len(), 2);

        roster.leave(&[human_key_byte; 32]);
        let after_leave = roster.view(&maj);
        prop_assert_eq!(after_leave.humans, 0);
        prop_assert_eq!(after_leave.agents, 1);
    }
}
