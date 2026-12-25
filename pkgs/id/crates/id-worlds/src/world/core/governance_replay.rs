//! Replay of the membership and governance entries: expulsions and
//! admissions (#18842), governance grants, admission locks and tags
//! (#21488) and charter adoptions (#21495). Kept beside `restore` so the
//! replay loop stays a dispatcher.

use super::*;

impl WorldCore {
    /// Replay one membership or governance entry. Any other entry is a
    /// caller bug and is refused.
    pub(crate) fn restore_governance_entry(&mut self, entry: JournalEntry) -> Result<()> {
        match entry {
            JournalEntry::Expelled { subject, by, at_ms } => {
                self.restore_expulsion(subject, Expulsion { by, at_ms })
            }
            JournalEntry::Admitted { subject, .. } => self.restore_admission(&subject),
            JournalEntry::LockSet {
                domain,
                verb,
                lock,
                version,
                ..
            } => self.restore_lock_set(&domain, verb, lock, version),
            JournalEntry::LockCleared { domain, verb, .. } => {
                self.restore_lock_clear(&domain, verb)
            }
            JournalEntry::TagAdded { subject, tag, .. } => self.restore_tag_add(subject, tag),
            JournalEntry::TagRemoved { subject, tag, .. } => {
                self.restore_tag_remove(&subject, &tag)
            }
            JournalEntry::GovernanceGranted {
                participant_id,
                scopes,
                delegated_by,
            } => {
                self.validate_governance_assignment(participant_id, scopes, delegated_by)?;
                self.apply_governance_assignment(participant_id, scopes, delegated_by);
                Ok(())
            }
            JournalEntry::CharterAdopted {
                charter,
                version,
                effective_at_ms,
                ..
            } => self.restore_charter_adopted(charter, version, effective_at_ms),
            _ => anyhow::bail!("not a membership or governance journal entry"),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn fresh_core() -> WorldCore {
        WorldCore::new("world-gov-replay-prop", WorldLimits::default()).unwrap()
    }

    proptest! {
        #[test]
        fn expulsion_and_admission_replay_round_trip(
            subject in "[a-z0-9_-]{1,24}",
            by in proptest::option::of("[0-9a-f]{64}"),
            at_ms in proptest::option::of(any::<u64>()),
        ) {
            let mut core = fresh_core();
            prop_assert!(!core.is_expelled(&subject));

            // Admitting an account that is not expelled must fail.
            prop_assert!(core.restore_governance_entry(JournalEntry::Admitted {
                subject: subject.clone(),
                by: by.clone(),
                at_ms,
            }).is_err(), "expected restore to fail");

            // Expulsion marks the subject expelled.
            core.restore_governance_entry(JournalEntry::Expelled {
                subject: subject.clone(),
                by: by.clone(),
                at_ms,
            }).unwrap();
            prop_assert!(core.is_expelled(&subject));

            // Re-expelling an already-expelled subject must fail.
            prop_assert!(core.restore_governance_entry(JournalEntry::Expelled {
                subject: subject.clone(),
                by: by.clone(),
                at_ms,
            }).is_err(), "expected restore to fail");

            // Admission clears the expulsion cleanly.
            core.restore_governance_entry(JournalEntry::Admitted {
                subject: subject.clone(),
                by,
                at_ms,
            }).unwrap();
            prop_assert!(!core.is_expelled(&subject));
        }

        #[test]
        fn tag_add_and_remove_replay_invariants(
            subject in "[a-z0-9_-]{1,24}",
            tag in "[a-z][a-z0-9_-]{0,15}",
            by in proptest::option::of("[0-9a-f]{64}"),
            at_ms in proptest::option::of(any::<u64>()),
        ) {
            let mut core = fresh_core();
            prop_assert!(!core.tags_of(&subject).contains(&tag));

            // Removing an absent tag must fail.
            prop_assert!(core.restore_governance_entry(JournalEntry::TagRemoved {
                subject: subject.clone(),
                tag: tag.clone(),
                by: by.clone(),
                at_ms,
            }).is_err(), "expected restore to fail");

            // Adding a new tag succeeds and is visible in tags_of.
            core.restore_governance_entry(JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: by.clone(),
                at_ms,
            }).unwrap();
            prop_assert!(core.tags_of(&subject).contains(&tag));

            // Re-adding an already-present tag must fail.
            prop_assert!(core.restore_governance_entry(JournalEntry::TagAdded {
                subject: subject.clone(),
                tag: tag.clone(),
                by: by.clone(),
                at_ms,
            }).is_err(), "expected restore to fail");

            // Removing the tag clears it cleanly.
            core.restore_governance_entry(JournalEntry::TagRemoved {
                subject: subject.clone(),
                tag: tag.clone(),
                by,
                at_ms,
            }).unwrap();
            prop_assert!(!core.tags_of(&subject).contains(&tag));
        }

        #[test]
        fn non_governance_entries_are_refused(
            world_id in "[a-z0-9-]{1,24}",
            version in any::<u32>(),
        ) {
            let mut core = fresh_core();
            let err = core
                .restore_governance_entry(JournalEntry::Created { world_id, version })
                .unwrap_err();
            prop_assert!(err.to_string().contains("not a membership or governance journal entry"));
        }
    }
}
