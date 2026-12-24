//! The world charter (#21495, the design's #6004 checklist).
//!
//! [`id_caps::constitution`] decides what a vote may do; this module keeps
//! the charter a world runs under and journals each adoption. The world
//! admin sets the first charter, effective at once. After that only a
//! community amendment that [`ratify`] passes under the charter in force
//! changes it, and it takes effect after that charter's amendment delay.
//! A world that never adopted one runs under [`Charter::default`].

use super::*;

use id_caps::constitution::{Charter, Outcome, Power, Proposal, Tally, ratify};

/// Adoptions a world keeps waiting to take effect at once. A live
/// adoption beyond this is refused.
pub const MAX_PENDING_CHARTERS: usize = 8;

/// One adopted charter and when it takes effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Adoption {
    charter: Charter,
    version: u64,
    effective_at_ms: u64,
}

/// The adoptions that can still be in force, oldest first. Versions and
/// effective times both strictly increase along the list: an adoption
/// replaces every earlier one that would only take effect at or after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Charters {
    adoptions: Vec<Adoption>,
}

impl Charters {
    /// The last adoption's version, 0 before the first.
    fn version(&self) -> u64 {
        self.adoptions.last().map_or(0, |adoption| adoption.version)
    }

    /// The charter in force at `now_ms`.
    fn at(&self, now_ms: u64) -> Charter {
        self.adoptions
            .iter()
            .rev()
            .find(|adoption| adoption.effective_at_ms <= now_ms)
            .map_or_else(Charter::default, |adoption| adoption.charter.clone())
    }

    /// Adoptions that take effect after `now_ms`.
    fn pending(&self, now_ms: u64) -> usize {
        self.adoptions
            .iter()
            .filter(|adoption| adoption.effective_at_ms > now_ms)
            .count()
    }

    /// Keep `adoption`, dropping every earlier one it replaces.
    fn insert(&mut self, adoption: Adoption) {
        self.adoptions
            .retain(|kept| kept.effective_at_ms < adoption.effective_at_ms);
        self.adoptions.push(adoption);
    }

    /// Drop the adoptions in force before the one in force at `now_ms`.
    fn settle(&mut self, now_ms: u64) {
        let in_force = self
            .adoptions
            .iter()
            .rposition(|adoption| adoption.effective_at_ms <= now_ms);
        if let Some(index) = in_force {
            self.adoptions.drain(..index);
        }
    }
}

impl WorldCore {
    /// The charter the world runs under at `now_ms`.
    #[must_use]
    pub fn charter_at(&self, now_ms: u64) -> Charter {
        self.charters.at(now_ms)
    }

    /// The journal entry that adopts `charter` for a world that has none
    /// yet, effective at `now_ms`. `by` is the recording key as lower-case
    /// hex, `None` for the process admin.
    ///
    /// # Errors
    ///
    /// When the world already adopted a charter (only an amendment changes
    /// it then) or `charter` is out of range.
    pub fn prepare_first_charter(
        &self,
        charter: Charter,
        now_ms: u64,
        by: Option<String>,
    ) -> Result<JournalEntry> {
        ensure!(
            self.charters.version() == 0,
            "the world already has a charter; only an amendment changes it"
        );
        charter.validate()?;
        Ok(JournalEntry::CharterAdopted {
            charter,
            version: 1,
            effective_at_ms: now_ms,
            by,
            at_ms: Some(now_ms),
        })
    }

    /// The journal entry that adopts a community amendment, when
    /// [`ratify`] makes it effective under the charter in force at
    /// `now_ms`.
    ///
    /// # Errors
    ///
    /// When the proposal is not a charter amendment, [`ratify`] refuses it
    /// or does not make it effective (the error names its outcome), or the
    /// world already has [`MAX_PENDING_CHARTERS`] adoptions waiting.
    pub fn prepare_charter_amendment(
        &self,
        proposal: &Proposal,
        tally: Tally,
        now_ms: u64,
        by: Option<String>,
    ) -> Result<JournalEntry> {
        ensure!(
            proposal.power == Power::AmendCharter,
            "a charter changes only through a charter amendment"
        );
        let outcome = ratify(&self.charter_at(now_ms), proposal, tally, now_ms)?;
        let Outcome::Effective { effective_at_ms } = outcome else {
            anyhow::bail!("the amendment is not adopted: {outcome:?}");
        };
        let Some(charter) = proposal.amended.clone() else {
            anyhow::bail!("a charter amendment must carry the new charter");
        };
        ensure!(
            self.charters.pending(now_ms) < MAX_PENDING_CHARTERS,
            "the world already has {MAX_PENDING_CHARTERS} charter adoptions waiting"
        );
        Ok(JournalEntry::CharterAdopted {
            charter,
            version: self
                .charters
                .version()
                .checked_add(1)
                .context("charter version overflow")?,
            effective_at_ms,
            by,
            at_ms: Some(now_ms),
        })
    }

    /// Apply a [`JournalEntry::CharterAdopted`] the journal has accepted,
    /// at `now_ms`, and drop the adoptions it leaves unreachable.
    ///
    /// # Errors
    ///
    /// When `entry` is not a charter adoption or does not follow the
    /// world's last one (its version must be newer).
    pub fn apply_charter_adopted(&mut self, entry: JournalEntry, now_ms: u64) -> Result<()> {
        let JournalEntry::CharterAdopted {
            charter,
            version,
            effective_at_ms,
            ..
        } = entry
        else {
            anyhow::bail!("not a charter adoption");
        };
        self.restore_charter_adopted(charter, version, effective_at_ms)?;
        self.charters.settle(now_ms);
        Ok(())
    }

    /// Replay a [`JournalEntry::CharterAdopted`]: the charter must be valid
    /// and its version newer than the last adoption's. A live adoption
    /// always takes the next version; a checkpoint re-emits only the
    /// adoptions still reachable, at the versions they had.
    pub(crate) fn restore_charter_adopted(
        &mut self,
        charter: Charter,
        version: u64,
        effective_at_ms: u64,
    ) -> Result<()> {
        charter.validate()?;
        let last = self.charters.version();
        ensure!(
            version > last,
            "journal adopts charter version {version}, not after {last}"
        );
        self.charters.insert(Adoption {
            charter,
            version,
            effective_at_ms,
        });
        Ok(())
    }

    /// The adoptions a checkpoint re-emits, so compaction keeps them, at
    /// their versions. Authors are dropped: a checkpoint records state, the
    /// audit trail stays in the history.
    pub(crate) fn charter_entries(&self) -> Vec<JournalEntry> {
        self.charters
            .adoptions
            .iter()
            .map(|adoption| JournalEntry::CharterAdopted {
                charter: adoption.charter.clone(),
                version: adoption.version,
                effective_at_ms: adoption.effective_at_ms,
                by: None,
                at_ms: None,
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;

    fn charter_with_delay(delay_ms: u64) -> Charter {
        let mut charter = Charter::default();
        charter.amendment_delay_ms = delay_ms % (id_caps::constitution::MAX_PERIOD_MS + 1);
        charter
    }

    proptest! {
        #[test]
        fn charters_insert_preserves_strict_effective_time_order(
            ops in prop::collection::vec((0u64..=10_000u64, 0u64..=1_000_000u64), 1..=20),
        ) {
            let mut charters = Charters::default();
            for (idx, (effective_at_ms, delay_ms)) in ops.into_iter().enumerate() {
                let version = (idx as u64).saturating_add(1);
                let charter = charter_with_delay(delay_ms);
                charters.insert(Adoption {
                    charter: charter.clone(),
                    version,
                    effective_at_ms,
                });
                prop_assert!(
                    charters
                        .adoptions
                        .windows(2)
                        .all(|pair| pair[0].effective_at_ms < pair[1].effective_at_ms)
                );
                prop_assert_eq!(charters.version(), version);
                prop_assert_eq!(charters.at(effective_at_ms), charter);
            }
        }

        #[test]
        fn charters_settle_preserves_present_and_future_queries(
            ops in prop::collection::vec((0u64..=10_000u64, 0u64..=1_000_000u64), 0..=20),
            settle_ms in 0u64..=12_000u64,
            probes in prop::collection::vec(0u64..=15_000u64, 1..=16),
        ) {
            let mut charters = Charters::default();
            for (idx, (effective_at_ms, delay_ms)) in ops.into_iter().enumerate() {
                charters.insert(Adoption {
                    charter: charter_with_delay(delay_ms),
                    version: (idx as u64).saturating_add(1),
                    effective_at_ms,
                });
            }
            let before = charters.clone();
            charters.settle(settle_ms);
            prop_assert_eq!(charters.pending(settle_ms), before.pending(settle_ms));
            for probe in probes {
                if probe >= settle_ms {
                    prop_assert_eq!(charters.at(probe), before.at(probe));
                }
            }
        }

        #[test]
        fn checkpoint_entries_roundtrip_and_reject_non_monotonic_versions(
            ops in prop::collection::vec((1u64..=5u64, 0u64..=10_000u64, 0u64..=1_000_000u64), 1..=12),
            probes in prop::collection::vec(0u64..=12_000u64, 1..=12),
        ) {
            let mut core = WorldCore::new("charter-prop-world", WorldLimits::default()).unwrap();
            let mut version = 0u64;
            for (step, effective_at_ms, delay_ms) in ops {
                version = version.saturating_add(step);
                let charter = charter_with_delay(delay_ms);
                prop_assert!(
                    core.restore_charter_adopted(charter.clone(), version, effective_at_ms)
                        .is_ok()
                );
                // Replaying the same or an older version must fail.
                prop_assert!(
                    core.restore_charter_adopted(charter, version, effective_at_ms)
                        .is_err()
                );
            }
            let entries = core.charter_entries();
            let mut replayed =
                WorldCore::new("charter-prop-world", WorldLimits::default()).unwrap();
            for entry in entries {
                if let JournalEntry::CharterAdopted {
                    charter,
                    version,
                    effective_at_ms,
                    ..
                } = entry
                {
                    prop_assert!(
                        replayed
                            .restore_charter_adopted(charter, version, effective_at_ms)
                            .is_ok()
                    );
                } else {
                    prop_assert!(false, "expected CharterAdopted entry");
                }
            }
            for probe in probes {
                prop_assert_eq!(replayed.charter_at(probe), core.charter_at(probe));
            }
        }
    }
}
