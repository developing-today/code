//! The journal policy check for gossiped maintenance records (slice of
//! `IDEA-0686`, #27653).
//!
//! [`super::journal_gossip::GossipLog::admit`] takes the policy check
//! from its caller. [`JournalGossipVerifier`] is that check for one
//! journal, built from its signed genesis:
//!
//! - A witness handover is accepted only when it extends the verified
//!   chain by one epoch, so a peer never holds a rotation it cannot
//!   prove. One that arrives ahead of its predecessor is held back and
//!   accepted, with anything that waited on it, once the gap closes;
//!   [`JournalGossipVerifier::take_promoted`] hands those back for the
//!   caller to publish.
//! - A prune tombstone must carry its epoch's witness quorum. One for an
//!   epoch the chain has not reached yet waits the same way.
//! - A writer fence must name this journal and its scope digest.
//! - A fork resolution must carry the approver quorum of the configured
//!   [`ForkResolutionPolicy`]. With no policy, resolutions are refused.
//!
//! Records for another journal, conflicting rotations and bad
//! signatures are rejected.

use super::journal::OpenedJournalGenesis;
use super::journal_gossip::GossipRecord;
use super::journal_handover::{
    HandoverError, VerifiedHandoverChain, WitnessHandoverCheckpoint, verify_handover_chain,
};
use super::journal_reconcile::{ForkResolutionPolicy, journal_scope_digest};

/// The most records held back waiting for an earlier rotation.
pub const MAX_WAITING: usize = 64;

/// The answer for one record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The record verifies and may be held.
    Accept,
    /// The record waits for a rotation the chain has not reached.
    Wait,
    /// The record is refused, with why.
    Reject(String),
}

impl Verdict {
    /// Whether the record may be held now.
    #[must_use]
    pub const fn accepts(&self) -> bool {
        matches!(self, Self::Accept)
    }
}

/// The policy check for one journal's gossiped records.
#[derive(Debug, Clone)]
pub struct JournalGossipVerifier {
    genesis: OpenedJournalGenesis,
    scope_digest: [u8; 32],
    handovers: Vec<WitnessHandoverCheckpoint>,
    chain: VerifiedHandoverChain,
    resolution_policy: Option<ForkResolutionPolicy>,
    waiting: Vec<GossipRecord>,
    promoted: Vec<GossipRecord>,
}

fn reject(error: impl std::fmt::Display) -> Verdict {
    Verdict::Reject(error.to_string())
}

impl JournalGossipVerifier {
    /// A verifier for the journal `genesis` opens.
    ///
    /// # Errors
    ///
    /// Returns the handover error when the genesis does not verify.
    pub fn new(genesis: OpenedJournalGenesis) -> Result<Self, HandoverError> {
        let chain = verify_handover_chain(&genesis, &[])?;
        let scope_digest = journal_scope_digest(&genesis.genesis.scope).map_err(|error| {
            HandoverError::InvalidField {
                field: "scope",
                detail: error.to_string(),
            }
        })?;
        Ok(Self {
            genesis,
            scope_digest,
            handovers: Vec::new(),
            chain,
            resolution_policy: None,
            waiting: Vec::new(),
            promoted: Vec::new(),
        })
    }

    /// Also accept fork resolutions approved under `policy`.
    #[must_use]
    pub fn with_resolution_policy(mut self, policy: ForkResolutionPolicy) -> Self {
        self.resolution_policy = Some(policy);
        self
    }

    /// The verified witness chain so far.
    #[must_use]
    pub const fn chain(&self) -> &VerifiedHandoverChain {
        &self.chain
    }

    /// How many records are waiting for an earlier rotation.
    #[must_use]
    pub const fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Records that waited and have since verified, for the caller to
    /// publish to its log.
    pub fn take_promoted(&mut self) -> Vec<GossipRecord> {
        std::mem::take(&mut self.promoted)
    }

    /// Checks one record, holding it back when it waits on a rotation.
    pub fn check(&mut self, record: &GossipRecord) -> Verdict {
        let verdict = self.verdict(record);
        if verdict == Verdict::Wait {
            if self.waiting.iter().any(|held| held == record) {
                return Verdict::Wait;
            }
            if self.waiting.len() >= MAX_WAITING {
                return Verdict::Reject("too many records wait on earlier rotations".into());
            }
            self.waiting.push(record.clone());
        }
        if verdict.accepts() && matches!(record, GossipRecord::Handover(_)) {
            self.promote_waiting();
        }
        verdict
    }

    fn verdict(&mut self, record: &GossipRecord) -> Verdict {
        if record.journal_id() != self.genesis.id {
            return reject("record names another journal");
        }
        match record {
            GossipRecord::Handover(handover) => self.check_handover(handover),
            GossipRecord::Prune(tombstone) => {
                let epoch = tombstone.payload.witness_epoch;
                match self.chain.policy_for_epoch(epoch) {
                    Some(policy) => match tombstone.verify_against_policy(epoch, policy) {
                        Ok(()) => Verdict::Accept,
                        Err(error) => reject(error),
                    },
                    None if epoch > self.chain.active_epoch => Verdict::Wait,
                    None => reject("no policy for the tombstone's epoch"),
                }
            }
            GossipRecord::Fence(fence) => match fence.validate() {
                Err(error) => reject(error),
                Ok(()) if fence.scope_digest != self.scope_digest => {
                    reject("fence names another scope")
                }
                Ok(()) => Verdict::Accept,
            },
            GossipRecord::Resolution(resolution) => {
                let Some(policy) = &self.resolution_policy else {
                    return reject("no fork resolution policy is configured");
                };
                if resolution.payload.writer_fence.scope_digest != self.scope_digest {
                    return reject("resolution names another scope");
                }
                match resolution.verify_signatures(policy) {
                    Ok(_) => Verdict::Accept,
                    Err(error) => reject(error),
                }
            }
        }
    }

    fn check_handover(&mut self, handover: &WitnessHandoverCheckpoint) -> Verdict {
        let from = handover.payload.from_epoch;
        let active = self.chain.active_epoch;
        if from > active {
            return Verdict::Wait;
        }
        if from < active {
            return match self
                .handovers
                .get(usize::try_from(from).unwrap_or(usize::MAX))
            {
                Some(held) if held == handover => Verdict::Accept,
                _ => reject("a different rotation already holds this epoch"),
            };
        }
        let mut extended = self.handovers.clone();
        extended.push(handover.clone());
        match verify_handover_chain(&self.genesis, &extended) {
            Ok(chain) => {
                self.handovers = extended;
                self.chain = chain;
                Verdict::Accept
            }
            Err(error) => reject(error),
        }
    }

    /// Re-checks waiting records until no more verify.
    fn promote_waiting(&mut self) {
        loop {
            let mut progressed = false;
            let waiting = std::mem::take(&mut self.waiting);
            for record in waiting {
                match self.verdict(&record) {
                    Verdict::Accept => {
                        progressed |= matches!(record, GossipRecord::Handover(_));
                        self.promoted.push(record);
                    }
                    Verdict::Wait => self.waiting.push(record),
                    Verdict::Reject(_) => {}
                }
            }
            if !progressed {
                break;
            }
        }
    }
}
