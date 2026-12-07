//! The native-setup ceremony as a state machine (#20411; design #5884
//! §§3, 5, 7).
//!
//! The ceremony runs, in this order and no other:
//!
//! ```text
//! generate key → attest custody variant → show codes → transcription proof
//!   → sign setup statement → sign recovery set → publish both → created
//! ```
//!
//! Custody of the secret key and publication of the public artefacts are
//! injected ([`KeyCustody`], [`GenesisPublisher`]) so the same machine
//! drives a CLI, an app or a test model. The machine holds the §7
//! invariants:
//!
//! 1. **Nothing is created until everything is.** [`SetupCeremony::created`]
//!    is `None` until the publisher has accepted both artefacts.
//! 2. **Abort is clean.** [`SetupCeremony::abort`] and
//!    [`IncompleteCeremony::abort`] destroy the key before publication;
//!    nothing was published, so nothing dangles.
//! 3. **Resume is same-key or nothing.** A held key with no published
//!    setup is an [`IncompleteCeremony`]: resume it with that key or abort
//!    it. [`SetupCeremony::begin`] never generates over a held key.
//! 4. **Published is never rolled back.** Abort after publication is
//!    refused and the key stays.
//! 5. **Loss before recovery is stated, not fixed.** Codes exist only in
//!    memory: an interrupted ceremony shows fresh codes on resume, and the
//!    unpublished ones never become recovery material.
//! 6. **One genesis per identity.** A held key whose identity is already
//!    published is [`Begin::AlreadyCreated`], never a second setup.

use ed25519_dalek::SigningKey;
use rand::RngExt as _;

use crate::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_SEED_LEN, RECOVERY_SLOT_COUNT, RecoveryCode,
    RecoveryCodeError, RecoverySlot,
};
use crate::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, SetupCheckFailure, SetupError, verify_setup,
};

/// Device-local custody of the identity secret: the one key file
/// (#5884 §3). Implementations never transmit or log the key.
pub trait KeyCustody {
    /// The held key, if a key file exists.
    fn load(&self) -> Result<Option<SigningKey>, CustodyError>;
    /// Write the key file. Must refuse if one already exists.
    fn create(&mut self, key: &SigningKey) -> Result<(), CustodyError>;
    /// Delete the key file.
    fn destroy(&mut self) -> Result<(), CustodyError>;
}

/// Where the public genesis artefacts are published: the journal or
/// durable store that holds the identity's chain (#5884 §8).
pub trait GenesisPublisher {
    /// The published genesis for `identity`, if any.
    fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError>;
    /// Publish both artefacts atomically, or neither.
    fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError>;
}

/// Entropy the ceremony draws: the key seed, one seed per code and the
/// slot the transcription proof asks for. Injected for deterministic
/// tests; [`OsEntropy`] is the production source.
pub trait CeremonyEntropy {
    /// 32 bytes for the Ed25519 secret key.
    fn key_seed(&mut self) -> [u8; 32];
    /// 13 bytes for the code in `slot`.
    fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN];
    /// Which slot's code the user must type back, reduced modulo ten.
    fn challenge_index(&mut self) -> usize;
}

/// The OS CSPRNG (#5884 §3: never a password, login or server value).
#[derive(Debug, Default, Clone, Copy)]
pub struct OsEntropy;

impl CeremonyEntropy for OsEntropy {
    fn key_seed(&mut self) -> [u8; 32] {
        let mut seed = [0u8; 32];
        rand::rng().fill(&mut seed);
        seed
    }

    fn code_seed(&mut self, _slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
        let mut seed = [0u8; RECOVERY_SEED_LEN];
        rand::rng().fill(&mut seed);
        seed
    }

    fn challenge_index(&mut self) -> usize {
        rand::rng().random_range(0..RECOVERY_SLOT_COUNT)
    }
}

/// A custody failure, as the custody implementation reports it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("key custody: {0}")]
pub struct CustodyError(pub String);

/// A publication failure, as the publisher reports it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("publication: {0}")]
pub struct PublishError(pub String);

/// Why a ceremony step was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CeremonyError {
    /// The step is not the next one for the ceremony's stage.
    #[error("step {step} is out of order at stage {stage:?}")]
    OutOfOrder {
        /// The refused step.
        step: &'static str,
        /// Where the ceremony stands.
        stage: CeremonyStage,
    },
    /// The typed-back code is not the code for the challenged slot.
    #[error("that is not the code for {0}")]
    WrongCode(String),
    /// The typed-back text is not a well-formed code.
    #[error("not a recovery code: {0}")]
    NotACode(RecoveryCodeError),
    /// Abort after publication: published is never rolled back.
    #[error("the identity is published and cannot be rolled back")]
    AlreadyPublished,
    /// The artefacts failed their own verification before publication.
    #[error("artefacts failed verification: {0}")]
    SelfCheck(SetupCheckFailure),
    /// Building or signing an artefact failed.
    #[error(transparent)]
    Artefact(#[from] SetupError),
    /// Custody failed.
    #[error(transparent)]
    Custody(#[from] CustodyError),
    /// Publication failed; the ceremony can publish again.
    #[error(transparent)]
    Publish(#[from] PublishError),
}

/// Where a ceremony stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CeremonyStage {
    /// The key is held; nothing else has happened.
    KeyHeld,
    /// The user chose a custody variant under the parent disclosure.
    VariantAttested,
    /// The codes have been shown; the transcription proof is pending.
    CodesShown,
    /// The user typed the challenged code back correctly.
    TranscriptionProven,
    /// Both artefacts are signed; publication is pending or failed.
    Signed,
    /// Both artefacts are published: the identity exists.
    Published,
}

/// What [`SetupCeremony::begin`] found in custody.
#[derive(Debug)]
pub enum Begin<C, P> {
    /// No key was held: a fresh key was generated and stored.
    Fresh(Box<SetupCeremony<C, P>>),
    /// A key is held with no published setup: resume it or abort it.
    Incomplete(IncompleteCeremony<C, P>),
    /// The held key's identity is already published: nothing to set up.
    AlreadyCreated {
        /// The existing identity.
        identity: [u8; 32],
    },
}

/// A held key with no published setup (#5884 §7 invariant 3).
#[derive(Debug)]
pub struct IncompleteCeremony<C, P> {
    custody: C,
    publisher: P,
    key: SigningKey,
}

impl<C: KeyCustody, P: GenesisPublisher> IncompleteCeremony<C, P> {
    /// The identity of the held key.
    pub fn identity(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    /// Continue with the same key, from the start of the ceremony.
    pub fn resume(self) -> SetupCeremony<C, P> {
        SetupCeremony::at_key_held(self.custody, self.publisher, self.key)
    }

    /// Destroy the key: nothing was published, so nothing dangles.
    pub fn abort(mut self) -> Result<(C, P), CeremonyError> {
        self.custody.destroy()?;
        Ok((self.custody, self.publisher))
    }
}

/// The ceremony after its key exists.
pub struct SetupCeremony<C, P> {
    custody: C,
    publisher: P,
    key: SigningKey,
    stage: CeremonyStage,
    variant: Option<CustodyVariant>,
    codes: Option<GeneratedRecoveryCodes>,
    challenge: Option<RecoverySlot>,
    artefacts: Option<GenesisArtefacts>,
}

impl<C, P> std::fmt::Debug for SetupCeremony<C, P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupCeremony")
            .field("identity", &self.key.verifying_key().to_bytes())
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

impl<C: KeyCustody, P: GenesisPublisher> SetupCeremony<C, P> {
    /// Start setup: generate and store a key if custody holds none,
    /// otherwise report the held key as incomplete or already created.
    /// Never generates over a held key (#5884 §3).
    pub fn begin(
        mut custody: C,
        publisher: P,
        entropy: &mut impl CeremonyEntropy,
    ) -> Result<Begin<C, P>, CeremonyError> {
        if let Some(key) = custody.load()? {
            let identity = key.verifying_key().to_bytes();
            if publisher.published(&identity)?.is_some() {
                return Ok(Begin::AlreadyCreated { identity });
            }
            return Ok(Begin::Incomplete(IncompleteCeremony {
                custody,
                publisher,
                key,
            }));
        }
        let key = SigningKey::from_bytes(&entropy.key_seed());
        custody.create(&key)?;
        Ok(Begin::Fresh(Box::new(Self::at_key_held(
            custody, publisher, key,
        ))))
    }

    const fn at_key_held(custody: C, publisher: P, key: SigningKey) -> Self {
        Self {
            custody,
            publisher,
            key,
            stage: CeremonyStage::KeyHeld,
            variant: None,
            codes: None,
            challenge: None,
            artefacts: None,
        }
    }

    const fn expect(&self, step: &'static str, stage: CeremonyStage) -> Result<(), CeremonyError> {
        if self.stage as u8 == stage as u8 {
            Ok(())
        } else {
            Err(CeremonyError::OutOfOrder {
                step,
                stage: self.stage,
            })
        }
    }

    /// Where the ceremony stands.
    pub const fn stage(&self) -> CeremonyStage {
        self.stage
    }

    /// Record the custody variant the user chose.
    pub fn attest_variant(&mut self, variant: CustodyVariant) -> Result<(), CeremonyError> {
        self.expect("attest_variant", CeremonyStage::KeyHeld)?;
        self.variant = Some(variant);
        self.stage = CeremonyStage::VariantAttested;
        Ok(())
    }

    /// Generate the ten codes, to be shown once, and pick the slot the
    /// transcription proof will ask for.
    pub fn show_codes(
        &mut self,
        entropy: &mut impl CeremonyEntropy,
    ) -> Result<ShownCodes<'_>, CeremonyError> {
        self.expect("show_codes", CeremonyStage::VariantAttested)?;
        let identity = self.key.verifying_key().to_bytes();
        let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| entropy.code_seed(slot));
        let challenge = RecoverySlot::all()
            .nth(entropy.challenge_index() % RECOVERY_SLOT_COUNT)
            .ok_or(CeremonyError::OutOfOrder {
                step: "show_codes",
                stage: self.stage,
            })?;
        self.stage = CeremonyStage::CodesShown;
        self.challenge = Some(challenge);
        let codes = self.codes.insert(codes);
        Ok(ShownCodes { codes, challenge })
    }

    /// Check the typed-back code for the challenged slot (#5888
    /// invariant 15). A wrong code leaves the ceremony where it is.
    pub fn prove_transcription(&mut self, typed: &str) -> Result<(), CeremonyError> {
        self.expect("prove_transcription", CeremonyStage::CodesShown)?;
        let (Some(codes), Some(challenge)) = (&self.codes, self.challenge) else {
            return Err(CeremonyError::OutOfOrder {
                step: "prove_transcription",
                stage: self.stage,
            });
        };
        let code = RecoveryCode::parse(typed).map_err(CeremonyError::NotACode)?;
        let identity = self.key.verifying_key().to_bytes();
        let commitment = codes.commitments()[usize::from(challenge.index())];
        if !code.matches(&identity, challenge, &commitment) {
            return Err(CeremonyError::WrongCode(challenge.label()));
        }
        self.stage = CeremonyStage::TranscriptionProven;
        Ok(())
    }

    /// Sign both artefacts (statement first), verify them, and publish.
    /// A publication failure leaves the signed artefacts in place, so
    /// calling this again retries the same publication.
    pub fn publish(&mut self, created_at: AdvisoryDay) -> Result<[u8; 32], CeremonyError> {
        if self.stage == CeremonyStage::TranscriptionProven {
            let (Some(codes), Some(variant)) = (&self.codes, self.variant) else {
                return Err(CeremonyError::OutOfOrder {
                    step: "publish",
                    stage: self.stage,
                });
            };
            let artefacts = GenesisArtefacts::sign(&self.key, variant, codes, created_at)?;
            verify_setup(&artefacts.setup, &artefacts.recovery_set)
                .map_err(CeremonyError::SelfCheck)?;
            self.artefacts = Some(artefacts);
            // The codes have done their job; drop them from memory.
            self.codes = None;
            self.stage = CeremonyStage::Signed;
        }
        self.expect("publish", CeremonyStage::Signed)?;
        let Some(artefacts) = &self.artefacts else {
            return Err(CeremonyError::OutOfOrder {
                step: "publish",
                stage: self.stage,
            });
        };
        self.publisher.publish(artefacts)?;
        self.stage = CeremonyStage::Published;
        Ok(artefacts.setup.statement.identity)
    }

    /// The identity, once and only once it is published (§7 inv. 1).
    pub fn created(&self) -> Option<[u8; 32]> {
        (self.stage == CeremonyStage::Published).then(|| self.key.verifying_key().to_bytes())
    }

    /// Abandon the ceremony: destroys the key unless the identity is
    /// already published, which is never rolled back.
    pub fn abort(mut self) -> Result<(C, P), Box<(Self, CeremonyError)>> {
        if self.stage == CeremonyStage::Published {
            return Err(Box::new((self, CeremonyError::AlreadyPublished)));
        }
        match self.custody.destroy() {
            Ok(()) => Ok((self.custody, self.publisher)),
            Err(err) => Err(Box::new((self, err.into()))),
        }
    }

    /// Hand back custody and publisher, e.g. after publication.
    pub fn finish(self) -> (C, P) {
        (self.custody, self.publisher)
    }
}

/// The codes to show once, and the slot the user must type back.
pub struct ShownCodes<'a> {
    /// The ten codes; print them, never store them.
    pub codes: &'a GeneratedRecoveryCodes,
    /// The slot the transcription proof asks for.
    pub challenge: RecoverySlot,
}

impl std::fmt::Debug for ShownCodes<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShownCodes")
            .field("codes", &"[redacted]")
            .field("challenge", &self.challenge)
            .finish()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::setup_statement::{GenesisIndex, SECONDS_PER_DAY};
    use proptest::prelude::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    const DAY: u64 = 1_796_601_600;

    /// A key file that can be told to fail.
    #[derive(Debug, Clone, Default)]
    struct MemCustody {
        file: Rc<RefCell<Option<[u8; 32]>>>,
        fail_next: Rc<RefCell<bool>>,
    }

    impl MemCustody {
        fn held(&self) -> Option<[u8; 32]> {
            self.file
                .borrow()
                .as_ref()
                .map(|seed| SigningKey::from_bytes(seed).verifying_key().to_bytes())
        }

        fn take_failure(&self) -> Result<(), CustodyError> {
            if std::mem::take(&mut *self.fail_next.borrow_mut()) {
                Err(CustodyError("disk full".to_owned()))
            } else {
                Ok(())
            }
        }
    }

    impl KeyCustody for MemCustody {
        fn load(&self) -> Result<Option<SigningKey>, CustodyError> {
            Ok(self.file.borrow().as_ref().map(SigningKey::from_bytes))
        }

        fn create(&mut self, key: &SigningKey) -> Result<(), CustodyError> {
            self.take_failure()?;
            let mut file = self.file.borrow_mut();
            if file.is_some() {
                return Err(CustodyError("key file exists".to_owned()));
            }
            *file = Some(key.to_bytes());
            Ok(())
        }

        fn destroy(&mut self) -> Result<(), CustodyError> {
            self.take_failure()?;
            *self.file.borrow_mut() = None;
            Ok(())
        }
    }

    /// A journal that admits through [`GenesisIndex`] and can be told
    /// to fail.
    #[derive(Debug, Clone, Default)]
    struct MemPublisher {
        published: Rc<RefCell<Vec<GenesisArtefacts>>>,
        index: Rc<RefCell<GenesisIndex>>,
        fail_next: Rc<RefCell<bool>>,
    }

    impl GenesisPublisher for MemPublisher {
        fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
            Ok(self
                .published
                .borrow()
                .iter()
                .find(|a| a.setup.statement.identity == *identity)
                .cloned())
        }

        fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
            if std::mem::take(&mut *self.fail_next.borrow_mut()) {
                return Err(PublishError("journal unavailable".to_owned()));
            }
            self.index
                .borrow_mut()
                .admit(&artefacts.setup, &artefacts.recovery_set)
                .map_err(|err| PublishError(err.to_string()))?;
            let mut published = self.published.borrow_mut();
            if !published.contains(artefacts) {
                published.push(artefacts.clone());
            }
            Ok(())
        }
    }

    /// Deterministic entropy: a counter.
    #[derive(Debug, Default)]
    struct Counter(u8);

    impl CeremonyEntropy for Counter {
        fn key_seed(&mut self) -> [u8; 32] {
            self.0 = self.0.wrapping_add(1);
            [self.0; 32]
        }

        fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
            [self.0 ^ slot.index(); RECOVERY_SEED_LEN]
        }

        fn challenge_index(&mut self) -> usize {
            usize::from(self.0)
        }
    }

    type Ceremony = SetupCeremony<MemCustody, MemPublisher>;

    fn fresh(custody: &MemCustody, publisher: &MemPublisher, entropy: &mut Counter) -> Ceremony {
        match SetupCeremony::begin(custody.clone(), publisher.clone(), entropy).unwrap() {
            Begin::Fresh(c) => *c,
            other => panic!("expected a fresh ceremony, got {other:?}"),
        }
    }

    fn challenged_code(ceremony: &mut Ceremony, entropy: &mut Counter) -> String {
        let shown = ceremony.show_codes(entropy).unwrap();
        shown.codes.code(shown.challenge).canonical().to_owned()
    }

    fn run_to_published(ceremony: &mut Ceremony, entropy: &mut Counter) -> [u8; 32] {
        ceremony.attest_variant(CustodyVariant::B).unwrap();
        let code = challenged_code(ceremony, entropy);
        ceremony.prove_transcription(&code).unwrap();
        ceremony.publish(AdvisoryDay::containing(DAY)).unwrap()
    }

    #[test]
    fn happy_path_creates_exactly_at_publication() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        assert!(custody.held().is_some());
        assert_eq!(ceremony.created(), None);
        let identity = run_to_published(&mut ceremony, &mut entropy);
        assert_eq!(ceremony.created(), Some(identity));
        assert_eq!(custody.held(), Some(identity));
        let record = publisher.published(&identity).unwrap().unwrap();
        assert!(verify_setup(&record.setup, &record.recovery_set).is_ok());
        // Setup again over the same key file finds it created (inv. 6).
        assert!(matches!(
            SetupCeremony::begin(custody.clone(), publisher.clone(), &mut entropy).unwrap(),
            Begin::AlreadyCreated { identity: found } if found == identity
        ));
    }

    #[test]
    fn steps_must_come_in_order() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        assert!(matches!(
            ceremony.show_codes(&mut entropy),
            Err(CeremonyError::OutOfOrder { .. })
        ));
        assert!(matches!(
            ceremony.prove_transcription("x"),
            Err(CeremonyError::OutOfOrder { .. })
        ));
        assert!(matches!(
            ceremony.publish(AdvisoryDay::containing(DAY)),
            Err(CeremonyError::OutOfOrder { .. })
        ));
        ceremony.attest_variant(CustodyVariant::A).unwrap();
        assert!(matches!(
            ceremony.attest_variant(CustodyVariant::B),
            Err(CeremonyError::OutOfOrder { .. })
        ));
        assert!(publisher.published.borrow().is_empty());
    }

    /// #5888 invariant 15: the signed set waits for a correct type-back.
    #[test]
    fn transcription_proof_gates_signing() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        ceremony.attest_variant(CustodyVariant::B).unwrap();
        let shown = ceremony.show_codes(&mut entropy).unwrap();
        let challenge = shown.challenge;
        let other = RecoverySlot::new((challenge.index() + 1) % 10).unwrap();
        let wrong = shown.codes.code(other).canonical().to_owned();
        let right = shown.codes.code(challenge).printed().as_str().to_owned();
        assert!(matches!(
            ceremony.prove_transcription(&wrong),
            Err(CeremonyError::WrongCode(_))
        ));
        assert!(matches!(
            ceremony.prove_transcription("!!"),
            Err(CeremonyError::NotACode(_))
        ));
        assert_eq!(ceremony.stage(), CeremonyStage::CodesShown);
        assert!(matches!(
            ceremony.publish(AdvisoryDay::containing(DAY)),
            Err(CeremonyError::OutOfOrder { .. })
        ));
        // The printed, grouped form types back fine.
        ceremony.prove_transcription(&right).unwrap();
        assert!(ceremony.publish(AdvisoryDay::containing(DAY)).is_ok());
    }

    #[test]
    fn failed_publication_retries_the_same_artefacts() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        ceremony.attest_variant(CustodyVariant::DReady).unwrap();
        let code = challenged_code(&mut ceremony, &mut entropy);
        ceremony.prove_transcription(&code).unwrap();
        *publisher.fail_next.borrow_mut() = true;
        assert!(matches!(
            ceremony.publish(AdvisoryDay::containing(DAY)),
            Err(CeremonyError::Publish(_))
        ));
        assert_eq!(ceremony.stage(), CeremonyStage::Signed);
        assert_eq!(ceremony.created(), None);
        let signed = ceremony.artefacts.clone().unwrap();
        // A later day does not re-sign: the retry publishes what was signed.
        ceremony
            .publish(AdvisoryDay::containing(DAY + SECONDS_PER_DAY))
            .unwrap();
        assert_eq!(publisher.published.borrow().as_slice(), &[signed]);
    }

    #[test]
    fn abort_before_publication_is_clean_and_after_is_refused() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        ceremony.attest_variant(CustodyVariant::C).unwrap();
        ceremony.abort().unwrap();
        assert_eq!(custody.held(), None);
        assert!(publisher.published.borrow().is_empty());

        let mut ceremony = fresh(&custody, &publisher, &mut entropy);
        let identity = run_to_published(&mut ceremony, &mut entropy);
        let (ceremony, err) = *ceremony.abort().unwrap_err();
        assert_eq!(err, CeremonyError::AlreadyPublished);
        assert_eq!(ceremony.created(), Some(identity));
        assert_eq!(custody.held(), Some(identity));
    }

    #[test]
    fn incomplete_ceremony_resumes_with_the_same_key_or_aborts() {
        let (custody, publisher, mut entropy) = (
            MemCustody::default(),
            MemPublisher::default(),
            Counter::default(),
        );
        let mut first = fresh(&custody, &publisher, &mut entropy);
        first.attest_variant(CustodyVariant::B).unwrap();
        let identity = custody.held().unwrap();
        drop(first); // interrupted
        let Begin::Incomplete(incomplete) =
            SetupCeremony::begin(custody.clone(), publisher.clone(), &mut entropy).unwrap()
        else {
            panic!("expected an incomplete ceremony");
        };
        assert_eq!(incomplete.identity(), identity);
        let mut resumed = incomplete.resume();
        assert_eq!(resumed.stage(), CeremonyStage::KeyHeld);
        assert_eq!(run_to_published(&mut resumed, &mut entropy), identity);

        let other = MemCustody::default();
        drop(fresh(&other, &publisher, &mut entropy));
        let Begin::Incomplete(incomplete) =
            SetupCeremony::begin(other.clone(), publisher.clone(), &mut entropy).unwrap()
        else {
            panic!("expected an incomplete ceremony");
        };
        incomplete.abort().unwrap();
        assert_eq!(other.held(), None);
    }

    /// One step of the interruption model.
    #[derive(Debug, Clone, Copy)]
    enum Op {
        Attest,
        Show,
        ProveRight,
        ProveWrong,
        Publish,
        PublishFails,
        Abort,
        AbortFails,
        Crash,
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            Just(Op::Attest),
            Just(Op::Show),
            Just(Op::ProveRight),
            Just(Op::ProveWrong),
            Just(Op::Publish),
            Just(Op::PublishFails),
            Just(Op::Abort),
            Just(Op::AbortFails),
            Just(Op::Crash),
        ]
    }

    proptest! {
        /// Model-based interruption test (#5884 §7): any sequence of
        /// steps, failures, crashes and aborts holds invariants 1–4 and 6.
        #[test]
        fn interruptions_hold_the_invariants(ops in proptest::collection::vec(arb_op(), 1..40)) {
            let (custody, publisher, mut entropy) =
                (MemCustody::default(), MemPublisher::default(), Counter::default());
            let mut live: Option<Ceremony> = None;
            let mut code: Option<String> = None;
            for op in ops {
                if live.is_none() {
                    code = None;
                    let held_before = custody.held();
                    match SetupCeremony::begin(custody.clone(), publisher.clone(), &mut entropy).unwrap() {
                        Begin::Fresh(c) => {
                            prop_assert_eq!(held_before, None);
                            live = Some(*c);
                        }
                        // Inv. 3: a held, unpublished key resumes as itself.
                        Begin::Incomplete(i) => {
                            prop_assert_eq!(Some(i.identity()), held_before);
                            prop_assert!(publisher.published(&i.identity()).unwrap().is_none());
                            live = Some(i.resume());
                        }
                        // Inv. 6: a published identity is never set up again.
                        Begin::AlreadyCreated { identity } => {
                            prop_assert_eq!(Some(identity), held_before);
                            prop_assert!(publisher.published(&identity).unwrap().is_some());
                            break;
                        }
                    }
                }
                let Some(mut ceremony) = live.take() else { break };
                match op {
                    Op::Attest => {
                        let _ = ceremony.attest_variant(CustodyVariant::B);
                    }
                    Op::Show => {
                        if let Ok(shown) = ceremony.show_codes(&mut entropy) {
                            code = Some(shown.codes.code(shown.challenge).canonical().to_owned());
                        }
                    }
                    Op::ProveRight => {
                        if let Some(c) = &code {
                            let _ = ceremony.prove_transcription(c);
                        }
                    }
                    Op::ProveWrong => {
                        let _ = ceremony.prove_transcription("0000-0000-0000-0000-0000");
                    }
                    Op::Publish => {
                        let _ = ceremony.publish(AdvisoryDay::containing(DAY));
                    }
                    Op::PublishFails => {
                        *publisher.fail_next.borrow_mut() = true;
                        prop_assert!(ceremony.publish(AdvisoryDay::containing(DAY)).is_err());
                        *publisher.fail_next.borrow_mut() = false;
                    }
                    Op::Abort | Op::AbortFails => {
                        let was_published = ceremony.created().is_some();
                        let identity = custody.held();
                        *custody.fail_next.borrow_mut() = matches!(op, Op::AbortFails);
                        match ceremony.abort() {
                            Ok(_) => {
                                // Inv. 2: clean abort, nothing published.
                                prop_assert!(!was_published);
                                prop_assert_eq!(custody.held(), None);
                                prop_assert!(publisher.published.borrow().is_empty());
                                continue;
                            }
                            Err(boxed) => {
                                let (c, err) = *boxed;
                                // Inv. 4: published is never rolled back.
                                prop_assert!(was_published || matches!(err, CeremonyError::Custody(_)));
                                prop_assert_eq!(custody.held(), identity);
                                ceremony = c;
                            }
                        }
                        *custody.fail_next.borrow_mut() = false;
                    }
                    Op::Crash => {
                        drop(ceremony);
                        continue;
                    }
                }
                // Inv. 1: created exactly when the journal holds it.
                let identity = custody.held().unwrap();
                let in_journal = publisher.published(&identity).unwrap().is_some();
                prop_assert_eq!(ceremony.created().is_some(), in_journal);
                prop_assert_eq!(ceremony.stage() == CeremonyStage::Published, in_journal);
                // Inv. 6: at most one genesis ever published.
                prop_assert!(publisher.published.borrow().len() <= 1);
                live = Some(ceremony);
            }
        }
    }
}
