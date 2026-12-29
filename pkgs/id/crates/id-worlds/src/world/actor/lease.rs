//! Storage, replica, write-lease and admission checks for the world
//! actor, and lease handoff, recovery and failover. Extracted from
//! `actor.rs` for the production-line guard (#1411): moves only, no
//! behaviour change.

use super::*;

impl WorldActor {
    pub(super) fn check_storage(&self) -> Result<()> {
        ensure!(
            !self.storage_failed,
            "world storage failed; the world is read-only"
        );
        Ok(())
    }

    /// Refuse a local mutation on a read-only replica (F12.13), or when
    /// storage failed on a writer. Replicas carry no journal to append to
    /// and must never originate authoritative events.
    pub(super) fn check_not_replica(&self) -> Result<()> {
        ensure!(
            !self.read_only,
            "world is read-only (replica); local mutations are refused"
        );
        Ok(())
    }

    pub(super) fn check_writable(&self) -> Result<()> {
        self.check_not_replica()?;
        self.check_storage()?;
        self.check_do_lease()
    }

    pub(super) fn check_do_lease(&self) -> Result<()> {
        let lease = self.core.write_lease();
        lease
            .check_writer(
                DO_WRITE_LEASE_HOLDER,
                lease.epoch,
                self.core.clock().now_ms(),
            )
            .map_err(anyhow::Error::new)
    }

    pub(super) fn holds_live_do_lease(&self) -> bool {
        self.check_do_lease().is_ok()
    }

    /// Persist a DO-mediated ownership boundary before changing the live
    /// lease. The host adapter is responsible for authenticating this control
    /// request and meeting the drain/replay barrier before invoking it.
    pub(super) fn handoff_write_lease(
        &mut self,
        to: String,
        epoch: u64,
        expires_at_ms: Option<u64>,
    ) -> Result<u64> {
        self.check_not_replica()?;
        self.check_storage()?;
        ensure!(
            self.journal.is_some(),
            "write lease handoff requires a durable journal"
        );
        let from = self
            .core
            .write_lease()
            .holder
            .clone()
            .context("write lease has no current holder")?;
        ensure!(from != to, "write lease handoff must change holders");
        ensure!(
            from == DO_WRITE_LEASE_HOLDER || to == DO_WRITE_LEASE_HOLDER,
            "write lease handoff must include the DO authority"
        );
        // Expiry already fenced a native holder at the append gate, but
        // recovery must use revoke/grant, not handoff. Refuse here so an
        // expired term cannot be renewed by changing the holder.
        let now_ms = self.core.clock().now_ms();
        self.core
            .write_lease()
            .check_writer(&from, self.core.write_lease().epoch, now_ms)
            .map_err(anyhow::Error::new)?;
        if to == DO_WRITE_LEASE_HOLDER {
            ensure!(
                expires_at_ms.is_none(),
                "the DO write lease must not have a term expiry"
            );
        } else {
            ensure!(
                expires_at_ms.is_some_and(|expiry| expiry > now_ms),
                "a native write lease requires a future expiry"
            );
        }

        let outgoing_epoch = self.core.write_lease().epoch;
        // The handoff's journal position is the ownership boundary
        // (#13711): stamp the next position on the entry and on the
        // lease history in the same step, before the durable append.
        // If the append fails, `next_lease` is dropped and the
        // counter — derived from the history — never advanced, so
        // the retry reuses the same position.
        let position = self.core.next_lease_position();
        let mut next_lease = self.core.write_lease().clone();
        next_lease.apply_handoff(&from, &to, epoch, expires_at_ms, position)?;
        self.persist(JournalEntry::LeaseHandedOff {
            from,
            to,
            epoch,
            expires_at_ms,
            position,
        })?;
        self.core.write_lease = next_lease;
        // The incoming writer appends only past the replay barrier
        // (#13938 item 2): arm it at the mirror-confirmed position
        // for the outgoing epoch.
        self.core.arm_replay_barrier(outgoing_epoch);
        self.core.since_checkpoint = self.core.since_checkpoint.saturating_add(1);
        Ok(epoch)
    }

    /// Recover an expired native lease back to the DO (#13938 slice 1):
    /// journal `LeaseRevoked` for the expired holder, then journal
    /// `LeaseGranted` for the DO. The live lease advances to match the
    /// journaled prefix after each entry, so a crash — or a failed
    /// grant append — between the revoke and the grant leaves the
    /// world holder-less (writers refused `holder-lost`), never with
    /// two holders. Only an expired native holder may recover this
    /// way; a live term still needs a handoff. The host adapter
    /// authenticates this control request before invoking it.
    pub(super) fn recover_expired_lease(&mut self) -> Result<u64> {
        self.check_not_replica()?;
        self.check_storage()?;
        ensure!(
            self.journal.is_some(),
            "expired lease recovery requires a durable journal"
        );
        let now_ms = self.core.clock().now_ms();
        let lease = self.core.write_lease().clone();
        let former_holder = lease
            .holder
            .clone()
            .context("expired lease recovery has no current holder")?;
        ensure!(
            former_holder != DO_WRITE_LEASE_HOLDER,
            "expired lease recovery applies only to a native holder"
        );
        ensure!(
            lease.is_expired(now_ms),
            "expired lease recovery requires an expired term"
        );
        let revoke_epoch = lease
            .epoch
            .checked_add(1)
            .context("expired lease recovery epoch overflow")?;
        let grant_epoch = revoke_epoch
            .checked_add(1)
            .context("expired lease recovery epoch overflow")?;

        // Revoke the expired holder first. The position is stamped from
        // the lease history in the same serialized operation as the
        // append; if the append fails the history never advances, so a
        // retry reuses the same position and epoch.
        let revoke_position = self.core.next_lease_position();
        let mut revoked = lease.clone();
        revoked.apply_revoke(
            &former_holder,
            revoke_epoch,
            "term expired",
            revoke_position,
        )?;
        self.persist(JournalEntry::LeaseRevoked {
            former_holder: former_holder.clone(),
            epoch: revoke_epoch,
            reason: "term expired".to_owned(),
            position: revoke_position,
        })?;
        self.core.write_lease = revoked;
        self.core.since_checkpoint = self.core.since_checkpoint.saturating_add(1);

        // Grant the DO only after the revoke is durable. A failed
        // grant append leaves the live state holder-less with storage
        // failed latched: DO writes stay refused until the operator
        // repairs the journal, never resumed on an undurable grant.
        let grant_position = self.core.next_lease_position();
        let mut granted = self.core.write_lease().clone();
        granted.apply_grant(DO_WRITE_LEASE_HOLDER, grant_epoch, None, grant_position)?;
        self.persist(JournalEntry::LeaseGranted {
            holder: DO_WRITE_LEASE_HOLDER.to_owned(),
            epoch: grant_epoch,
            expires_at_ms: None,
            position: grant_position,
        })?;
        self.core.write_lease = granted;
        // Recovery is a writer takeover (#13938 item 2): the DO
        // appends only past the replay barrier for the expired
        // holder's epoch.
        self.core.arm_replay_barrier(lease.epoch);
        self.core.since_checkpoint = self.core.since_checkpoint.saturating_add(1);
        Ok(grant_epoch)
    }

    /// Execute a spill v2 automatic failover (design #5787 §1, #7572):
    /// plan from the journaled lease and the grantor-side pool, then
    /// journal the plan's entries in order. The live lease advances to
    /// match the journaled prefix after each entry, so a crash — or a
    /// failed grant append — between the revoke and the grant leaves
    /// the world holder-less (writers refused `holder-lost`), never
    /// with two holders. The host adapter authenticates this control
    /// request and supplies the pool observations and the journal tip;
    /// the returned execution names the grant position the successor
    /// must replay through before it may write.
    pub(super) fn failover_write_lease(
        &mut self,
        pool: &spill_pool::SpillPool,
        journal_tip: u64,
        max_catch_up_lag: u64,
        term_ms: u64,
    ) -> Result<spill_pool::FailoverExecution> {
        self.check_not_replica()?;
        self.check_storage()?;
        ensure!(
            self.journal.is_some(),
            "write lease failover requires a durable journal"
        );
        let now_ms = self.core.clock().now_ms();
        let plan = pool
            .plan_failover(
                self.core.write_lease(),
                now_ms,
                journal_tip,
                max_catch_up_lag,
            )
            .map_err(anyhow::Error::new)?;
        let execution = plan.execute(self.core.write_lease(), now_ms, term_ms)?;
        let entries = execution.entries().to_vec();
        let last = entries
            .len()
            .checked_sub(1)
            .context("write lease failover plan produced no journal entries")?;
        for (index, entry) in entries.into_iter().enumerate() {
            self.persist(entry)?;
            self.core.write_lease = if index == last {
                execution.resulting_lease().clone()
            } else {
                execution.intermediate_lease().clone()
            };
            self.core.since_checkpoint = self.core.since_checkpoint.saturating_add(1);
        }
        Ok(execution)
    }

    /// Policy-B admission, checked at every token-admission entry
    /// point (participant lookup, scope authorization, snapshot): a
    /// participant present at the verified cursor is an existing
    /// session and is never gated; anyone else is a NEW spectator and
    /// the installed gate must admit them at the current time. No gate
    /// installed is no check.
    pub(super) fn check_admission(&self, participant_id: u64) -> Result<()> {
        let Some(gate) = &self.admission_gate else {
            return Ok(());
        };
        gate.admit(participant_id, self.core.clock().now_ms())
            .map_err(|error| {
                anyhow::anyhow!("replica admission refused for new spectator: {error}")
            })
    }

    /// Bind a browser join to the exact active module it checked before
    /// connecting. Called in the same actor command as participant admission
    /// or snapshot creation, so an intervening install cannot pass on stale
    /// preflight state.
    pub(super) fn check_expected_module_hash(&self, expected: Option<&str>) -> Result<()> {
        if self.core.active_module_hash.as_deref() == expected {
            Ok(())
        } else {
            Err(anyhow::anyhow!("active module differs from verified join"))
        }
    }

    /// Bind join admission to the exact signed release declaration as well
    /// as its executable bytes. Two manifests can name the same module hash
    /// while carrying different capability message sets.
    pub(super) fn check_expected_release_identity(&self, expected: Option<&str>) -> Result<()> {
        let active = self
            .core
            .active_module_provenance
            .as_ref()
            .and_then(|provenance| match provenance {
                crate::world::ModuleProvenance::Bundle(bundle) => bundle
                    .release_manifest
                    .as_deref()
                    .map(crate::program_bundle::release_manifest_identity),
                _ => None,
            });
        if active.as_deref() == expected {
            Ok(())
        } else {
            Err(anyhow::anyhow!("active release differs from verified join"))
        }
    }

    pub(super) fn record_issued(
        &mut self,
        issued: (Participant, JoinCapability),
    ) -> Result<(Participant, JoinCapability)> {
        let entry = self
            .core
            .issued_entry(issued.0.id)
            .context("issued capability vanished")?;
        self.persist(entry)?;
        Ok(issued)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::{Arc, Mutex};

    use proptest::prelude::*;

    use super::*;

    struct NoopLeaseProgram;

    impl WorldProgram for NoopLeaseProgram {
        fn snapshot(&mut self) -> Result<Option<String>> {
            Ok(Some("{}".to_owned()))
        }
    }

    struct RecordingLeaseJournal {
        entries: Arc<Mutex<Vec<JournalEntry>>>,
    }

    impl WorldJournal for RecordingLeaseJournal {
        fn append(&mut self, entry: &JournalEntry) -> Result<()> {
            self.entries.lock().unwrap().push(entry.clone());
            Ok(())
        }
    }

    fn make_lease_actor(
        now_ms: u64,
        with_journal: bool,
    ) -> (
        WorldActor,
        Arc<crate::world::ManualClock>,
        Arc<Mutex<Vec<JournalEntry>>>,
    ) {
        let clock = Arc::new(crate::world::ManualClock::new(now_ms));
        let core =
            WorldCore::new_with_clock("lease-prop", WorldLimits::default(), clock.clone()).unwrap();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let journal: Option<Box<dyn WorldJournal>> = if with_journal {
            Some(Box::new(RecordingLeaseJournal {
                entries: entries.clone(),
            }))
        } else {
            None
        };
        let actor = WorldActor::for_test(core, Box::new(NoopLeaseProgram), journal);
        (actor, clock, entries)
    }

    proptest! {
        #[test]
        fn prop_check_writable_respects_replica_and_storage_flags(
            read_only in any::<bool>(),
            storage_failed in any::<bool>(),
        ) {
            let (mut actor, _clock, _entries) = make_lease_actor(1_000, true);
            actor.read_only = read_only;
            actor.storage_failed = storage_failed;

            prop_assert_eq!(actor.check_not_replica().is_ok(), !read_only);
            prop_assert_eq!(actor.check_storage().is_ok(), !storage_failed);
            prop_assert_eq!(actor.check_writable().is_ok(), !read_only && !storage_failed);
        }

        #[test]
        fn prop_handoff_write_lease_enforces_expiry_and_holder_rules(
            now_ms in 1_000_u64..=100_000,
            delta_ms in 0_u64..=50_000,
            future in any::<bool>(),
        ) {
            let (mut actor, _clock, entries) = make_lease_actor(now_ms, true);
            let start_epoch = actor.core.write_lease().epoch;
            let next_epoch = start_epoch + 1;
            let expires_at_ms = if future {
                Some(now_ms + delta_ms + 1)
            } else {
                Some(now_ms.saturating_sub(delta_ms))
            };

            let res = actor.handoff_write_lease("native-a".to_owned(), next_epoch, expires_at_ms);
            if future {
                prop_assert_eq!(res.unwrap(), next_epoch);
                prop_assert_eq!(actor.core.write_lease().holder.as_deref(), Some("native-a"));
                prop_assert_eq!(actor.core.write_lease().epoch, next_epoch);
                prop_assert!(!actor.holds_live_do_lease());
                let recorded = entries.lock().unwrap();
                prop_assert_eq!(recorded.len(), 2);
                prop_assert!(matches!(recorded[1], JournalEntry::LeaseHandedOff { .. }), "expected LeaseHandedOff");
            } else {
                prop_assert!(res.is_err());
                prop_assert!(actor.holds_live_do_lease());
                prop_assert_eq!(actor.core.write_lease().epoch, start_epoch);
                prop_assert!(entries.lock().unwrap().is_empty());
            }
        }

        #[test]
        fn prop_recover_expired_lease_requires_expired_native_holder(
            now_ms in 1_000_u64..=100_000,
            term_ms in 1_u64..=10_000,
            advance_ms in 0_u64..=20_000,
        ) {
            let (mut actor, clock, entries) = make_lease_actor(now_ms, true);
            let handoff_epoch = actor.core.write_lease().epoch + 1;
            actor
                .handoff_write_lease("native-b".to_owned(), handoff_epoch, Some(now_ms + term_ms))
                .unwrap();
            entries.lock().unwrap().clear();

            clock.advance(advance_ms);
            let res = actor.recover_expired_lease();
            if advance_ms < term_ms {
                prop_assert!(res.is_err());
                prop_assert_eq!(actor.core.write_lease().holder.as_deref(), Some("native-b"));
                prop_assert!(entries.lock().unwrap().is_empty());
            } else {
                let grant_epoch = res.unwrap();
                prop_assert_eq!(grant_epoch, handoff_epoch + 2);
                prop_assert!(actor.holds_live_do_lease());
                let recorded = entries.lock().unwrap();
                prop_assert_eq!(recorded.len(), 4);
                prop_assert!(matches!(recorded[1], JournalEntry::LeaseRevoked { .. }), "expected LeaseRevoked");
                prop_assert!(matches!(recorded[3], JournalEntry::LeaseGranted { .. }), "expected LeaseGranted");
            }
        }

        #[test]
        fn prop_check_expected_module_hash_exact_match(
            active in proptest::option::of("[a-f0-9]{8,16}"),
            expected in proptest::option::of("[a-f0-9]{8,16}"),
        ) {
            let (mut actor, _clock, _entries) = make_lease_actor(1_000, false);
            actor.core.active_module_hash = active.clone();
            prop_assert_eq!(
                actor.check_expected_module_hash(expected.as_deref()).is_ok(),
                active == expected
            );
        }
    }
}
