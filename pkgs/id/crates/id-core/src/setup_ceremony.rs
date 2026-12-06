//! Injectable native ID setup ceremony (#20411).
//!
//! This module enforces the shared ordering from #5884 §§5-8 and #5888 §9.
//! A platform supplies key custody and durable publication; neither adapter
//! is allowed to report success before its operation is durable. The ceremony
//! itself keeps recovery codes volatile and never passes them to a publisher.

use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

use crate::native_setup::{
    CustodyVariant, RECOVERY_SLOT_COUNT, RecoveryCode, RecoveryCodeError, RecoverySet,
    RecoverySetError, SetupError, SetupStatement, SignedRecoverySet, SignedSetupStatement,
    recovery_key_commitment,
};

/// State of a native setup ceremony.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupCeremonyState {
    /// A fresh or resumed key awaits an explicit custody choice.
    AwaitingVariant,
    /// Recovery codes were generated and await transcription proof.
    AwaitingTranscription,
    /// Signed artifacts are prepared and await durable publication.
    ReadyToPublish,
    /// Both genesis artifacts were durably published.
    Created,
    /// The unpublished key and ceremony were explicitly abandoned.
    Aborted,
}

/// Adapter for key generation, no-overwrite storage, resume and abort.
///
/// `create_keypair_if_absent` must fail if any identity key already exists;
/// it must never replace one. `resume_unpublished_key` must load the existing
/// key and fail if its genesis has already been published. `destroy_unpublished`
/// deletes only the key named by `identity` and only before publication.
pub trait SetupKeyCustody {
    /// Adapter-specific storage error.
    type Error: std::fmt::Display;

    /// Generate and persist a new OS-CSPRNG key exactly once.
    fn create_keypair_if_absent(&mut self) -> Result<SigningKey, Self::Error>;

    /// Resume the exact key from an unpublished ceremony; never generate one.
    fn resume_unpublished_key(&mut self) -> Result<SigningKey, Self::Error>;

    /// Destroy an unpublished key when the ceremony is abandoned.
    fn destroy_unpublished(&mut self, identity: &[u8; 32]) -> Result<(), Self::Error>;
}

/// Adapter for atomic publication of the signed public genesis artifacts.
///
/// `Ok(())` means both artifacts are durably acknowledged. Implementations
/// must not return success for signature validity alone. Publication should
/// be idempotent so a resume can safely retry after an uncertain transport
/// result. Recovery plaintext and private recovery seeds are never supplied.
pub trait SetupPublisher {
    /// Adapter-specific publication error.
    type Error: std::fmt::Display;

    /// Atomically publish the signed setup statement and RecoverySet.
    fn publish_genesis(
        &mut self,
        setup: &SignedSetupStatement,
        recovery_set: &SignedRecoverySet,
    ) -> Result<(), Self::Error>;
}

/// One volatile native setup ceremony bound to one identity key.
pub struct SetupCeremony {
    key: Option<SigningKey>,
    identity: [u8; 32],
    created_at_day: u64,
    state: SetupCeremonyState,
    custody_variant: Option<CustodyVariant>,
    recovery_codes: Option<[RecoveryCode; RECOVERY_SLOT_COUNT]>,
    recovery_set: Option<RecoverySet>,
    transcription_slot: Option<u8>,
    setup: Option<SignedSetupStatement>,
    signed_recovery_set: Option<SignedRecoverySet>,
}

impl SetupCeremony {
    /// Start a new ceremony after custody has atomically created and stored a key.
    pub fn begin_new<C: SetupKeyCustody>(
        custody: &mut C,
        created_at_day: u64,
    ) -> Result<Self, SetupCeremonyError> {
        let key = custody
            .create_keypair_if_absent()
            .map_err(|error| SetupCeremonyError::Custody(error.to_string()))?;
        Ok(Self::from_key(key, created_at_day))
    }

    /// Resume an incomplete ceremony with its already-stored key.
    ///
    /// Codes are regenerated for this same key; the custody adapter rejects
    /// this call once genesis has been published.
    pub fn resume<C: SetupKeyCustody>(
        custody: &mut C,
        created_at_day: u64,
    ) -> Result<Self, SetupCeremonyError> {
        let key = custody
            .resume_unpublished_key()
            .map_err(|error| SetupCeremonyError::Custody(error.to_string()))?;
        Ok(Self::from_key(key, created_at_day))
    }

    fn from_key(key: SigningKey, created_at_day: u64) -> Self {
        let identity = key.verifying_key().to_bytes();
        Self {
            key: Some(key),
            identity,
            created_at_day,
            state: SetupCeremonyState::AwaitingVariant,
            custody_variant: None,
            recovery_codes: None,
            recovery_set: None,
            transcription_slot: None,
            setup: None,
            signed_recovery_set: None,
        }
    }

    /// Current public state, suitable for a client to choose its next screen.
    #[must_use]
    pub const fn state(&self) -> SetupCeremonyState {
        self.state
    }

    /// Stable identity id for this ceremony.
    #[must_use]
    pub const fn identity(&self) -> &[u8; 32] {
        &self.identity
    }

    /// Record the user's disclosed custody choice and generate ten codes.
    pub fn choose_variant(&mut self, variant: CustodyVariant) -> Result<(), SetupCeremonyError> {
        self.require_state(SetupCeremonyState::AwaitingVariant)?;
        let key = self.key.as_ref().ok_or(SetupCeremonyError::InvalidState)?;
        let codes = std::array::from_fn(|_| RecoveryCode::generate());
        let mut slots = [[0; 32]; RECOVERY_SLOT_COUNT];
        for (slot, code) in codes.iter().enumerate() {
            let seed = Zeroizing::new(
                code.derive_key_seed(&self.identity, slot as u8)
                    .map_err(SetupCeremonyError::RecoveryCode)?,
            );
            let recovery_key = SigningKey::from_bytes(&seed);
            slots[slot] = recovery_key_commitment(&recovery_key.verifying_key().to_bytes());
        }
        self.custody_variant = Some(variant);
        self.recovery_codes = Some(codes);
        self.recovery_set = Some(RecoverySet {
            identity: self.identity,
            set_generation: 1,
            slots,
            created_at: self.created_at_day.saturating_mul(86_400),
        });
        let selected = rand::rng().random_range(0..RECOVERY_SLOT_COUNT);
        self.transcription_slot = Some(selected as u8);
        self.state = SetupCeremonyState::AwaitingTranscription;
        let _ = key;
        Ok(())
    }

    /// Recovery codes for one-time display and user-controlled saving.
    #[must_use]
    pub fn recovery_codes(&self) -> Option<&[RecoveryCode; RECOVERY_SLOT_COUNT]> {
        self.recovery_codes.as_ref()
    }

    /// Zero-based code slot the client must ask the user to transcribe.
    #[must_use]
    pub const fn transcription_slot(&self) -> Option<u8> {
        self.transcription_slot
    }

    /// Prove transcription of the selected code before either artifact is signed.
    pub fn prove_transcription(&mut self, entered: &str) -> Result<(), SetupCeremonyError> {
        self.require_state(SetupCeremonyState::AwaitingTranscription)?;
        let slot = usize::from(
            self.transcription_slot
                .ok_or(SetupCeremonyError::InvalidState)?,
        );
        let codes = self
            .recovery_codes
            .as_ref()
            .ok_or(SetupCeremonyError::InvalidState)?;
        let expected = codes.get(slot).ok_or(SetupCeremonyError::InvalidState)?;
        let typed = RecoveryCode::parse(entered).map_err(SetupCeremonyError::RecoveryCode)?;
        if expected.to_string() != typed.to_string() {
            return Err(SetupCeremonyError::IncorrectTranscription);
        }
        self.prepare_artifacts()?;
        Ok(())
    }

    fn prepare_artifacts(&mut self) -> Result<(), SetupCeremonyError> {
        let key = self.key.as_ref().ok_or(SetupCeremonyError::InvalidState)?;
        let recovery_set = self
            .recovery_set
            .as_ref()
            .ok_or(SetupCeremonyError::InvalidState)?;
        let signed_recovery_set = recovery_set
            .sign(key)
            .map_err(SetupCeremonyError::RecoverySet)?;
        let statement = SetupStatement {
            identity: self.identity,
            custody_variant: self
                .custody_variant
                .ok_or(SetupCeremonyError::InvalidState)?,
            recovery_set: signed_recovery_set
                .digest()
                .map_err(SetupCeremonyError::RecoverySet)?,
            prev: None,
            created_at: self.created_at_day,
        }
        .sign(key)
        .map_err(SetupCeremonyError::Setup)?;
        self.setup = Some(statement);
        self.signed_recovery_set = Some(signed_recovery_set);
        self.state = SetupCeremonyState::ReadyToPublish;
        Ok(())
    }

    /// Prepared artifacts; available only after transcription and signing.
    #[must_use]
    pub fn signed_artifacts(
        &self,
    ) -> Option<(&SignedSetupStatement, &SignedRecoverySet)> {
        Some((self.setup.as_ref()?, self.signed_recovery_set.as_ref()?))
    }

    /// Publish both public genesis objects and mark the identity created only
    /// after the adapter confirms durable publication.
    pub fn publish<P: SetupPublisher>(
        &mut self,
        publisher: &mut P,
    ) -> Result<[u8; 32], SetupCeremonyError> {
        self.require_state(SetupCeremonyState::ReadyToPublish)?;
        let setup = self.setup.as_ref().ok_or(SetupCeremonyError::InvalidState)?;
        let recovery_set = self
            .signed_recovery_set
            .as_ref()
            .ok_or(SetupCeremonyError::InvalidState)?;
        publisher
            .publish_genesis(setup, recovery_set)
            .map_err(|error| SetupCeremonyError::Publication(error.to_string()))?;
        self.state = SetupCeremonyState::Created;
        self.recovery_codes = None;
        Ok(self.identity)
    }

    /// Abandon an unpublished ceremony and ask custody to delete its local key.
    pub fn abort<C: SetupKeyCustody>(
        &mut self,
        custody: &mut C,
    ) -> Result<(), SetupCeremonyError> {
        if self.state == SetupCeremonyState::Created || self.state == SetupCeremonyState::Aborted
        {
            return Err(SetupCeremonyError::InvalidState);
        }
        custody
            .destroy_unpublished(&self.identity)
            .map_err(|error| SetupCeremonyError::Custody(error.to_string()))?;
        self.key = None;
        self.recovery_codes = None;
        self.recovery_set = None;
        self.setup = None;
        self.signed_recovery_set = None;
        self.state = SetupCeremonyState::Aborted;
        Ok(())
    }

    fn require_state(&self, expected: SetupCeremonyState) -> Result<(), SetupCeremonyError> {
        if self.state == expected {
            Ok(())
        } else {
            Err(SetupCeremonyError::InvalidState)
        }
    }
}

/// State-machine and adapter errors for native setup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetupCeremonyError {
    /// The adapter rejected key custody or cleanup.
    #[error("setup key custody failed: {0}")]
    Custody(String),
    /// A transition was attempted in the wrong ceremony state.
    #[error("invalid setup ceremony state")]
    InvalidState,
    /// A typed or normalized transcription did not match the selected code.
    #[error("recovery-code transcription did not match")]
    IncorrectTranscription,
    /// Recovery-code parsing or derivation failed.
    #[error("recovery code failed: {0}")]
    RecoveryCode(RecoveryCodeError),
    /// Recovery-set signing or hashing failed.
    #[error("recovery set failed: {0}")]
    RecoverySet(RecoverySetError),
    /// Setup statement signing failed.
    #[error("setup statement failed: {0}")]
    Setup(SetupError),
    /// Publication was not durably acknowledged.
    #[error("genesis publication failed: {0}")]
    Publication(String),
}
