// Admission locks and account tags (#21488): the world domain's lock edits
// and tag changes, each gated on a world power.

use super::*;

use super::membership::recorded_by;
use crate::world::core::admission_locks::WORLD_LOCK_DOMAIN;
use id_caps::admission_lock::{LockExpr, Verb};
use id_caps::world_powers::{WorldPowers, power_to_change_tag};

impl WorldActor {
    /// Run one of the admission-lock commands, auditing every change
    /// like other admin commands (#21488).
    pub(in crate::world::actor) fn run_admission_command(&mut self, command: WorldCommand) {
        match command {
            WorldCommand::SetWorldLock {
                authority,
                verb,
                lock,
                reply,
            } => {
                let result = self.set_world_lock(&authority, verb, lock);
                self.audit_admin_result(
                    authority_identity(&authority),
                    "SetWorldLock",
                    serde_json::json!({
                        "domain": "world",
                        "verb": verb.name(),
                        "version": result.as_ref().ok(),
                    }),
                    result.is_ok(),
                );
                let _ = reply.send(result);
            }
            WorldCommand::ClearWorldLock {
                authority,
                verb,
                reply,
            } => {
                let result = self.clear_world_lock(&authority, verb);
                let changed = matches!(result, Ok(true));
                self.audit_admin_result(
                    authority_identity(&authority),
                    "ClearWorldLock",
                    serde_json::json!({"domain": "world", "verb": verb.name(), "changed": changed}),
                    result.is_ok(),
                );
                let _ = reply.send(result);
            }
            WorldCommand::WorldLocks { authority, reply } => {
                let _ = reply.send(self.world_locks(&authority));
            }
            WorldCommand::TestWorldLock {
                authority,
                verb,
                subject,
                scopes,
                reply,
            } => {
                let _ = reply.send(self.test_world_lock(&authority, verb, &subject, scopes));
            }
            WorldCommand::AddTag {
                authority,
                subject,
                tag,
                reply,
            } => {
                let result = self.add_tag(&authority, &subject, &tag);
                let changed = matches!(result, Ok(true));
                self.audit_admin_result(
                    authority_identity(&authority),
                    "AddTag",
                    serde_json::json!({"subject": subject, "tag": tag, "changed": changed}),
                    result.is_ok(),
                );
                let _ = reply.send(result);
            }
            WorldCommand::RemoveTag {
                authority,
                subject,
                tag,
                reply,
            } => {
                let result = self.remove_tag(&authority, &subject, &tag);
                let changed = matches!(result, Ok(true));
                self.audit_admin_result(
                    authority_identity(&authority),
                    "RemoveTag",
                    serde_json::json!({"subject": subject, "tag": tag, "changed": changed}),
                    result.is_ok(),
                );
                let _ = reply.send(result);
            }
            _ => unreachable!("run_admission_command takes admission commands only"),
        }
    }

    /// Refuse unless `authority` holds `power`.
    fn require_power(&self, authority: &Authority, power: WorldPowers, what: &str) -> Result<()> {
        if authority
            .world_powers(self.core.directory())
            .contains(power)
        {
            return Ok(());
        }
        let name = power.names().next().unwrap_or("unknown");
        Err(crate::directory::Refusal::Forbidden(format!(
            "only a holder of the {name} power {what}"
        ))
        .into())
    }

    /// Set the world's lock for `verb` (#21488, power `EDIT_LOCKS`).
    /// Returns the new version. The lock is journaled before it takes
    /// effect, so a failed append leaves the old lock standing.
    pub(in crate::world::actor) fn set_world_lock(
        &mut self,
        authority: &Authority,
        verb: Verb,
        lock: LockExpr,
    ) -> Result<u64> {
        self.check_writable()?;
        self.require_power(authority, WorldPowers::EDIT_LOCKS, "edits locks")?;
        self.core
            .validate_admission_lock(WORLD_LOCK_DOMAIN, verb, &lock)?;
        let version = self.core.next_lock_version(verb);
        self.persist(JournalEntry::LockSet {
            domain: WORLD_LOCK_DOMAIN.to_owned(),
            verb,
            lock: lock.clone(),
            version,
            by: recorded_by(authority),
            at_ms: Some(self.core.clock().now_ms()),
        })?;
        self.core
            .restore_lock_set(WORLD_LOCK_DOMAIN, verb, lock, version)?;
        Ok(version)
    }

    /// Clear the world's lock for `verb` (#21488, power `EDIT_LOCKS`).
    /// Returns `false` when the verb had no lock.
    pub(in crate::world::actor) fn clear_world_lock(
        &mut self,
        authority: &Authority,
        verb: Verb,
    ) -> Result<bool> {
        self.check_writable()?;
        self.require_power(authority, WorldPowers::EDIT_LOCKS, "edits locks")?;
        if self.core.admission_lock(verb).is_none() {
            return Ok(false);
        }
        self.persist(JournalEntry::LockCleared {
            domain: WORLD_LOCK_DOMAIN.to_owned(),
            verb,
            by: recorded_by(authority),
            at_ms: Some(self.core.clock().now_ms()),
        })?;
        self.core.restore_lock_clear(WORLD_LOCK_DOMAIN, verb)?;
        Ok(true)
    }

    /// The world's locks (#21488, power `SEE_LOCKS`), by verb.
    pub(in crate::world::actor) fn world_locks(
        &self,
        authority: &Authority,
    ) -> Result<Vec<WorldLockInfo>> {
        self.require_power(authority, WorldPowers::SEE_LOCKS, "reads locks")?;
        Ok(Verb::ALL
            .into_iter()
            .filter_map(|verb| {
                self.core.admission_lock(verb).map(|stored| WorldLockInfo {
                    verb,
                    lock: stored.lock.clone(),
                    version: stored.version,
                })
            })
            .collect())
    }

    /// Dry-run the world's `verb` lock against the account `subject`
    /// (#21488 slice 4b, power `SEE_LOCKS`). Changes nothing.
    pub(in crate::world::actor) fn test_world_lock(
        &self,
        authority: &Authority,
        verb: Verb,
        subject: &str,
        scopes: Option<WorldScopes>,
    ) -> Result<LockTest> {
        self.require_power(authority, WorldPowers::SEE_LOCKS, "tests locks")?;
        ensure!(
            self.core.directory().account(subject).is_some(),
            "unknown account {subject:?}"
        );
        Ok(self.core.test_admission_lock(subject, verb, scopes))
    }

    /// Put `tag` on the account `subject` (#21488). The `muted` tag needs
    /// the `MUTE` power, any other the `TAG` power. Returns `false` when
    /// the account already carries it.
    pub(in crate::world::actor) fn add_tag(
        &mut self,
        authority: &Authority,
        subject: &str,
        tag: &str,
    ) -> Result<bool> {
        self.check_writable()?;
        self.require_power(authority, power_to_change_tag(tag), "changes this tag")?;
        ensure!(
            self.core.directory().account(subject).is_some(),
            "unknown account {subject:?}"
        );
        if self.core.tags_of(subject).contains(tag) {
            return Ok(false);
        }
        self.core.check_new_tag(subject, tag)?;
        self.persist(JournalEntry::TagAdded {
            subject: subject.to_owned(),
            tag: tag.to_owned(),
            by: recorded_by(authority),
            at_ms: Some(self.core.clock().now_ms()),
        })?;
        self.core
            .restore_tag_add(subject.to_owned(), tag.to_owned())?;
        Ok(true)
    }

    /// Take `tag` off the account `subject` (#21488), under the same power
    /// as adding it. Returns `false` when the account does not carry it.
    pub(in crate::world::actor) fn remove_tag(
        &mut self,
        authority: &Authority,
        subject: &str,
        tag: &str,
    ) -> Result<bool> {
        self.check_writable()?;
        self.require_power(authority, power_to_change_tag(tag), "changes this tag")?;
        if !self.core.tags_of(subject).contains(tag) {
            return Ok(false);
        }
        self.persist(JournalEntry::TagRemoved {
            subject: subject.to_owned(),
            tag: tag.to_owned(),
            by: recorded_by(authority),
            at_ms: Some(self.core.clock().now_ms()),
        })?;
        self.core.restore_tag_remove(subject, tag)?;
        Ok(true)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::{Arc, Mutex};

    use proptest::prelude::*;

    use super::*;

    struct NoopAdmissionProgram;

    impl WorldProgram for NoopAdmissionProgram {
        fn snapshot(&mut self) -> Result<Option<String>> {
            Ok(Some("{}".to_owned()))
        }
    }

    struct RecordingAdmissionJournal {
        entries: Arc<Mutex<Vec<JournalEntry>>>,
    }

    impl WorldJournal for RecordingAdmissionJournal {
        fn append(&mut self, entry: &JournalEntry) -> Result<()> {
            self.entries.lock().unwrap().push(entry.clone());
            Ok(())
        }
    }

    fn make_admission_actor() -> (WorldActor, Arc<Mutex<Vec<JournalEntry>>>) {
        let clock = Arc::new(crate::world::ManualClock::new(10_000));
        let core =
            WorldCore::new_with_clock("admission-prop", WorldLimits::default(), clock).unwrap();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let journal: Box<dyn WorldJournal> = Box::new(RecordingAdmissionJournal {
            entries: entries.clone(),
        });
        let actor = WorldActor::for_test(core, Box::new(NoopAdmissionProgram), Some(journal));
        (actor, entries)
    }

    proptest! {
        #[test]
        fn prop_set_and_clear_world_lock_round_trip(
            verb_idx in 0_usize..Verb::ALL.len(),
            allow_all in any::<bool>(),
            repeats in 1_u64..=4,
        ) {
            let (mut actor, entries) = make_admission_actor();
            let verb = Verb::ALL[verb_idx];
            let lock = if allow_all {
                LockExpr::AllOf(Vec::new())
            } else {
                LockExpr::AnyOf(Vec::new())
            };

            let mut prev_version = 0_u64;
            for _ in 0..repeats {
                let version = actor
                    .set_world_lock(&Authority::Admin, verb, lock.clone())
                    .unwrap();
                prop_assert!(version > prev_version);
                prev_version = version;
            }

            let locks = actor.world_locks(&Authority::Admin).unwrap();
            prop_assert_eq!(locks.len(), 1);
            prop_assert_eq!(locks[0].verb, verb);
            prop_assert_eq!(locks[0].version, prev_version);

            prop_assert!(actor.clear_world_lock(&Authority::Admin, verb).unwrap());
            prop_assert!(!actor.clear_world_lock(&Authority::Admin, verb).unwrap());
            prop_assert!(actor.world_locks(&Authority::Admin).unwrap().is_empty());
            // Main's append funnel (#13938 item 1) journals a stamp entry
            // immediately ahead of every mutation entry, so each set/clear
            // persist appends exactly two journal entries.
            prop_assert_eq!(entries.lock().unwrap().len(), 2 * ((repeats as usize) + 1));
        }

        #[test]
        fn prop_lock_mutations_refused_when_replica_or_storage_failed(
            verb_idx in 0_usize..Verb::ALL.len(),
            read_only in any::<bool>(),
            storage_failed in any::<bool>(),
        ) {
            prop_assume!(read_only || storage_failed);
            let (mut actor, entries) = make_admission_actor();
            actor.read_only = read_only;
            actor.storage_failed = storage_failed;
            let verb = Verb::ALL[verb_idx];

            prop_assert!(
                actor
                    .set_world_lock(&Authority::Admin, verb, LockExpr::AllOf(Vec::new()))
                    .is_err()
            );
            prop_assert!(actor.clear_world_lock(&Authority::Admin, verb).is_err());
            prop_assert!(entries.lock().unwrap().is_empty());
        }

        #[test]
        fn prop_unknown_account_tag_and_test_lock_refused_without_journaling(
            subject in "[a-z0-9_-]{3,16}",
            tag in "[a-z]{2,10}",
            verb_idx in 0_usize..Verb::ALL.len(),
        ) {
            let (mut actor, entries) = make_admission_actor();
            let verb = Verb::ALL[verb_idx];

            prop_assert!(actor.add_tag(&Authority::Admin, &subject, &tag).is_err());
            prop_assert!(
                actor
                    .test_world_lock(&Authority::Admin, verb, &subject, None)
                    .is_err()
            );
            prop_assert!(!actor.remove_tag(&Authority::Admin, &subject, &tag).unwrap());
            prop_assert!(entries.lock().unwrap().is_empty());
        }
    }
}
