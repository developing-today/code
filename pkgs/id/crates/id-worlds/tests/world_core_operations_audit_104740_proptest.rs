//! Property-based and unit audit tests for `id_worlds::world::core::operations`.
//!
//! Run `104740` — strictly additive audit coverage for `WorldCore` synchronous
//! capability, delegation, revocation, chat/input sequencing, snapshot, and
//! `events_after` projection/resnapshot invariants.
//!
//! Refs #20785

use std::collections::BTreeSet;
use std::sync::Arc;

use id_worlds::world::{CapabilityBounds, ManualClock, WorldCore, WorldLimits, WorldScopes};
use proptest::prelude::*;

const BASE_EPOCH_MS: u64 = 1_700_000_000_000;

fn new_world(name: &str) -> anyhow::Result<WorldCore> {
    let clock = Arc::new(ManualClock::new(BASE_EPOCH_MS));
    WorldCore::new_with_clock(name, WorldLimits::default(), clock)
}

#[test]
fn attenuation_enforces_scope_subset_and_cascading_revoke_tree() -> anyhow::Result<()> {
    let mut core = new_world("audit-ops-104740")?;
    assert_eq!(core.world_id(), "audit-ops-104740");
    let start_seq = core.current_sequence();

    let (root, root_tok) = core.issue_capability(
        "Root",
        WorldScopes::JOIN | WorldScopes::CHAT | WorldScopes::DELEGATE,
        CapabilityBounds::default(),
    )?;
    assert_eq!(core.current_sequence(), start_seq);

    // Escalation beyond root's scopes (INPUT not held) must fail.
    assert!(
        core.attenuate(
            &root_tok,
            WorldScopes::JOIN | WorldScopes::INPUT,
            CapabilityBounds::default(),
            "Escalated",
        )
        .is_err()
    );

    let (child, child_tok) = core.attenuate(
        &root_tok,
        WorldScopes::JOIN | WorldScopes::CHAT,
        CapabilityBounds::default(),
        "Child",
    )?;

    assert!(core.snapshot(&root_tok).is_ok());
    assert!(core.snapshot(&child_tok).is_ok());

    let revoked: BTreeSet<u64> = core.revoke_tree(root.id).into_iter().collect();
    assert!(revoked.contains(&root.id));
    assert!(revoked.contains(&child.id));

    assert!(core.snapshot(&root_tok).is_err());
    assert!(core.snapshot(&child_tok).is_err());
    assert!(core.chat(&child_tok, "after revoke").is_err());
    assert!(core.events_after(&child_tok, 0).is_err());
    Ok(())
}

#[test]
fn events_after_projects_chat_by_scope_and_flags_future_cursor() -> anyhow::Result<()> {
    let mut core = new_world("audit-ops-proj-104740")?;
    let (_, chatter) = core.issue_capability(
        "Chatter",
        WorldScopes::JOIN | WorldScopes::CHAT,
        CapabilityBounds::default(),
    )?;
    let (_, observer) =
        core.issue_capability("Observer", WorldScopes::JOIN, CapabilityBounds::default())?;

    let ev = core.chat(&chatter, "hello world")?;
    assert_eq!(ev.sequence, core.current_sequence());

    let chatter_page = core.events_after(&chatter, 0)?;
    assert!(!chatter_page.needs_snapshot);
    assert!(chatter_page.events.iter().any(|e| e.sequence == ev.sequence));

    let observer_page = core.events_after(&observer, 0)?;
    assert!(!observer_page.needs_snapshot);
    assert!(observer_page.events.iter().all(|e| e.sequence != ev.sequence));

    let future_page = core.events_after(&chatter, core.current_sequence().saturating_add(1))?;
    assert!(future_page.needs_snapshot);
    assert!(future_page.events.is_empty());

    let max_page = core.events_after(&chatter, u64::MAX)?;
    assert!(max_page.needs_snapshot);
    assert!(max_page.events.is_empty());
    Ok(())
}

#[test]
fn bind_author_key_succeeds_for_valid_key_and_rejects_revoked_token() -> anyhow::Result<()> {
    let mut core = new_world("audit-ops-key-104740")?;
    let (participant, tok) = core.issue_capability(
        "Signer",
        WorldScopes::JOIN | WorldScopes::INPUT,
        CapabilityBounds::default(),
    )?;
    let bound_id = core.bind_author_key(&tok, [7u8; 32])?;
    assert_eq!(bound_id, participant.id);
    assert!(core.signed_moves().is_empty());

    let _ = core.revoke_tree(participant.id);
    assert!(core.bind_author_key(&tok, [9u8; 32]).is_err());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_chat_and_input_advance_sequence_monotonically_and_match_snapshot(
        chats in prop::collection::vec("[a-zA-Z0-9 _-]{1,40}", 1..8),
        inputs in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=24), 1..6),
    ) {
        let mut core = new_world("audit-ops-seq-104740")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (_, tok) = core
            .issue_capability(
                "Actor",
                WorldScopes::JOIN | WorldScopes::CHAT | WorldScopes::INPUT,
                CapabilityBounds::default(),
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut expected_seq = core.current_sequence();
        for line in &chats {
            let ev = core
                .chat(&tok, line)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            expected_seq = expected_seq.saturating_add(1);
            prop_assert_eq!(ev.sequence, expected_seq);
            prop_assert_eq!(core.current_sequence(), expected_seq);
        }
        for payload in &inputs {
            let ev = core
                .input(&tok, payload)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            expected_seq = expected_seq.saturating_add(1);
            prop_assert_eq!(ev.sequence, expected_seq);
            prop_assert_eq!(core.current_sequence(), expected_seq);
        }

        let snap = core
            .snapshot(&tok)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(snap.current_sequence, expected_seq);

        let page = core
            .events_after(&tok, 0)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!page.needs_snapshot);
        let mut prev = 0u64;
        for ev in &page.events {
            prop_assert!(ev.sequence > prev);
            prop_assert!(ev.sequence <= expected_seq);
            prev = ev.sequence;
        }
    }

    #[test]
    fn prop_events_after_future_cursor_always_sets_needs_snapshot(
        chat_count in 0usize..6,
        delta in 1u64..100_000u64,
    ) {
        let mut core = new_world("audit-ops-future-104740")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (_, tok) = core
            .issue_capability(
                "Viewer",
                WorldScopes::JOIN | WorldScopes::CHAT,
                CapabilityBounds::default(),
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        for i in 0..chat_count {
            let _ = core
                .chat(&tok, &format!("msg-{i}"))
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let cursor = core.current_sequence().saturating_add(delta);
        let page = core
            .events_after(&tok, cursor)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(page.needs_snapshot);
        prop_assert!(page.events.is_empty());
    }

    #[test]
    fn prop_attenuated_delegation_chain_revokes_entire_subtree(depth in 1usize..=5) {
        let mut core = new_world("audit-ops-chain-104740")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let scopes = WorldScopes::JOIN | WorldScopes::DELEGATE;
        let (root, root_tok) = core
            .issue_capability("Node0", scopes, CapabilityBounds::default())
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut ids = BTreeSet::new();
        ids.insert(root.id);
        let mut tokens = vec![root_tok];

        for level in 1..=depth {
            let Some(parent_tok) = tokens.last() else {
                return Err(TestCaseError::fail("missing parent token"));
            };
            let (child, child_tok) = core
                .attenuate(
                    parent_tok,
                    scopes,
                    CapabilityBounds::default(),
                    &format!("Node{level}"),
                )
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            ids.insert(child.id);
            tokens.push(child_tok);
        }

        for tok in &tokens {
            prop_assert!(core.snapshot(tok).is_ok());
        }

        let revoked: BTreeSet<u64> = core.revoke_tree(root.id).into_iter().collect();
        prop_assert_eq!(revoked, ids);
        for tok in &tokens {
            prop_assert!(core.snapshot(tok).is_err());
        }
    }
}
