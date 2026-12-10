//! Pure in-memory rotation state used to verify two-stage SSH key rotation.
//!
//! The key labels in this type are synthetic identifiers. It performs no
//! filesystem, network, vault, or SSH authentication operations.

/// A state in the guarded two-stage rotation protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationState {
    /// The old key is active and no candidate has been staged.
    Active,
    /// The candidate is staged while the old key remains active.
    Staged,
    /// Fresh authentication succeeded with the candidate.
    Verified,
    /// The candidate is active and the rotation is complete.
    Committed,
    /// The candidate was removed and the old key remains active.
    RolledBack,
}

/// An invalid state transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationError;

/// In-memory state for a synthetic two-stage rotation.
pub struct SyntheticRotation {
    old_key: String,
    candidate_key: String,
    state: RotationState,
}

impl SyntheticRotation {
    /// Start a rotation using synthetic key identifiers.
    pub fn new(old_key: impl Into<String>, candidate_key: impl Into<String>) -> Self {
        Self {
            old_key: old_key.into(),
            candidate_key: candidate_key.into(),
            state: RotationState::Active,
        }
    }

    /// Current protocol state.
    pub fn state(&self) -> RotationState {
        self.state
    }

    /// The key that remains active throughout staging and verification.
    pub fn active_key(&self) -> &str {
        match self.state {
            RotationState::Committed => &self.candidate_key,
            _ => &self.old_key,
        }
    }

    /// The staged candidate, if it is still present on the synthetic target.
    pub fn staged_key(&self) -> Option<&str> {
        match self.state {
            RotationState::Staged | RotationState::Verified => Some(&self.candidate_key),
            _ => None,
        }
    }

    /// Stage the candidate while retaining the old active key.
    pub fn stage(&mut self) -> Result<(), RotationError> {
        if self.state != RotationState::Active {
            return Err(RotationError);
        }
        self.state = RotationState::Staged;
        Ok(())
    }

    /// Record the outcome of fresh authentication using the staged candidate.
    pub fn verify_fresh_auth(&mut self, succeeded: bool) -> Result<(), RotationError> {
        if self.state != RotationState::Staged {
            return Err(RotationError);
        }
        // Deliberately incomplete first implementation: the model test must
        // prove failed fresh authentication removes the candidate.
        let _ = succeeded;
        self.state = RotationState::Verified;
        Ok(())
    }

    /// Make the verified candidate the active key.
    pub fn commit(&mut self) -> Result<(), RotationError> {
        if self.state != RotationState::Verified {
            return Err(RotationError);
        }
        self.state = RotationState::Committed;
        Ok(())
    }

    /// Remove a staged candidate and retain the old active key.
    pub fn rollback(&mut self) -> Result<(), RotationError> {
        if !matches!(self.state, RotationState::Staged | RotationState::Verified) {
            return Err(RotationError);
        }
        self.state = RotationState::RolledBack;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{RotationState, SyntheticRotation};

    #[test]
    fn failed_fresh_authentication_rolls_back_candidate() {
        let mut rotation = SyntheticRotation::new("old", "candidate");
        rotation.stage().expect("stage synthetic candidate");

        rotation
            .verify_fresh_auth(false)
            .expect("record failed fresh authentication");

        assert_eq!(rotation.state(), RotationState::RolledBack);
        assert_eq!(rotation.active_key(), "old");
        assert_eq!(rotation.staged_key(), None);
    }
}
