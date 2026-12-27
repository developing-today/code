//! Journal gossip from and into a [`GraphJournalStore`](crate::graph_journal_store::GraphJournalStore)
//! (slice of `IDEA-0686`, #27653).
//!
//! [`GraphJournalMaintenanceStore::seed_gossip`] fills a
//! [`GossipLog`] with every maintenance record the store holds for a
//! journal: its witness handovers in epoch order, its prune tombstone and
//! its writer fences. It returns the journal's
//! [`JournalGossipVerifier`], already advanced through those rotations,
//! so a peer offers exactly what it can prove.
//! [`GraphJournalMaintenanceStore::apply_gossiped_handovers`] takes the
//! other direction: it applies, in epoch order, every handover a
//! gossip log holds that the store lacks. It goes through the store's
//! own verified apply, so nothing a peer sent is trusted unchecked.
//! Tombstones and fences are left in the log for the operator, because
//! applying a tombstone deletes journal entries.

use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{Admitted, GossipLog, GossipRecord};
use id_core::graph::journal_gossip_verify::JournalGossipVerifier;

use super::{GraphJournalMaintenanceStore, HandoverOutcome, JournalMaintenanceError};

/// A journal's gossip, seeded from the store.
#[derive(Debug)]
pub struct GossipSeed {
    /// The verifier, advanced through the stored rotations.
    pub verifier: JournalGossipVerifier,
    /// Records the log now holds.
    pub published: usize,
    /// Stored records the verifier or the log refused.
    pub skipped: usize,
}

/// What [`GraphJournalMaintenanceStore::apply_gossiped_handovers`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GossipApplyReport {
    /// Handovers newly applied.
    pub applied: usize,
    /// Handovers the store already held.
    pub already: usize,
    /// Handovers the store refused, with why.
    pub failed: Vec<String>,
}

const fn held(outcome: &Result<Admitted, id_core::graph::journal_gossip::GossipError>) -> bool {
    matches!(outcome, Ok(Admitted::New(_) | Admitted::Duplicate(_)))
}

impl GraphJournalMaintenanceStore<'_> {
    /// Publishes every stored maintenance record for `journal_id` to
    /// `log` and returns the journal's verifier.
    ///
    /// # Errors
    ///
    /// Returns [`JournalMaintenanceError::GenesisNotFound`] for an unknown
    /// journal, and the store or verifier error when one fails.
    pub fn seed_gossip(
        &self,
        journal_id: &JournalId,
        log: &mut GossipLog,
    ) -> Result<GossipSeed, JournalMaintenanceError> {
        let genesis = self
            .store
            .get_genesis(journal_id)?
            .ok_or(JournalMaintenanceError::GenesisNotFound(*journal_id))?;
        let mut verifier = JournalGossipVerifier::new(genesis)?;
        let mut records: Vec<GossipRecord> = self
            .list_handovers(journal_id)?
            .into_iter()
            .map(|handover| GossipRecord::Handover(Box::new(handover)))
            .collect();
        if let Some((tombstone, _report)) = self.get_prune_tombstone(journal_id)? {
            records.push(GossipRecord::Prune(Box::new(tombstone)));
        }
        records.extend(
            self.list_writer_fences(journal_id)?
                .into_iter()
                .map(GossipRecord::Fence),
        );
        let (mut published, mut skipped) = (0_usize, 0_usize);
        for record in records {
            if verifier.check(&record).accepts() && held(&log.publish(&record)) {
                published += 1;
            } else {
                skipped += 1;
            }
        }
        for record in verifier.take_promoted() {
            if held(&log.publish(&record)) {
                published += 1;
                skipped = skipped.saturating_sub(1);
            }
        }
        Ok(GossipSeed {
            verifier,
            published,
            skipped,
        })
    }

    /// Applies, in epoch order, every witness handover `log` holds for
    /// `journal_id`, through the store's verified apply.
    pub fn apply_gossiped_handovers(
        &self,
        journal_id: &JournalId,
        log: &GossipLog,
    ) -> GossipApplyReport {
        let mut handovers: Vec<_> = log
            .ids(journal_id)
            .into_iter()
            .filter_map(|id| log.get(id))
            .filter_map(|wire| match GossipRecord::decode(wire) {
                Ok(GossipRecord::Handover(handover)) => Some(*handover),
                _ => None,
            })
            .collect();
        handovers.sort_by_key(|handover| handover.payload.from_epoch);
        let mut report = GossipApplyReport::default();
        for handover in handovers {
            match self.apply_witness_handover(&handover) {
                Ok(HandoverOutcome::Applied { .. }) => report.applied += 1,
                Ok(HandoverOutcome::AlreadyApplied { .. }) => report.already += 1,
                Err(error) => report.failed.push(error.to_string()),
            }
        }
        report
    }
}
