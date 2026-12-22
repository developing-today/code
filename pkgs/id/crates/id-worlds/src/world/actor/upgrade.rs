//! Program upgrade that carries the running state, and the checkpoint
//! fold for an oversized carried state. Extracted from `actor.rs` for
//! the production-line guard (#1411): moves only, no behaviour change.

use super::*;

impl WorldActor {
    /// Replace the running program with `replacement`, which starts from
    /// the running program's state instead of `init(seed)` (#8546).
    ///
    /// Every fallible step runs before anything is journaled or swapped:
    /// the running program's verified snapshot, the carry through
    /// [`upgrade_program`] (its size bound and exact round trip), the
    /// replacement's start from that state, and a re-snapshot proving the
    /// replacement holds exactly the carried state. Any refusal leaves the
    /// old program running and the journal untouched. On success the
    /// ordinary `ProgramInstalled` event is journaled in one transaction
    /// with the carried state, so a restart restores the same program in
    /// the same state.
    pub(super) fn upgrade_program_carrying_state(
        &mut self,
        module_hash: String,
        seed: u64,
        provenance: Option<ModuleProvenance>,
        upgraded_by: Option<u64>,
        trust: Option<TrustDecision>,
        mut replacement: Box<dyn WorldProgram>,
    ) -> Result<WorldEvent> {
        self.check_writable()?;
        ensure!(
            self.program_healthy && self.pending_transfer_replays.is_empty(),
            "world program is not healthy; its state cannot be carried into an upgrade"
        );
        let Some(from_module_hash) = self.core.active_module_hash.clone() else {
            anyhow::bail!("world has no installed program to upgrade");
        };
        let sequence = self
            .core
            .sequence
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("world sequence exhausted"))?;
        let current = self
            .program
            .snapshot()
            .context("running program failed to snapshot its state")?
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "running program cannot snapshot its state, so it cannot be upgraded"
                )
            })?;
        let mut running = RunningProgram {
            version: 0,
            snapshot: ProgramSnapshot::new(current.clone().into_bytes())
                .encode()
                .context("running program state does not fit a program snapshot")?,
        };
        upgrade_program(&mut running, 0, None)?;
        let carried = String::from_utf8(ProgramSnapshot::decode(&running.snapshot)?.state)
            .context("carried program state is not text")?;
        ensure!(
            carried == current,
            "program state did not carry across exactly"
        );
        replacement
            .restore_state(&carried)
            .context("replacement program cannot start from the carried state")?;
        let started = replacement
            .snapshot()
            .context("replacement program failed to snapshot the carried state")?
            .ok_or_else(|| anyhow::anyhow!("replacement program cannot snapshot its state"))?;
        ensure!(
            started == carried,
            "replacement program does not hold the carried state exactly"
        );
        let records = program_records(replacement.as_mut())
            .context("upgraded world program records failed")?
            .unwrap_or_default();
        let candidate = WorldEvent {
            sequence,
            participant_id: 0,
            kind: WorldEventKind::ProgramInstalled {
                module_hash: module_hash.clone(),
                seed,
                provenance: provenance.clone(),
                trust,
            },
        };
        let mut entries = vec![JournalEntry::Committed {
            event: candidate.clone(),
        }];
        if let Some(by) = upgraded_by {
            entries.push(JournalEntry::BuilderInstalled {
                by,
                module_hash: module_hash.clone(),
                seed,
            });
        }
        let carried_entry = JournalEntry::ProgramStateCarried {
            sequence,
            from_module_hash,
            snapshot: carried,
        };
        let carried_line = serde_json::to_vec(&carried_entry)
            .context("encode the carried program state")?
            .len()
            .saturating_add(1);
        entries.push(carried_entry);
        self.persist_transaction(&entries)?;
        let event = self.core.commit_prepared(candidate)?;
        self.core.active_module_hash = Some(module_hash);
        self.core.active_module_provenance = provenance;
        self.core.active_seed = seed;
        // The carried state already reflects every handoff transfer the
        // old program applied, so none is replayed into the replacement;
        // and because the program's state continues, so do the requests,
        // forms, subscriptions and ticks it was tracking.
        self.program = replacement;
        self.compaction_off = false;
        self.republished(records, event.sequence);
        let _ = self.event_sender.send(event.clone());
        if carried_line > super::replication::MAX_REPLICATION_PAYLOAD_BYTES {
            self.fold_oversized_carried_state(carried_line);
        }
        Ok(event)
    }

    /// Fold a carried state too large for one replication payload into a
    /// checkpoint straight away (#8546). A checkpoint's parts are bounded
    /// below the payload limit, so a replica never meets the oversized
    /// entry. The upgrade itself already committed: a checkpoint that
    /// cannot be taken leaves the complete journal in place, and the feed's
    /// own compaction-on-demand still applies.
    pub(super) fn fold_oversized_carried_state(&mut self, encoded_size: usize) {
        if self.read_only || self.storage_failed {
            return;
        }
        let started = std::time::Instant::now();
        let Some(journal) = self.journal.as_mut() else {
            return;
        };
        match compact_journal(&mut self.core, self.program.as_mut(), journal.as_mut()) {
            Ok(true) => {
                #[cfg(feature = "sandbox-exec")]
                if let Err(error) = self.persist_function_tick_runtime() {
                    self.storage_failed = true;
                    tracing::error!(
                        "function runtime cursor refresh after compaction failed: {error:#}"
                    );
                }
                self.metrics.record_checkpoint(started.elapsed());
                self.publish_replication_reset();
            }
            Ok(false) => {
                tracing::warn!(
                    "world {}: carried program state of {encoded_size} encoded bytes was not \
                     checkpointed: the program cannot snapshot",
                    self.core.world_id
                );
                self.compaction_off = true;
            }
            Err(error) => {
                tracing::warn!(
                    "world {}: carried program state of {encoded_size} encoded bytes was not \
                     checkpointed: {error:#}",
                    self.core.world_id
                );
                self.compaction_off = true;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    struct CarryProgram {
        state: String,
        fail_restore: bool,
        corrupt_snapshot: bool,
    }

    impl CarryProgram {
        fn healthy(state: String) -> Self {
            Self {
                state,
                fail_restore: false,
                corrupt_snapshot: false,
            }
        }
    }

    impl WorldProgram for CarryProgram {
        fn snapshot(&mut self) -> Result<Option<String>> {
            if self.corrupt_snapshot {
                Ok(Some(format!("corrupted:{}", self.state)))
            } else {
                Ok(Some(self.state.clone()))
            }
        }

        fn restore_state(&mut self, snapshot: &str) -> Result<()> {
            if self.fail_restore {
                anyhow::bail!("simulated restore refusal");
            }
            self.state = snapshot.to_owned();
            Ok(())
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn prop_upgrade_carrying_state_preserves_state_and_advances_sequence(
            state in "[ -~]{0,128}",
            old_hash in "[0-9a-f]{16}",
            new_hash in "[0-9a-f]{16}",
            seed in any::<u64>(),
            upgraded_by in prop::option::of(any::<u64>()),
        ) {
            let mut core = WorldCore::new("upgrade-prop", WorldLimits::default()).unwrap();
            core.active_module_hash = Some(old_hash);
            let prev_seq = core.sequence;
            let mut actor = WorldActor::for_test(
                core,
                Box::new(CarryProgram::healthy(state.clone())),
                None,
            );

            let replacement = Box::new(CarryProgram::healthy(String::new()));
            let event = actor
                .upgrade_program_carrying_state(
                    new_hash.clone(),
                    seed,
                    None,
                    upgraded_by,
                    None,
                    replacement,
                )
                .unwrap();

            prop_assert_eq!(event.sequence, prev_seq + 1);
            prop_assert_eq!(actor.core.sequence, prev_seq + 1);
            prop_assert_eq!(actor.core.active_module_hash.as_deref(), Some(new_hash.as_str()));
            prop_assert_eq!(actor.core.active_seed, seed);
            prop_assert_eq!(actor.program.snapshot().unwrap().as_deref(), Some(state.as_str()));
        }

        #[test]
        fn prop_upgrade_carrying_state_rolls_back_atomically_on_failure(
            state in "[ -~]{0,96}",
            old_hash in "[0-9a-f]{16}",
            new_hash in "[0-9a-f]{16}",
            seed in any::<u64>(),
            mode in 0_u8..5,
        ) {
            let mut core = WorldCore::new("upgrade-rollback", WorldLimits::default()).unwrap();
            if mode != 0 {
                core.active_module_hash = Some(old_hash.clone());
            }
            let prev_seq = core.sequence;
            let prev_hash = core.active_module_hash.clone();
            let prev_seed = core.active_seed;
            let mut actor = WorldActor::for_test(
                core,
                Box::new(CarryProgram::healthy(state.clone())),
                None,
            );

            if mode == 1 {
                actor.program_healthy = false;
            } else if mode == 2 {
                actor.read_only = true;
            }

            let replacement = Box::new(CarryProgram {
                state: String::new(),
                fail_restore: mode == 3,
                corrupt_snapshot: mode == 4,
            });

            let res = actor.upgrade_program_carrying_state(
                new_hash,
                seed,
                None,
                None,
                None,
                replacement,
            );
            prop_assert!(res.is_err());
            prop_assert_eq!(actor.core.sequence, prev_seq);
            prop_assert_eq!(actor.core.active_module_hash, prev_hash);
            prop_assert_eq!(actor.core.active_seed, prev_seed);
            prop_assert_eq!(actor.program.snapshot().unwrap().as_deref(), Some(state.as_str()));
        }
    }
}
