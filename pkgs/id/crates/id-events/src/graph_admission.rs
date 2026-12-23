//! Append-list admission state machine for A-GRAPH-9127-02 (#10237).
//!
//! Signature verification happens before this state machine. The policy is
//! supplied on every operation so approval rechecks current membership,
//! policy and revocation instead of trusting the snapshot seen at submit.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use thiserror::Error;

/// Current policy inputs used by submission and approval.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionPolicy {
    /// Whether the attribute accepts submissions.
    pub mode: AppendMode,
    /// Which submitters can be accepted without moderation.
    pub rule: AdmissionRule,
    /// Current group members.
    pub members: BTreeSet<String>,
    /// Current group administrators.
    pub admins: BTreeSet<String>,
    /// Current revoked signers.
    pub revoked: BTreeSet<String>,
    /// Monotonic policy epoch used by callers for CAS fencing.
    pub epoch: u64,
}

/// Admission failures; none mutate the accepted order.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum AdmissionError {
    /// The signed evidence was invalid.
    #[error("submission signature is invalid")]
    InvalidSignature,
    /// The attribute is closed.
    #[error("attribute is closed")]
    Closed,
    /// The idempotency key was reused for different bytes.
    #[error("idempotency key conflicts with different bytes")]
    IdempotencyConflict,
    /// The signer is not eligible under the current policy.
    #[error("submitter is not currently eligible")]
    NotEligible,
    /// The signer was revoked after submit.
    #[error("submitter is revoked")]
    Revoked,
    /// The named pending item does not exist.
    #[error("pending submission not found")]
    NotFound,
}

/// Deterministic append admission state.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AppendAdmission {
    accepted: Vec<String>,
    pending: BTreeMap<PendingId, AttributeSubmission>,
    idempotency: BTreeMap<String, (String, Vec<u8>)>,
}

impl AppendAdmission {
    /// Submit verified evidence under the current policy.
    pub fn submit(
        &mut self,
        submission: AttributeSubmission,
        policy: AdmissionPolicy,
    ) -> Result<AdmissionOutcome, AdmissionError> {
        if !submission.signature_valid {
            return Err(AdmissionError::InvalidSignature);
        }
        if let Some((recorded_id, bytes)) = self.idempotency.get(&submission.idempotency_key) {
            if recorded_id != &submission.id || bytes != &submission.bytes {
                return Err(AdmissionError::IdempotencyConflict);
            }
            let pending = PendingId::from(submission.id.as_str());
            return if self.pending.contains_key(&pending) {
                Ok(AdmissionOutcome::Pending(pending))
            } else {
                Ok(AdmissionOutcome::Accepted)
            };
        }
        if !policy.mode.accepts_submissions() {
            return Err(AdmissionError::Closed);
        }
        let pending = PendingId::from(submission.id.as_str());
        if self.pending.contains_key(&pending)
            || self
                .accepted
                .iter()
                .any(|existing| existing == &submission.id)
        {
            return Err(AdmissionError::IdempotencyConflict);
        }
        self.idempotency.insert(
            submission.idempotency_key.clone(),
            (submission.id.clone(), submission.bytes.clone()),
        );
        if policy.mode == AppendMode::Open && eligible(&policy, &submission.signer) {
            self.accepted.push(submission.id);
            Ok(AdmissionOutcome::Accepted)
        } else {
            self.pending.insert(pending.clone(), submission);
            Ok(AdmissionOutcome::Pending(pending))
        }
    }

    /// Approve one pending submission after rechecking current policy state.
    pub fn approve(&mut self, id: &str, policy: &AdmissionPolicy) -> Result<(), AdmissionError> {
        let pending = self
            .pending
            .get(&PendingId::from(id))
            .ok_or(AdmissionError::NotFound)?;
        if policy.revoked.contains(&pending.signer) {
            return Err(AdmissionError::Revoked);
        }
        if !eligible(policy, &pending.signer) {
            return Err(AdmissionError::NotEligible);
        }
        let pending = self
            .pending
            .remove(&PendingId::from(id))
            .ok_or(AdmissionError::NotFound)?;
        self.accepted.push(pending.id);
        Ok(())
    }

    /// Accepted IDs in authoritative append order.
    #[must_use]
    pub fn accepted(&self) -> &[String] {
        &self.accepted
    }

    /// Pending submissions keyed by their stable IDs.
    #[must_use]
    pub fn pending(&self) -> &BTreeMap<PendingId, AttributeSubmission> {
        &self.pending
    }
}

fn eligible(policy: &AdmissionPolicy, signer: &str) -> bool {
    if policy.revoked.contains(signer) {
        return false;
    }
    match policy.rule {
        AdmissionRule::OwnerOnly => policy.admins.contains(signer),
        AdmissionRule::Admins => policy.admins.contains(signer),
        AdmissionRule::Members => policy.members.contains(signer),
        AdmissionRule::AdminsAndMembers => {
            policy.admins.contains(signer) || policy.members.contains(signer)
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeSet;

    use id_core::graph::append_list::{AdmissionOutcome, AttributeSubmission, PendingId};
    use id_core::graph::attribute::{AdmissionRule, AppendMode};

    use super::{AdmissionError, AdmissionPolicy, AppendAdmission};

    fn moderated_policy() -> AdmissionPolicy {
        AdmissionPolicy {
            mode: AppendMode::Moderated,
            rule: AdmissionRule::Admins,
            members: BTreeSet::new(),
            admins: BTreeSet::from(["alice".to_owned()]),
            revoked: BTreeSet::new(),
            epoch: 1,
        }
    }

    fn sub(id: &str, key: &str, bytes: &[u8], signer: &str) -> AttributeSubmission {
        AttributeSubmission {
            id: id.to_owned(),
            idempotency_key: key.to_owned(),
            bytes: bytes.to_vec(),
            signer: signer.to_owned(),
            signature_valid: true,
        }
    }

    #[test]
    fn replayed_idempotency_key_with_different_id_conflicts_instead_of_false_accept() {
        let mut adm = AppendAdmission::default();
        let policy = moderated_policy();
        assert_eq!(
            adm.submit(sub("sub-1", "k1", b"payload", "alice"), policy.clone())
                .unwrap(),
            AdmissionOutcome::Pending(PendingId::from("sub-1"))
        );
        assert_eq!(
            adm.submit(sub("sub-2", "k1", b"payload", "alice"), policy)
                .unwrap_err(),
            AdmissionError::IdempotencyConflict
        );
        assert!(adm.accepted().is_empty());
        assert_eq!(adm.pending().len(), 1);
    }

    #[test]
    fn distinct_idempotency_key_cannot_overwrite_pending_submission_id() {
        let mut adm = AppendAdmission::default();
        let policy = moderated_policy();
        adm.submit(sub("sub-1", "k1", b"first", "alice"), policy.clone())
            .unwrap();
        assert_eq!(
            adm.submit(sub("sub-1", "k2", b"second", "mallory"), policy)
                .unwrap_err(),
            AdmissionError::IdempotencyConflict
        );
        let held = adm.pending().get(&PendingId::from("sub-1")).unwrap();
        assert_eq!(held.signer, "alice");
        assert_eq!(held.bytes, b"first");
    }
}
