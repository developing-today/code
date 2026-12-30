//! Property-based tests for `world::core::admission_locks` and `world::core::operations` (Refs #20785).

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{
    CapabilityBounds, JOURNAL_VERSION_ADMISSION_LOCKS, JournalEntry, WorldCore, WorldLimits,
    WorldScopes,
};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

proptest! {
    #[test]
    fn admission_lock_replay_tag_and_speak_refusal_invariants(
        tag in "[a-z0-9_-]{1,16}",
        subject_suffix in "[a-z0-9]{1,12}",
        msg in "[a-zA-Z0-9 ]{1,48}".prop_filter(
            "non-empty chat message after trim",
            |m| !m.trim().is_empty(),
        ),
    ) {
        let subject = format!("acct-{subject_suffix}");
        let entries_locked = vec![
            JournalEntry::Created {
                world_id: "w-lock".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::LockSet {
                domain: "world".to_owned(),
                verb: Verb::Speak,
                lock: LockExpr::Const(false),
                version: 1,
                by: None,
                at_ms: None,
            },
            JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: None,
                at_ms: None,
            },
        ];

        let mut restored = WorldCore::restore("w-lock", WorldLimits::default(), entries_locked)
            .map_err(|err| TestCaseError::fail(format!("restore world with lock and tag: {err}")))?;
        prop_assert!(restored.core.tags_of(&subject).contains(&tag));

        let (_, token) = restored
            .core
            .issue_capability("Guest", WorldScopes::GUEST, CapabilityBounds::default())
            .map_err(|err| TestCaseError::fail(format!("issue guest capability: {err}")))?;

        // Speak lock refuses chat without leaking lock details, while JOIN snapshot still succeeds.
        let Err(chat_err) = restored.core.chat(&token, &msg) else {
            return Err(TestCaseError::fail("speak lock must refuse chat"));
        };
        prop_assert!(chat_err.to_string().contains("speak lock"));
        prop_assert!(restored.core.snapshot(&token).is_ok());

        // Clearing the lock and removing the tag via replay lifts the refusal and clears tags_of.
        let entries_cleared = vec![
            JournalEntry::Created {
                world_id: "w-lock".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::LockSet {
                domain: "world".to_owned(),
                verb: Verb::Speak,
                lock: LockExpr::Const(false),
                version: 1,
                by: None,
                at_ms: None,
            },
            JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: None,
                at_ms: None,
            },
            JournalEntry::LockCleared {
                domain: "world".to_owned(),
                verb: Verb::Speak,
                by: None,
                at_ms: None,
            },
            JournalEntry::TagRemoved {
                subject: subject.clone(),
                tag,
                by: None,
                at_ms: None,
            },
        ];

        let mut unlocked = WorldCore::restore("w-lock", WorldLimits::default(), entries_cleared)
            .map_err(|err| {
                TestCaseError::fail(format!("restore cleared lock and removed tag: {err}"))
            })?;
        prop_assert!(unlocked.core.tags_of(&subject).is_empty());
        let (_, open_token) = unlocked
            .core
            .issue_capability("Guest", WorldScopes::GUEST, CapabilityBounds::default())
            .map_err(|err| {
                TestCaseError::fail(format!("issue guest capability after clear: {err}"))
            })?;
        let seq_before = unlocked.core.current_sequence();
        let ev = unlocked
            .core
            .chat(&open_token, &msg)
            .map_err(|err| TestCaseError::fail(format!("chat succeeds after lock clear: {err}")))?;
        prop_assert_eq!(ev.sequence, seq_before + 1);
        prop_assert_eq!(unlocked.core.current_sequence(), seq_before + 1);
    }

    #[test]
    fn world_core_attenuation_sequence_and_revoke_tree_invariants(
        depth in 1usize..=5,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut core = WorldCore::new("w-ops", WorldLimits::default())
            .map_err(|err| TestCaseError::fail(format!("new world core: {err}")))?;
        prop_assert_eq!(core.world_id(), "w-ops");
        prop_assert_eq!(core.current_sequence(), 0);

        let (root_p, root_tok) = core
            .issue_capability("Root", WorldScopes::ALL, CapabilityBounds::default())
            .map_err(|err| TestCaseError::fail(format!("issue root capability: {err}")))?;

        let mut tokens = vec![root_tok.clone()];
        let mut expected_ids = vec![root_p.id];
        let mut parent_tok = root_tok.clone();
        for step in 0..depth {
            let (child_p, child_tok) = core
                .attenuate(
                    &parent_tok,
                    WorldScopes::ALL,
                    CapabilityBounds::default(),
                    &format!("Child-{step}"),
                )
                .map_err(|err| TestCaseError::fail(format!("attenuate capability: {err}")))?;
            expected_ids.push(child_p.id);
            tokens.push(child_tok.clone());
            parent_tok = child_tok;
        }

        // Every capability in the chain advances sequence strictly monotonically.
        for tok in &tokens {
            let before = core.current_sequence();
            let ev = core
                .input(tok, &payload)
                .map_err(|err| TestCaseError::fail(format!("input succeeds before revoke: {err}")))?;
            prop_assert_eq!(ev.sequence, before + 1);
            prop_assert_eq!(core.current_sequence(), before + 1);
        }

        let page = core
            .events_after(&root_tok, 0)
            .map_err(|err| TestCaseError::fail(format!("events_after: {err}")))?;
        prop_assert_eq!(page.current_sequence, (depth + 1) as u64);
        prop_assert_eq!(page.events.len(), depth + 1);
        for (idx, ev) in page.events.iter().enumerate() {
            prop_assert_eq!(ev.sequence, (idx + 1) as u64);
        }

        // Revoking root revokes the entire subtree and denies every capability in it.
        let revoked = core.revoke_tree(root_p.id);
        prop_assert_eq!(revoked.len(), expected_ids.len());
        for id in &expected_ids {
            prop_assert!(revoked.contains(id));
        }
        for tok in &tokens {
            prop_assert!(core.input(tok, &payload).is_err());
            prop_assert!(core.snapshot(tok).is_err());
        }
    }

    #[test]
    fn world_core_lock_replay_rejects_wrong_domain_zero_key_and_stale_version(
        bad_domain in "[a-z]{1,12}".prop_filter("non-world domain", |d| d != "world"),
        verb in arb_verb(),
    ) {
        let wrong_domain = vec![
            JournalEntry::Created {
                world_id: "w-bad".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::LockSet {
                domain: bad_domain,
                verb,
                lock: LockExpr::Const(true),
                version: 1,
                by: None,
                at_ms: None,
            },
        ];
        prop_assert!(WorldCore::restore("w-bad", WorldLimits::default(), wrong_domain).is_err());

        let zero_key = vec![
            JournalEntry::Created {
                world_id: "w-zero".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::LockSet {
                domain: "world".to_owned(),
                verb,
                lock: LockExpr::Key("0".repeat(64)),
                version: 1,
                by: None,
                at_ms: None,
            },
        ];
        prop_assert!(WorldCore::restore("w-zero", WorldLimits::default(), zero_key).is_err());

        let stale_version = vec![
            JournalEntry::Created {
                world_id: "w-ver".to_owned(),
                version: JOURNAL_VERSION_ADMISSION_LOCKS,
            },
            JournalEntry::LockSet {
                domain: "world".to_owned(),
                verb,
                lock: LockExpr::Const(true),
                version: 2,
                by: None,
                at_ms: None,
            },
            JournalEntry::LockSet {
                domain: "world".to_owned(),
                verb,
                lock: LockExpr::Const(false),
                version: 2,
                by: None,
                at_ms: None,
            },
        ];
        prop_assert!(WorldCore::restore("w-ver", WorldLimits::default(), stale_version).is_err());
    }
}
