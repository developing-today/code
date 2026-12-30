//! Property-based tests for `preflight_text` and `agent_majority` invariants.
//!
//! Run `085302z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    Entrant, ParticipantKind, PresenceRoster, ProfileStore, ReviewProminence, VISITOR_ROLE,
    VisitorDefaults, VisitorError, WorldProfile, starter_visitor_role,
};
use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::role_config::RoleRegistry;
use id_caps::world_agents::AgentPresence;
use proptest::prelude::*;

fn make_registry(world: &str, owner: &str, now: u64) -> RoleRegistry {
    let mut registry = RoleRegistry::new(world);
    registry.install_starters(owner, now);
    let _ = registry.upsert(starter_visitor_role(), owner, now);
    registry
}

proptest! {
    #[test]
    fn preflight_text_compatibility_is_order_invariant_and_bounded(
        declared_count in 0usize..6,
        offered_count in 0usize..6,
        scanned_count in 0usize..6,
        certified in any::<bool>(),
    ) {
        let declared_caps: BTreeSet<String> = (0..declared_count)
            .map(|i| format!("cap.decl.{i}"))
            .collect();
        let offered_caps: BTreeSet<String> = (0..offered_count)
            .map(|i| format!("cap.decl.{i}"))
            .collect();
        let scanned_caps: BTreeSet<String> = (0..scanned_count)
            .map(|i| format!("cap.decl.{i}"))
            .collect();

        let report = preflight(
            &DeclaredSide {
                capabilities: declared_caps,
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: scanned_caps,
                certified,
            },
            &OfferedSide {
                capabilities: offered_caps,
                components: BTreeSet::new(),
            },
        );

        let rendered = render_compatibility(&report);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }

        let mut reversed = report;
        reversed.disagreements.reverse();
        prop_assert_eq!(render_compatibility(&reversed), rendered);
    }

    #[test]
    fn preflight_text_refusal_is_deterministic_and_hides_internal_detail(
        cap_suffix in "[a-z]{1,10}",
        secret_suffix in "[a-z0-9]{4,12}",
        reason_idx in 0usize..4,
    ) {
        let cap_name = format!("cap.{cap_suffix}");
        let secret_detail = format!("INTERNAL_DIAG_{secret_suffix}");
        let reason = match reason_idx {
            0 => ShortfallReason::UnknownCapability,
            1 => ShortfallReason::NotOfferedByHost,
            2 => ShortfallReason::NotOfferedByClient,
            _ => ShortfallReason::DeniedByUser,
        };
        let refusal = PreflightRefusal {
            world_id: "world-085302z".to_owned(),
            release_digest: "digest-085302z".to_owned(),
            client_platform: "shell-085302z".to_owned(),
            shortfall: Some(ShortfallNode::Atom {
                cap: cap_name.clone(),
                param: None,
                reason,
                detail: secret_detail.clone(),
            }),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };

        let first = render_refusal(&refusal);
        let second = render_refusal(&refusal);
        prop_assert_eq!(&first, &second);
        prop_assert!(first.contains(&cap_name));
        prop_assert!(!first.contains(&secret_detail));
    }

    #[test]
    fn agent_majority_profile_store_and_presence_roster_invariants(
        cadence in 1u64..86_400,
        presence_emphasis in any::<bool>(),
        agent_byte in 1u8..120,
        human_byte in 121u8..250,
    ) {
        let world = "studio-085302z";
        let owner = "owner-085302z";
        let now = 1_800_000_000u64;
        let mut registry = make_registry(world, owner, now);
        let _ = registry.grant("participant", AgentId([agent_byte; 32]), owner, now);

        let mut store = ProfileStore::new(world, owner);
        let v0 = store.version();

        // Non-owner updates must be refused without advancing version.
        let non_owner_res = store.set(&registry, "intruder", WorldProfile::agent_majority(), now);
        prop_assert_eq!(non_owner_res, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.version(), v0);

        // Zero summary cadence must be refused as BadProfile.
        let mut bad_cadence = WorldProfile::agent_majority();
        bad_cadence.visitor_defaults.summary_cadence_secs = 0;
        prop_assert_eq!(
            store.set(&registry, owner, bad_cadence, now + 1),
            Err(VisitorError::BadProfile)
        );
        prop_assert_eq!(store.version(), v0);

        // Unknown visitor role must be refused as UnknownRole.
        let mut bad_role = WorldProfile::agent_majority();
        bad_role.visitor_role = "nonexistent-role".to_owned();
        prop_assert_eq!(
            store.set(&registry, owner, bad_role, now + 2),
            Err(VisitorError::UnknownRole)
        );
        prop_assert_eq!(store.version(), v0);

        // Valid owner update advances version by 1 and persists profile fields.
        let valid_profile = WorldProfile {
            agent_majority: true,
            visitor_role: VISITOR_ROLE.to_owned(),
            visitor_defaults: VisitorDefaults {
                presence_emphasis,
                summary_cadence_secs: cadence,
                review_prominence: ReviewProminence::Prominent,
            },
            ..WorldProfile::agent_majority()
        };
        let v1 = store.set(&registry, owner, valid_profile, now + 3);
        prop_assert_eq!(v1, Ok(v0 + 1));
        prop_assert_eq!(store.profile().visitor_defaults.summary_cadence_secs, cadence);

        // PresenceRoster tracks human and agent counts and preserves agent owner display.
        let mut roster = PresenceRoster::new(world);
        let enter_agent = roster.enter(
            &registry,
            Entrant::Agent(AgentPresence {
                agent_key: [agent_byte; 32],
                agent_label: "worker-bot".to_owned(),
                owner: owner.to_owned(),
                role: "participant".to_owned(),
            }),
            now + 4,
        );
        prop_assert_eq!(enter_agent, Ok(()));

        let enter_human = roster.enter(
            &registry,
            Entrant::Human {
                key: [human_byte; 32],
                name: "alex".to_owned(),
                role: VISITOR_ROLE.to_owned(),
            },
            now + 5,
        );
        prop_assert_eq!(enter_human, Ok(()));

        let view = roster.view(store.profile());
        prop_assert_eq!(view.agents, 1);
        prop_assert_eq!(view.humans, 1);
        prop_assert_eq!(view.lines.len(), 2);
        let agent_lines: Vec<_> = view
            .lines
            .iter()
            .filter(|line| line.kind == ParticipantKind::Agent)
            .collect();
        prop_assert_eq!(agent_lines.len(), 1);
        prop_assert_eq!(agent_lines[0].owner.as_deref(), Some(owner));
        prop_assert!(agent_lines[0].display.contains("agent"));
        prop_assert!(agent_lines[0].display.contains(owner));

        roster.leave(&[agent_byte; 32]);
        let after_leave = roster.view(store.profile());
        prop_assert_eq!(after_leave.agents, 0);
        prop_assert_eq!(after_leave.humans, 1);
    }
}
