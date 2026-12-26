//! Property-based integration tests for `world::core::governance_grants` and
//! `world::core::governance_replay` through the public `WorldCore::restore`
//! journal replay boundary (Refs #20785).
//!
//! Verifies:
//! - Expulsion and admission journal replay round-trips and rejection of
//!   invalid state transitions (admitting non-expelled, duplicate expulsion).
//! - Account tag add/remove replay invariants and rejection of duplicate adds
//!   or removals of absent tags.
//! - Governance grant replay rejection for unknown participants and
//!   self-delegated grants.
//! - Admission lock set/clear replay invariants and rejection of clearing an
//!   absent lock.

use id_caps::admission_lock::{LockExpr, Verb};
use id_caps::governance::GovernanceScopes;
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, WorldCore, WorldLimits};
use proptest::prelude::*;

fn created_entry(world_id: &str) -> JournalEntry {
    JournalEntry::Created {
        version: MAX_JOURNAL_VERSION,
        world_id: world_id.to_owned(),
    }
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(vec![
        Verb::Enter,
        Verb::Use,
        Verb::Speak,
        Verb::Build,
        Verb::Delegate,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn expulsion_and_admission_journal_restore_roundtrip_and_invalid_transitions(
        subject in "[a-z][a-z0-9_-]{0,18}",
        by in prop::option::of("[0-9a-f]{16,32}"),
        at_ms in prop::option::of(any::<u64>()),
    ) {
        let world_id = "gov-replay-expel";

        // 1. Admitting a subject that was never expelled must fail replay.
        let bad_admit = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::Admitted {
                    subject: subject.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        );
        prop_assert!(bad_admit.is_err());

        // 2. Single expulsion marks the subject expelled.
        let expelled = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::Expelled {
                    subject: subject.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("expel restore failed: {err}")))?;
        prop_assert!(expelled.core.is_expelled(&subject));

        // 3. Duplicate expulsion for the same subject must fail replay.
        let dup_expel = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::Expelled {
                    subject: subject.clone(),
                    by: by.clone(),
                    at_ms,
                },
                JournalEntry::Expelled {
                    subject: subject.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        );
        prop_assert!(dup_expel.is_err());

        // 4. Expelled followed by Admitted restores non-expelled state.
        let readmitted = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::Expelled {
                    subject: subject.clone(),
                    by: by.clone(),
                    at_ms,
                },
                JournalEntry::Admitted {
                    subject: subject.clone(),
                    by,
                    at_ms,
                },
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("readmit restore failed: {err}")))?;
        prop_assert!(!readmitted.core.is_expelled(&subject));
    }

    #[test]
    fn tag_add_and_remove_journal_restore_invariants(
        subject in "[a-z][a-z0-9_-]{0,18}",
        tag in "[a-z][a-z0-9_-]{0,15}",
        by in prop::option::of("[0-9a-f]{16,32}"),
        at_ms in prop::option::of(any::<u64>()),
    ) {
        let world_id = "gov-replay-tags";

        // 1. Removing an absent tag must fail replay.
        let bad_remove = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::TagRemoved {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        );
        prop_assert!(bad_remove.is_err());

        // 2. Adding a tag makes it visible in tags_of.
        let added = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::TagAdded {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("tag add restore failed: {err}")))?;
        prop_assert!(added.core.tags_of(&subject).contains(&tag));

        // 3. Re-adding an already-present tag must fail replay.
        let dup_add = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::TagAdded {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: by.clone(),
                    at_ms,
                },
                JournalEntry::TagAdded {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: by.clone(),
                    at_ms,
                },
            ],
        );
        prop_assert!(dup_add.is_err());

        // 4. Add followed by remove clears the tag cleanly.
        let cleared = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::TagAdded {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by: by.clone(),
                    at_ms,
                },
                JournalEntry::TagRemoved {
                    subject: subject.clone(),
                    tag: tag.clone(),
                    by,
                    at_ms,
                },
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("tag clear restore failed: {err}")))?;
        prop_assert!(!cleared.core.tags_of(&subject).contains(&tag));
    }

    #[test]
    fn governance_grant_replay_rejects_unknown_participant_and_self_delegation(
        participant_id in 1u64..10_000u64,
        raw_bits in any::<u16>(),
    ) {
        let mask = GovernanceScopes::all_recognized().bits();
        let scopes = GovernanceScopes::from_bits(raw_bits & mask)
            .ok_or_else(|| TestCaseError::fail("masked governance bits must be valid"))?;
        let world_id = "gov-replay-grants";

        // Unknown participant without a prior Issued entry must fail replay.
        let unknown_root = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::GovernanceGranted {
                    participant_id,
                    scopes,
                    delegated_by: None,
                },
            ],
        );
        prop_assert!(unknown_root.is_err());

        // Self-delegated governance grant must also fail replay.
        let self_delegated = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::GovernanceGranted {
                    participant_id,
                    scopes,
                    delegated_by: Some(participant_id),
                },
            ],
        );
        prop_assert!(self_delegated.is_err());
    }

    #[test]
    fn lock_set_and_clear_journal_restore_rejects_clearing_absent_lock(
        verb in verb_strategy(),
        const_val in any::<bool>(),
        at_ms in prop::option::of(any::<u64>()),
    ) {
        let world_id = "gov-replay-locks";

        // 1. Clearing a verb lock that was never set must fail replay.
        let bad_clear = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::LockCleared {
                    domain: "world".to_owned(),
                    verb,
                    by: None,
                    at_ms,
                },
            ],
        );
        prop_assert!(bad_clear.is_err());

        // 2. LockSet followed by LockCleared restores cleanly.
        let ok_roundtrip = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::LockSet {
                    domain: "world".to_owned(),
                    verb,
                    lock: LockExpr::Const(const_val),
                    version: 1,
                    by: None,
                    at_ms,
                },
                JournalEntry::LockCleared {
                    domain: "world".to_owned(),
                    verb,
                    by: None,
                    at_ms,
                },
            ],
        );
        prop_assert!(ok_roundtrip.is_ok());

        // 3. Duplicate LockCleared after clearing must fail replay.
        let dup_clear = WorldCore::restore(
            world_id,
            WorldLimits::default(),
            vec![
                created_entry(world_id),
                JournalEntry::LockSet {
                    domain: "world".to_owned(),
                    verb,
                    lock: LockExpr::Const(const_val),
                    version: 1,
                    by: None,
                    at_ms,
                },
                JournalEntry::LockCleared {
                    domain: "world".to_owned(),
                    verb,
                    by: None,
                    at_ms,
                },
                JournalEntry::LockCleared {
                    domain: "world".to_owned(),
                    verb,
                    by: None,
                    at_ms,
                },
            ],
        );
        prop_assert!(dup_clear.is_err());
    }
}
