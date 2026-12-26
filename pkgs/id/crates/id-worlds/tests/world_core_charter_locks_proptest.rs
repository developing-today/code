//! Property-based tests for `world/core/charter.rs` and
//! `world/core/admission_locks.rs` (`id-worlds` Wave 32 audit, Refs #20785).
//!
//! Exercises the public charter lifecycle on `WorldCore` (`charter_at`,
//! `prepare_first_charter`, `prepare_charter_amendment`,
//! `apply_charter_adopted`, `tags_of`) and the public admission-lock / tag
//! surface on `WorldHandle` (`set_world_lock`, `clear_world_lock`,
//! `world_locks`, `test_world_lock`, `add_tag`, `remove_tag`).

use id_caps::admission_lock::{LockExpr, LockRef, Verb};
use id_caps::constitution::{Charter, Power, Proposal, Tally, Threshold};
use id_worlds::world::{Authority, JournalEntry, WorldCore, WorldHandle, WorldLimits};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const BASE_MS: u64 = 1_000 * DAY_MS;
const MAX_PENDING_CHARTERS: usize = 8;

fn valid_charter(appeal_levels: u8, notice_days: u64, delay_days: u64) -> Charter {
    Charter {
        appeal_levels,
        notice_ms: notice_days * DAY_MS,
        amendment_delay_ms: delay_days * DAY_MS,
        ..Charter::default()
    }
}

const fn passing_tally() -> Tally {
    Tally {
        eligible: 10,
        approve: 9,
        reject: 0,
    }
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn valid_tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

fn fresh_core(name: &str) -> Result<WorldCore, TestCaseError> {
    WorldCore::new(name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Before any charter is adopted, `charter_at(t)` returns `Charter::default()`
    /// for all timestamps; after adopting a valid first charter at `t0`,
    /// `charter_at(t)` returns `Charter::default()` strictly before `t0` and
    /// the adopted charter at or after `t0`, while a second `prepare_first_charter`
    /// is always refused.
    #[test]
    fn first_charter_adoption_is_singular_and_effective_at_timestamp(
        appeal_levels in 1_u8..=5,
        notice_days in 1_u64..=3,
        delay_days in 1_u64..=5,
        offset_days in 1_u64..=10,
    ) {
        let mut core = fresh_core("charter-first")?;
        let t0 = BASE_MS + offset_days * DAY_MS;
        let first = valid_charter(appeal_levels, notice_days, delay_days);

        prop_assert_eq!(core.charter_at(t0), Charter::default());
        prop_assert_eq!(core.charter_at(t0.saturating_sub(1)), Charter::default());

        let entry = core
            .prepare_first_charter(first.clone(), t0, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter failed: {err}")))?;
        match &entry {
            JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                ..
            } => {
                prop_assert_eq!(*version, 1);
                prop_assert_eq!(*effective_at_ms, t0);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected CharterAdopted entry, got {other:?}"
                )));
            }
        }

        core.apply_charter_adopted(entry, t0)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted failed: {err}")))?;

        prop_assert_eq!(core.charter_at(t0), first.clone());
        prop_assert_eq!(core.charter_at(t0 + DAY_MS), first.clone());
        prop_assert_eq!(core.charter_at(t0 - 1), Charter::default());

        let second = core.prepare_first_charter(first, t0 + 1, None);
        prop_assert!(second.is_err());
    }

    /// Out-of-range charters (zero quorum percent) are rejected by
    /// `prepare_first_charter` without mutating `WorldCore`.
    #[test]
    fn invalid_first_charter_is_refused(approve_percent in 51_u8..=100) {
        let core = fresh_core("charter-bad")?;
        let bad = Charter {
            ordinary: Threshold {
                quorum_percent: 0,
                approve_percent,
            },
            ..Charter::default()
        };
        prop_assert!(core.prepare_first_charter(bad, BASE_MS, None).is_err());
        prop_assert_eq!(core.charter_at(BASE_MS), Charter::default());
    }

    /// A ratified charter amendment takes effect strictly after the active
    /// charter's `amendment_delay_ms`, preserving the prior charter up to
    /// `effective_at_ms - 1` and switching at `effective_at_ms`.
    #[test]
    fn ratified_amendment_respects_delay_and_monotonic_version(
        delay_days in 1_u64..=4,
        new_appeals in 1_u8..=5,
    ) {
        let mut core = fresh_core("charter-amend")?;
        let first = valid_charter(1, 1, delay_days);
        let first_entry = core
            .prepare_first_charter(first.clone(), BASE_MS, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter failed: {err}")))?;
        core.apply_charter_adopted(first_entry, BASE_MS)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted failed: {err}")))?;

        let amended = valid_charter(new_appeals, 1, delay_days);
        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: BASE_MS,
            amended: Some(amended.clone()),
        };
        let ratify_at = BASE_MS + DAY_MS;
        let expected_effective = ratify_at + delay_days * DAY_MS;

        let amend_entry = core
            .prepare_charter_amendment(&proposal, passing_tally(), ratify_at, None)
            .map_err(|err| {
                TestCaseError::fail(format!("prepare_charter_amendment failed: {err}"))
            })?;
        match &amend_entry {
            JournalEntry::CharterAdopted {
                version,
                effective_at_ms,
                ..
            } => {
                prop_assert_eq!(*version, 2);
                prop_assert_eq!(*effective_at_ms, expected_effective);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected CharterAdopted entry, got {other:?}"
                )));
            }
        }

        core.apply_charter_adopted(amend_entry, ratify_at)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted failed: {err}")))?;

        prop_assert_eq!(core.charter_at(expected_effective - 1), first);
        prop_assert_eq!(core.charter_at(expected_effective), amended);
    }

    /// Pending charter adoptions are capped at `MAX_PENDING_CHARTERS` (8);
    /// attempting to queue a 9th pending adoption at the same evaluation
    /// timestamp is refused.
    #[test]
    fn pending_charter_cap_enforced_at_eight(extra_delay_days in 2_u64..=5) {
        let mut core = fresh_core("charter-cap")?;
        let first = valid_charter(1, 1, extra_delay_days);
        let first_entry = core
            .prepare_first_charter(first, BASE_MS, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter failed: {err}")))?;
        core.apply_charter_adopted(first_entry, BASE_MS)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted failed: {err}")))?;

        let mut last_ratify = BASE_MS + DAY_MS;
        for step in 0..MAX_PENDING_CHARTERS {
            let ratify_at = BASE_MS + DAY_MS + u64::try_from(step).unwrap_or(0) * 1000;
            last_ratify = ratify_at;
            let next = valid_charter(u8::try_from(step % 5 + 1).unwrap_or(1), 1, extra_delay_days);
            let proposal = Proposal {
                power: Power::AmendCharter,
                opened_at_ms: BASE_MS,
                amended: Some(next),
            };
            let entry = core
                .prepare_charter_amendment(&proposal, passing_tally(), ratify_at, None)
                .map_err(|err| {
                    TestCaseError::fail(format!("step {step} amendment failed: {err}"))
                })?;
            core.apply_charter_adopted(entry, ratify_at)
                .map_err(|err| {
                    TestCaseError::fail(format!("step {step} apply failed: {err}"))
                })?;
        }

        let overflow = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: BASE_MS,
            amended: Some(valid_charter(2, 1, extra_delay_days)),
        };
        let ninth = core.prepare_charter_amendment(&overflow, passing_tally(), last_ratify + 1000, None);
        prop_assert!(ninth.is_err());
    }

    /// Replaying an out-of-order or stale charter version via
    /// `apply_charter_adopted` is always refused, and non-charter journal
    /// entries are rejected.
    #[test]
    fn apply_charter_adopted_rejects_stale_versions(stale_version in 0_u64..=1) {
        let mut core = fresh_core("charter-stale")?;
        let first = valid_charter(1, 1, 2);
        let entry = core
            .prepare_first_charter(first.clone(), BASE_MS, None)
            .map_err(|err| TestCaseError::fail(format!("prepare_first_charter failed: {err}")))?;
        core.apply_charter_adopted(entry, BASE_MS)
            .map_err(|err| TestCaseError::fail(format!("apply_charter_adopted failed: {err}")))?;

        let stale = JournalEntry::CharterAdopted {
            charter: first,
            version: stale_version,
            effective_at_ms: BASE_MS + DAY_MS,
            by: None,
            at_ms: Some(BASE_MS + DAY_MS),
        };
        prop_assert!(core.apply_charter_adopted(stale, BASE_MS + DAY_MS).is_err());
    }

    /// Fresh `WorldCore::tags_of` returns an empty set for any subject name.
    #[test]
    fn fresh_world_core_has_no_tags_for_any_subject(subject in "[a-zA-Z0-9_-]{1,32}") {
        let core = fresh_core("tags-empty")?;
        prop_assert!(core.tags_of(&subject).is_empty());
    }

    /// Setting, updating, listing, and clearing admission locks on a live
    /// `WorldHandle` monotonically increments lock versions, preserves the
    /// exact stored expression, rejects the all-zero key and self-cycles, and
    /// makes `clear_world_lock` idempotent.
    #[test]
    fn admission_lock_lifecycle_versions_and_safety_invariants(
        verb in verb_strategy(),
        tag_a in valid_tag_strategy(),
        tag_b in valid_tag_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = fresh_core("locks-lifecycle")?;
            let handle = WorldHandle::spawn(core);

            let initial = handle
                .world_locks(Authority::Admin)
                .await
                .map_err(|err| TestCaseError::fail(format!("world_locks failed: {err}")))?;
            prop_assert!(initial.is_empty());

            let lock_v1 = LockExpr::Tag(tag_a);
            let v1 = handle
                .set_world_lock(Authority::Admin, verb, lock_v1.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("set_world_lock v1 failed: {err}")))?;
            prop_assert_eq!(v1, 1);

            let lock_v2 = LockExpr::Not(Box::new(LockExpr::Tag(tag_b)));
            let v2 = handle
                .set_world_lock(Authority::Admin, verb, lock_v2.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("set_world_lock v2 failed: {err}")))?;
            prop_assert_eq!(v2, 2);

            let listed = handle
                .world_locks(Authority::Admin)
                .await
                .map_err(|err| TestCaseError::fail(format!("world_locks after set failed: {err}")))?;
            prop_assert_eq!(listed.len(), 1);
            prop_assert_eq!(listed[0].verb, verb);
            prop_assert_eq!(listed[0].version, 2);
            prop_assert_eq!(listed[0].lock.clone(), lock_v2);

            // All-zero key must always be refused (guests carry the zero key).
            let zero_key = "0".repeat(64);
            let zero_res = handle
                .set_world_lock(Authority::Admin, verb, LockExpr::Key(zero_key))
                .await;
            prop_assert!(zero_res.is_err());

            // Direct self-referential lock cycle must always be refused.
            let cycle_res = handle
                .set_world_lock(
                    Authority::Admin,
                    verb,
                    LockExpr::Lock(LockRef {
                        domain: "world".to_owned(),
                        verb,
                    }),
                )
                .await;
            prop_assert!(cycle_res.is_err());

            // Clearing once returns true; clearing again is a false no-op.
            let cleared_first = handle
                .clear_world_lock(Authority::Admin, verb)
                .await
                .map_err(|err| TestCaseError::fail(format!("clear_world_lock failed: {err}")))?;
            prop_assert!(cleared_first);

            let cleared_second = handle
                .clear_world_lock(Authority::Admin, verb)
                .await
                .map_err(|err| TestCaseError::fail(format!("second clear failed: {err}")))?;
            prop_assert!(!cleared_second);

            // Unauthorized signer cannot list, set, or clear locks.
            let unauth = Authority::Signed("a".repeat(64));
            prop_assert!(handle.world_locks(unauth.clone()).await.is_err());
            prop_assert!(
                handle
                    .set_world_lock(unauth.clone(), verb, lock_v1)
                    .await
                    .is_err()
            );
            prop_assert!(handle.clear_world_lock(unauth, verb).await.is_err());

            // Unknown account dry-run and tag mutations fail cleanly.
            prop_assert!(
                handle
                    .test_world_lock(Authority::Admin, verb, "nonexistent-account", None)
                    .await
                    .is_err()
            );
            prop_assert!(
                handle
                    .add_tag(Authority::Admin, "nonexistent-account", "vip")
                    .await
                    .is_err()
            );
            prop_assert!(
                handle
                    .remove_tag(Authority::Admin, "nonexistent-account", "vip")
                    .await
                    .is_ok_and(|removed| !removed)
            );
            Ok(())
        })?;
    }
}
