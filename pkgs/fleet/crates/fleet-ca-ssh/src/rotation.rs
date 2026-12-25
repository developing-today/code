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
        self.state = if succeeded {
            RotationState::Verified
        } else {
            RotationState::RolledBack
        };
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

    #[derive(Debug, Clone, Copy)]
    enum Command {
        Stage,
        Verify(bool),
        Commit,
        Rollback,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ModelPhase {
        Active,
        Staged,
        Verified,
        Committed,
        RolledBack,
    }

    struct Model {
        phase: ModelPhase,
    }

    impl Model {
        fn new() -> Self {
            Self {
                phase: ModelPhase::Active,
            }
        }

        fn apply(&mut self, command: Command) -> bool {
            match (self.phase, command) {
                (ModelPhase::Active, Command::Stage) => self.phase = ModelPhase::Staged,
                (ModelPhase::Staged, Command::Verify(true)) => self.phase = ModelPhase::Verified,
                (ModelPhase::Staged, Command::Verify(false)) => self.phase = ModelPhase::RolledBack,
                (ModelPhase::Verified, Command::Commit) => self.phase = ModelPhase::Committed,
                (ModelPhase::Staged | ModelPhase::Verified, Command::Rollback) => {
                    self.phase = ModelPhase::RolledBack
                }
                _ => return false,
            }
            true
        }
    }

    fn apply(rotation: &mut SyntheticRotation, command: Command) -> bool {
        match command {
            Command::Stage => rotation.stage().is_ok(),
            Command::Verify(succeeded) => rotation.verify_fresh_auth(succeeded).is_ok(),
            Command::Commit => rotation.commit().is_ok(),
            Command::Rollback => rotation.rollback().is_ok(),
        }
    }

    fn assert_matches_model(rotation: &SyntheticRotation, model: &Model) {
        let (state, active_key, staged_key) = match model.phase {
            ModelPhase::Active => (RotationState::Active, "old", None),
            ModelPhase::Staged => (RotationState::Staged, "old", Some("candidate")),
            ModelPhase::Verified => (RotationState::Verified, "old", Some("candidate")),
            ModelPhase::Committed => (RotationState::Committed, "candidate", None),
            ModelPhase::RolledBack => (RotationState::RolledBack, "old", None),
        };
        assert_eq!(rotation.state(), state);
        assert_eq!(rotation.active_key(), active_key);
        assert_eq!(rotation.staged_key(), staged_key);
    }

    fn command(index: usize) -> Command {
        match index {
            0 => Command::Stage,
            1 => Command::Verify(false),
            2 => Command::Verify(true),
            3 => Command::Commit,
            4 => Command::Rollback,
            _ => unreachable!("command index is in the generated range"),
        }
    }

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

    #[test]
    fn generated_commands_match_the_rotation_state_model() {
        // Oracle: an independent transition model specifies which commands are
        // legal and which key remains active after each transition. Exhaustive
        // command sequences through length five cover invalid transitions and
        // both terminal outcomes, including rollback after fresh-auth failure.
        for length in 0..=5_u32 {
            for encoded in 0..5_usize.pow(length) {
                let mut rotation = SyntheticRotation::new("old", "candidate");
                let mut model = Model::new();
                assert_matches_model(&rotation, &model);
                let mut digits = encoded;

                for _ in 0..length {
                    let next = digits % 5;
                    digits /= 5;
                    let next = command(next);
                    let expected_accepted = model.apply(next);
                    let accepted = apply(&mut rotation, next);

                    assert_eq!(
                        accepted, expected_accepted,
                        "command acceptance diverged after {next:?}"
                    );
                    assert_matches_model(&rotation, &model);
                }
            }
        }
    }
}
