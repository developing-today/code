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
        let version = self
            .charters
            .version()
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("charter version counter exhausted"))?;
        Ok(JournalEntry::CharterAdopted {
            charter,
            version,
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
mod tests {
    use super::*;

    fn charter_with_appeals(appeal_levels: u8) -> Charter {
        Charter {
            appeal_levels,
            ..Charter::default()
        }
    }

    #[test]
    fn prepare_charter_amendment_refuses_u64_max_version_overflow() {
        let mut core = WorldCore::new("w", WorldLimits::default()).unwrap();
        let day_ms: u64 = 24 * 60 * 60 * 1000;
        let t0: u64 = 1_000 * day_ms;
        let base = Charter {
            notice_ms: day_ms,
            amendment_delay_ms: 2 * day_ms,
            ..Charter::default()
        };
        core.restore_charter_adopted(base.clone(), u64::MAX, t0)
            .unwrap();
        let proposal = Proposal {
            power: Power::AmendCharter,
            opened_at_ms: t0,
            amended: Some(Charter {
                appeal_levels: 3,
                ..base
            }),
        };
        let tally = Tally {
            eligible: 10,
            approve: 9,
            reject: 0,
        };
        let err = core
            .prepare_charter_amendment(&proposal, tally, t0 + day_ms, None)
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("charter version counter exhausted"),
            "{err}"
        );
    }

    proptest::proptest! {
        #[test]
        fn prop_charters_insert_maintains_strict_order_and_at_oracle(
            events in proptest::collection::vec((0_u64..10_000_u64, 1_u8..=4_u8), 0..16),
            probes in proptest::collection::vec(0_u64..10_500_u64, 1..12),
        ) {
            let mut charters = Charters::default();
            let mut expected: Vec<(u64, u64, Charter)> = Vec::new();
            for (idx, (effective_at_ms, appeal_levels)) in events.into_iter().enumerate() {
                let version = (idx as u64) + 1;
                let charter = charter_with_appeals(appeal_levels);
                charters.insert(Adoption {
                    charter: charter.clone(),
                    version,
                    effective_at_ms,
                });
                expected.retain(|(eff, _, _)| *eff < effective_at_ms);
                expected.push((effective_at_ms, version, charter));
            }

            // Strictly increasing effective_at_ms and versions.
            for pair in charters.adoptions.windows(2) {
                proptest::prop_assert!(pair[0].effective_at_ms < pair[1].effective_at_ms);
                proptest::prop_assert!(pair[0].version < pair[1].version);
            }
            proptest::prop_assert_eq!(
                charters.version(),
                expected.last().map_or(0, |(_, v, _)| *v)
            );

            for t in probes {
                let oracle = expected
                    .iter()
                    .rev()
                    .find(|(eff, _, _)| *eff <= t)
                    .map_or_else(Charter::default, |(_, _, c)| c.clone());
                proptest::prop_assert_eq!(charters.at(t), oracle);
            }
        }

        #[test]
        fn prop_charters_settle_preserves_present_and_future_views(
            events in proptest::collection::vec((0_u64..10_000_u64, 1_u8..=4_u8), 1..16),
            now_ms in 0_u64..10_500_u64,
            delta in 0_u64..5_000_u64,
        ) {
            let mut charters = Charters::default();
            for (idx, (effective_at_ms, appeal_levels)) in events.into_iter().enumerate() {
                charters.insert(Adoption {
                    charter: charter_with_appeals(appeal_levels),
                    version: (idx as u64) + 1,
                    effective_at_ms,
                });
            }
            let before_now = charters.at(now_ms);
            let future_ms = now_ms.saturating_add(delta);
            let before_future = charters.at(future_ms);
            let before_pending = charters.pending(now_ms);

            charters.settle(now_ms);

            proptest::prop_assert_eq!(charters.at(now_ms), before_now);
            proptest::prop_assert_eq!(charters.at(future_ms), before_future);
            proptest::prop_assert_eq!(charters.pending(now_ms), before_pending);
            let active_or_past = charters
                .adoptions
                .iter()
                .filter(|adoption| adoption.effective_at_ms <= now_ms)
                .count();
            proptest::prop_assert!(active_or_past <= 1);
        }

        #[test]
        fn prop_charter_entries_checkpoint_roundtrip_preserves_state(
            events in proptest::collection::vec((0_u64..10_000_u64, 1_u8..=4_u8), 1..12),
            probes in proptest::collection::vec(0_u64..10_500_u64, 1..8),
        ) {
            let mut original = WorldCore::new("w", WorldLimits::default()).unwrap();
            for (idx, (effective_at_ms, appeal_levels)) in events.into_iter().enumerate() {
                let version = (idx as u64) + 1;
                original
                    .restore_charter_adopted(
                        charter_with_appeals(appeal_levels),
                        version,
                        effective_at_ms,
                    )
                    .unwrap();
            }
            let entries = original.charter_entries();
            let mut replayed = WorldCore::new("w", WorldLimits::default()).unwrap();
            for entry in entries {
                let JournalEntry::CharterAdopted {
                    charter,
                    version,
                    effective_at_ms,
                    ..
                } = entry
                else {
                    proptest::prop_assert!(false, "expected CharterAdopted entry");
                    unreachable!();
                };
                replayed
                    .restore_charter_adopted(charter, version, effective_at_ms)
                    .unwrap();
            }
            for t in probes {
                proptest::prop_assert_eq!(replayed.charter_at(t), original.charter_at(t));
            }
        }
    }
}
