//! Fork recovery: removal and re-enrolment under a new device key
//! (IDEA-0126, #22190).
//!
//! When a device's event chain forks — the same device key signs
//! two different events at one sequence number, as happens with a
//! copied key or a restored backup — the chain can no longer be
//! trusted past that point. The design decision (doc/2026-10-11
//! design remaining work, task 10 §3, decision 17) is:
//!
//! - **Freeze at the fork point.** The chain is frozen at the fork
//!   sequence, and the fork proof is stored and shared. Events
//!   from the forked chain after the fork point are not applied.
//! - **Managers remove the author.** Removal is a recorded act by
//!   a manager, not an automatic consequence of the proof.
//! - **Re-enrolment under a new device key.** The person comes
//!   back only under a new device key. Re-enrolment under the
//!   forked key is refused: that key is exactly what can no longer
//!   be trusted.
//!
//! The deferred alternative — quarantine with manager approval
//! (IDEA-0301) — starts from the same freeze and proof; this
//! module implements the accepted path only.
//!
//! This module is the store-layer vocabulary for the recovery:
//! the persisted fork proof and recovery record, and the decision
//! functions for event application and recovery progression, so
//! no surface can invent its own fork semantics.

use serde::{Deserialize, Serialize};

/// Proof that a chain forked: two distinct event heads signed by
/// one device key at one sequence number. Stored and shared when
/// the fork is detected; it is the evidence every later recovery
/// step cites.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForkProof {
    /// Stable identifier of the forked chain.
    pub chain_id: String,
    /// The device key that signed both heads (a stable key
    /// identifier, never key material).
    pub device_key_id: String,
    /// The sequence number at which the two heads diverge.
    pub fork_seq: u64,
    /// Head of one branch at `fork_seq`.
    pub first_head: String,
    /// Head of the other branch at `fork_seq`.
    pub second_head: String,
}

/// Whether a chain is live or frozen at a fork.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub enum ChainState {
    /// No fork recorded: the chain applies normally.
    Active,
    /// A fork is recorded: the chain is frozen at the proof's
    /// fork point.
    FrozenAtFork {
        /// The stored fork proof.
        proof: ForkProof,
    },
}

/// What happens to one event offered to a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyDecision {
    /// The event is applied.
    Applied,
    /// The event is not applied: it sits after the fork point of
    /// a frozen chain.
    NotAppliedFrozen {
        /// The fork sequence the chain is frozen at.
        fork_seq: u64,
    },
}

impl ChainState {
    /// The application decision for an event at `seq` on this
    /// chain.
    ///
    /// Oracle for the freeze: on a frozen chain, events at or
    /// before the fork sequence still apply (they precede the
    /// divergence and are not in dispute); events after the fork
    /// point never apply, from either branch.
    pub fn event_decision(&self, seq: u64) -> ApplyDecision {
        match self {
            ChainState::Active => ApplyDecision::Applied,
            ChainState::FrozenAtFork { proof } => {
                if seq <= proof.fork_seq {
                    ApplyDecision::Applied
                } else {
                    ApplyDecision::NotAppliedFrozen {
                        fork_seq: proof.fork_seq,
                    }
                }
            }
        }
    }

    /// Whether this chain is frozen at a fork.
    pub fn is_frozen(&self) -> bool {
        matches!(self, ChainState::FrozenAtFork { .. })
    }
}

/// A manager's recorded removal of the forked author: who removed
/// them, and why.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ManagerRemoval {
    /// Who issued the removal (a stable actor identifier).
    pub issued_by: String,
    /// Why the author was removed.
    pub reason: String,
}

/// The author's re-enrolment after removal, under a new device
/// key.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Reenrolment {
    /// The new device key the author re-enrolled with (a stable
    /// key identifier, never key material).
    pub new_device_key_id: String,
}

/// Where a fork recovery stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryStep {
    /// Frozen, waiting for a manager to remove the author.
    AwaitingRemoval,
    /// Removed, waiting for the author to re-enrol under a new
    /// device key.
    AwaitingReenrolment,
    /// Removed and re-enrolled under a new device key: recovery
    /// is complete.
    Recovered,
}

/// Why a re-enrolment was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReenrolmentError {
    /// The author has not been removed yet; removal comes first.
    NotRemoved,
    /// The offered key is the forked key itself. A forked key can
    /// never be re-enrolled: it is what can no longer be trusted.
    ForkedKey,
    /// Recovery is already complete.
    AlreadyRecovered,
}

/// The persisted recovery record for one forked author.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ForkRecovery {
    /// Who authored the forked chain (a stable actor identifier).
    pub author: String,
    /// The stored fork proof this recovery answers.
    pub proof: ForkProof,
    /// The manager removal, once issued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal: Option<ManagerRemoval>,
    /// The re-enrolment, once completed under a new device key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reenrolment: Option<Reenrolment>,
}

impl ForkRecovery {
    /// A fresh recovery for a newly recorded fork: frozen, no
    /// removal yet, no re-enrolment yet.
    pub fn new(author: impl Into<String>, proof: ForkProof) -> Self {
        Self {
            author: author.into(),
            proof,
            removal: None,
            reenrolment: None,
        }
    }

    /// The chain state this record implies: frozen at the proof's
    /// fork point for as long as the record exists.
    pub fn chain_state(&self) -> ChainState {
        ChainState::FrozenAtFork {
            proof: self.proof.clone(),
        }
    }

    /// Where the recovery stands.
    pub fn step(&self) -> RecoveryStep {
        match (&self.removal, &self.reenrolment) {
            (None, _) => RecoveryStep::AwaitingRemoval,
            (Some(_), None) => RecoveryStep::AwaitingReenrolment,
            (Some(_), Some(_)) => RecoveryStep::Recovered,
        }
    }

    /// Record a manager's removal of the author.
    pub fn record_removal(&mut self, removal: ManagerRemoval) {
        self.removal = Some(removal);
    }

    /// Record the author's re-enrolment under a new device key.
    ///
    /// Oracle for the recovery order: re-enrolment is accepted
    /// exactly when the author has been removed AND the offered
    /// key is not the forked key. The forked key is refused
    /// outright, so a copied key or restored backup cannot walk
    /// back in under its old identity.
    pub fn record_reenrolment(
        &mut self,
        new_device_key_id: impl Into<String>,
    ) -> Result<(), ReenrolmentError> {
        if self.reenrolment.is_some() {
            return Err(ReenrolmentError::AlreadyRecovered);
        }
        if self.removal.is_none() {
            return Err(ReenrolmentError::NotRemoved);
        }
        let new_device_key_id = new_device_key_id.into();
        if new_device_key_id == self.proof.device_key_id {
            return Err(ReenrolmentError::ForkedKey);
        }
        self.reenrolment = Some(Reenrolment { new_device_key_id });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proof() -> ForkProof {
        ForkProof {
            chain_id: "chain-1".to_string(),
            device_key_id: "device-key-old".to_string(),
            fork_seq: 7,
            first_head: "head-a".to_string(),
            second_head: "head-b".to_string(),
        }
    }

    fn removal() -> ManagerRemoval {
        ManagerRemoval {
            issued_by: "manager-1".to_string(),
            reason: "chain forked at seq 7; copied key suspected".to_string(),
        }
    }

    /// Oracle: an unforked chain applies every event — the freeze
    /// exists only where a fork proof does.
    #[test]
    fn active_chain_applies_every_event() {
        let state = ChainState::Active;
        assert!(!state.is_frozen());
        assert_eq!(state.event_decision(0), ApplyDecision::Applied);
        assert_eq!(state.event_decision(99), ApplyDecision::Applied);
    }

    /// Oracle: decision 17's freeze — on a frozen chain, events
    /// at or before the fork point still apply, and events after
    /// the fork point are not applied.
    #[test]
    fn frozen_chain_applies_up_to_the_fork_point_only() {
        let state = ChainState::FrozenAtFork { proof: proof() };
        assert!(state.is_frozen());
        assert_eq!(state.event_decision(7), ApplyDecision::Applied);
        assert_eq!(
            state.event_decision(8),
            ApplyDecision::NotAppliedFrozen { fork_seq: 7 }
        );
    }

    /// Oracle: a fresh recovery record freezes its chain and
    /// starts at the removal step — nothing about the proof alone
    /// removes or re-enrols anyone.
    #[test]
    fn fresh_record_is_frozen_and_awaiting_removal() {
        let recovery = ForkRecovery::new("alice", proof());
        assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
        assert_eq!(
            recovery.chain_state().event_decision(8),
            ApplyDecision::NotAppliedFrozen { fork_seq: 7 }
        );
    }

    /// Oracle: re-enrolment before removal is refused — the
    /// order is removal first, then re-enrolment.
    #[test]
    fn reenrolment_before_removal_is_refused() {
        let mut recovery = ForkRecovery::new("alice", proof());
        assert_eq!(
            recovery.record_reenrolment("device-key-new"),
            Err(ReenrolmentError::NotRemoved)
        );
        assert_eq!(recovery.step(), RecoveryStep::AwaitingRemoval);
    }

    /// Oracle: the forked key can never re-enrol — after removal,
    /// offering the forked key itself is refused, and the
    /// recovery stays at the re-enrolment step.
    #[test]
    fn forked_key_cannot_reenrol() {
        let mut recovery = ForkRecovery::new("alice", proof());
        recovery.record_removal(removal());
        assert_eq!(
            recovery.record_reenrolment("device-key-old"),
            Err(ReenrolmentError::ForkedKey)
        );
        assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);
    }

    /// Oracle: the accepted path end to end — freeze, manager
    /// removal, re-enrolment under a new device key — completes
    /// the recovery, and a second re-enrolment is refused.
    #[test]
    fn removal_then_new_key_reenrolment_recovers() {
        let mut recovery = ForkRecovery::new("alice", proof());
        recovery.record_removal(removal());
        assert_eq!(recovery.step(), RecoveryStep::AwaitingReenrolment);
        assert_eq!(recovery.record_reenrolment("device-key-new"), Ok(()));
        assert_eq!(recovery.step(), RecoveryStep::Recovered);
        assert_eq!(
            recovery.record_reenrolment("device-key-other"),
            Err(ReenrolmentError::AlreadyRecovered)
        );
    }

    /// Oracle: the persisted form round-trips — a recovery record
    /// serialised and read back stands at the same step, so hosts
    /// can store the proof, removal, and re-enrolment durably
    /// without changing the outcome.
    #[test]
    #[expect(clippy::expect_used)]
    fn record_round_trips_through_serde() {
        let mut recovery = ForkRecovery::new("alice", proof());
        recovery.record_removal(removal());
        recovery
            .record_reenrolment("device-key-new")
            .expect("re-enrol under a new key");
        let json = serde_json::to_string(&recovery).expect("serialise");
        let back: ForkRecovery = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, recovery);
        assert_eq!(back.step(), RecoveryStep::Recovered);
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    fn sample_proof() -> ForkProof {
        ForkProof {
            chain_id: "chain-1".to_string(),
            device_key_id: "device-key-old".to_string(),
            fork_seq: 7,
            first_head: "head-a".to_string(),
            second_head: "head-b".to_string(),
        }
    }

    #[test]
    fn fork_proof_and_chain_state_reject_unknown_fields() {
        let proof = sample_proof();
        let mut val = serde_json::to_value(&proof).expect("to_value ForkProof");
        val.as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!(1));
        assert!(serde_json::from_value::<ForkProof>(val).is_err());

        let state = ChainState::FrozenAtFork {
            proof: sample_proof(),
        };
        let state_json = serde_json::to_string(&state).expect("serialize ChainState");
        let parsed: ChainState = serde_json::from_str(&state_json).expect("deserialize ChainState");
        assert_eq!(parsed, state);

        let bad_state = serde_json::json!({
            "FrozenAtFork": {
                "proof": sample_proof(),
                "unrecognized_field": true
            }
        });
        assert!(serde_json::from_value::<ChainState>(bad_state).is_err());
    }

    #[test]
    fn manager_removal_reenrolment_and_recovery_reject_unknown_fields() {
        let removal = ManagerRemoval {
            issued_by: "manager-1".to_string(),
            reason: "fork detected".to_string(),
        };
        let mut rem_val = serde_json::to_value(&removal).expect("to_value ManagerRemoval");
        rem_val
            .as_object_mut()
            .expect("object")
            .insert("extra".to_string(), serde_json::json!("bad"));
        assert!(serde_json::from_value::<ManagerRemoval>(rem_val).is_err());

        let reenrol = Reenrolment {
            new_device_key_id: "device-key-new".to_string(),
        };
        let mut reen_val = serde_json::to_value(&reenrol).expect("to_value Reenrolment");
        reen_val
            .as_object_mut()
            .expect("object")
            .insert("extra".to_string(), serde_json::json!("bad"));
        assert!(serde_json::from_value::<Reenrolment>(reen_val).is_err());

        let mut recovery = ForkRecovery::new("alice", sample_proof());
        recovery.record_removal(removal);
        recovery
            .record_reenrolment("device-key-new")
            .expect("record reenrolment");
        let mut rec_val = serde_json::to_value(&recovery).expect("to_value ForkRecovery");
        rec_val
            .as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!(true));
        assert!(serde_json::from_value::<ForkRecovery>(rec_val).is_err());
    }
}
