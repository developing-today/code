//! Property-based invariants for `id_worlds::world::WorldCore` operations:
//! capability issuance, use-budget exhaustion, scope attenuation, cascading
//! revocation, and `events_after` cursor semantics.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/core/operations.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world::{CapabilityBounds, WorldCore, WorldLimits, WorldScopes};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

fn name_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{1,16}"
}

fn chat_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{1,40}".prop_filter("non-blank chat", |s| !s.trim().is_empty())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn use_bounded_capability_enforces_exact_action_budget(
        world_id in world_id_strategy(),
        name in name_strategy(),
        budget in 1_u32..=6,
        payload in proptest::collection::vec(any::<u8>(), 1..=24),
    ) {
        let core = WorldCore::new(world_id.clone(), WorldLimits::default());
        prop_assert!(core.is_ok());
        let Ok(mut core) = core else { return Ok(()) };

        prop_assert_eq!(core.world_id(), world_id.as_str());
        prop_assert_eq!(core.current_sequence(), 0);
        prop_assert_eq!(core.policy().isolation, core.isolation());

        let bounds = CapabilityBounds {
            expires_at: None,
            uses: Some(budget),
        };
        let issued = core.issue_capability(&name, WorldScopes::JOIN.union(WorldScopes::INPUT), bounds);
        prop_assert!(issued.is_ok());
        let Ok((_participant, token)) = issued else { return Ok(()) };

        for step in 1..=u64::from(budget) {
            let ev = core.input(&token, &payload);
            prop_assert!(ev.is_ok(), "input within budget must succeed");
            if let Ok(ev) = ev {
                prop_assert_eq!(ev.sequence, step);
                prop_assert_eq!(core.current_sequence(), step);
            }
        }

        // Exhausted capability must refuse further inputs and new snapshots.
        prop_assert!(core.input(&token, &payload).is_err());
        prop_assert!(core.snapshot(&token).is_err());
        prop_assert_eq!(core.current_sequence(), u64::from(budget));
    }

    #[test]
    fn attenuation_refuses_widening_and_revoke_tree_cascades_idempotently(
        world_id in world_id_strategy(),
        parent_name in name_strategy(),
        child_name in name_strategy(),
        grandchild_name in name_strategy(),
        msg in chat_strategy(),
    ) {
        let core = WorldCore::new(world_id, WorldLimits::default());
        prop_assert!(core.is_ok());
        let Ok(mut core) = core else { return Ok(()) };

        // Current contract: WorldScopes::attenuate requires the delegating
        // capability to hold DELEGATE, so the parent (and the child, which
        // itself delegates to the grandchild) are issued with it.
        let parent = core.issue_capability(
            &parent_name,
            WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::DELEGATE),
            CapabilityBounds::default(),
        );
        prop_assert!(parent.is_ok());
        let Ok((parent_p, parent_tok)) = parent else { return Ok(()) };

        // Attempting to widen scopes with INPUT must fail.
        prop_assert!(
            core.attenuate(
                &parent_tok,
                WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::INPUT),
                CapabilityBounds::default(),
                &child_name,
            )
            .is_err()
        );

        let child = core.attenuate(
            &parent_tok,
            WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::DELEGATE),
            CapabilityBounds::default(),
            &child_name,
        );
        prop_assert!(child.is_ok());
        let Ok((child_p, child_tok)) = child else { return Ok(()) };

        let grandchild = core.attenuate(
            &child_tok,
            WorldScopes::JOIN,
            CapabilityBounds::default(),
            &grandchild_name,
        );
        prop_assert!(grandchild.is_ok());
        let Ok((grandchild_p, grandchild_tok)) = grandchild else { return Ok(()) };

        // Grandchild has JOIN only, so chat is refused while snapshot succeeds.
        prop_assert!(core.chat(&grandchild_tok, &msg).is_err());
        prop_assert!(core.snapshot(&grandchild_tok).is_ok());
        prop_assert!(core.chat(&child_tok, &msg).is_ok());

        // Revoking the root revokes parent, child, and grandchild exactly once.
        let revoked = core.revoke_tree_by(parent_p.id, None);
        prop_assert_eq!(revoked.len(), 3);
        prop_assert!(revoked.contains(&parent_p.id));
        prop_assert!(revoked.contains(&child_p.id));
        prop_assert!(revoked.contains(&grandchild_p.id));

        // Second revocation is idempotent and returns empty.
        prop_assert!(core.revoke_tree(parent_p.id).is_empty());
        prop_assert!(core.chat(&parent_tok, &msg).is_err());
        prop_assert!(core.chat(&child_tok, &msg).is_err());
        prop_assert!(core.snapshot(&grandchild_tok).is_err());
    }

    #[test]
    fn events_after_flags_cursor_ahead_and_projects_chat_by_scope(
        world_id in world_id_strategy(),
        speaker_name in name_strategy(),
        observer_name in name_strategy(),
        msg in chat_strategy(),
    ) {
        let core = WorldCore::new(world_id, WorldLimits::default());
        prop_assert!(core.is_ok());
        let Ok(mut core) = core else { return Ok(()) };

        let speaker = core.issue_capability(
            &speaker_name,
            WorldScopes::JOIN.union(WorldScopes::CHAT).union(WorldScopes::HISTORY),
            CapabilityBounds::default(),
        );
        let observer = core.issue_capability(
            &observer_name,
            WorldScopes::JOIN,
            CapabilityBounds::default(),
        );
        prop_assert!(speaker.is_ok() && observer.is_ok());
        let (Ok((_, speaker_tok)), Ok((_, observer_tok))) = (speaker, observer) else {
            return Ok(());
        };

        let ev = core.chat(&speaker_tok, &msg);
        prop_assert!(ev.is_ok());

        let speaker_page = core.events_after(&speaker_tok, 0);
        let observer_page = core.events_after(&observer_tok, 0);
        prop_assert!(speaker_page.is_ok() && observer_page.is_ok());
        if let (Ok(sp), Ok(op)) = (speaker_page, observer_page) {
            prop_assert_eq!(sp.current_sequence, 1);
            prop_assert_eq!(op.current_sequence, 1);
            prop_assert!(!sp.needs_snapshot);
            prop_assert!(!op.needs_snapshot);
            prop_assert_eq!(sp.events.len(), 1);
            // Observer lacks CHAT and HISTORY, so chat is withheld by projection.
            prop_assert!(op.events.is_empty());
        }

        // Cursor ahead of current_sequence forces resnapshot.
        let ahead = core.events_after(&speaker_tok, 2);
        prop_assert!(ahead.is_ok());
        if let Ok(ahead) = ahead {
            prop_assert!(ahead.needs_snapshot);
            prop_assert!(ahead.events.is_empty());
        }
    }
}
