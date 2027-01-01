//! Spec-derived test table for `id_core::setup_ceremony` (Refs #20793, #20785).
//!
//! Covers:
//! - Deterministic `SetupCeremony::begin` classification: `Fresh`, `Incomplete`,
//!   and `AlreadyCreated`.
//! - Strict stage progression (`KeyHeld` -> `VariantAttested` -> `CodesShown` ->
//!   `TranscriptionProven` -> `Published`) and `CeremonyError::OutOfOrder`
//!   rejection for out-of-sequence steps.
//! - `prove_transcription` rejection of malformed (`NotACode`) and wrong-slot
//!   (`WrongCode`) inputs without advancing the stage.
//! - Retryable publication failure (leaving stage at `Signed` until retry
//!   succeeds) and `CeremonyError::AlreadyPublished` refusal on post-publish
//!   `abort`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySlot};
use id_core::setup_ceremony::{
    Begin, CeremonyEntropy, CeremonyError, CeremonyStage, CustodyError, GenesisPublisher,
    KeyCustody, PublishError, SetupCeremony,
};
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};

struct MemCustody {
    key: Option<SigningKey>,
}

impl MemCustody {
    const fn empty() -> Self {
        Self { key: None }
    }
}

impl KeyCustody for MemCustody {
    fn load(&self) -> Result<Option<SigningKey>, CustodyError> {
        Ok(self.key.clone())
    }

    fn create(&mut self, key: &SigningKey) -> Result<(), CustodyError> {
        if self.key.is_some() {
            return Err(CustodyError("key already exists".to_owned()));
        }
        self.key = Some(key.clone());
        Ok(())
    }

    fn destroy(&mut self) -> Result<(), CustodyError> {
        self.key = None;
        Ok(())
    }
}

struct MemPublisher {
    records: BTreeMap<[u8; 32], GenesisArtefacts>,
    fail_next: bool,
}

impl MemPublisher {
    const fn new() -> Self {
        Self {
            records: BTreeMap::new(),
            fail_next: false,
        }
    }
}

impl GenesisPublisher for MemPublisher {
    fn published(&self, identity: &[u8; 32]) -> Result<Option<GenesisArtefacts>, PublishError> {
        Ok(self.records.get(identity).cloned())
    }

    fn publish(&mut self, artefacts: &GenesisArtefacts) -> Result<(), PublishError> {
        if self.fail_next {
            self.fail_next = false;
            return Err(PublishError("transient outage".to_owned()));
        }
        self.records
            .insert(artefacts.setup.statement.identity, artefacts.clone());
        Ok(())
    }
}

struct FixedEntropy {
    key_byte: u8,
    challenge: usize,
}

impl CeremonyEntropy for FixedEntropy {
    fn key_seed(&mut self) -> [u8; 32] {
        [self.key_byte; 32]
    }

    fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
        [self.key_byte.wrapping_add(slot.index()); RECOVERY_SEED_LEN]
    }

    fn challenge_index(&mut self) -> usize {
        self.challenge
    }
}

#[test]
fn ceremony_happy_path_stage_table_and_already_created() {
    let mut entropy = FixedEntropy {
        key_byte: 0x3A,
        challenge: 4,
    };
    let Ok(Begin::Fresh(mut ceremony)) =
        SetupCeremony::begin(MemCustody::empty(), MemPublisher::new(), &mut entropy)
    else {
        panic!("expected Begin::Fresh");
    };

    assert_eq!(ceremony.stage(), CeremonyStage::KeyHeld);
    assert_eq!(ceremony.created(), None);

    // Out-of-order calls before variant attestation are refused.
    assert_eq!(
        ceremony.show_codes(&mut entropy).err(),
        Some(CeremonyError::OutOfOrder {
            step: "show_codes",
            stage: CeremonyStage::KeyHeld,
        })
    );
    assert_eq!(
        ceremony
            .prove_transcription("AAAA-AAAA-AAAA-AAAA-AAAA")
            .err(),
        Some(CeremonyError::OutOfOrder {
            step: "prove_transcription",
            stage: CeremonyStage::KeyHeld,
        })
    );

    assert_eq!(ceremony.attest_variant(CustodyVariant::A), Ok(()));
    assert_eq!(ceremony.stage(), CeremonyStage::VariantAttested);

    let (challenge_slot, right_code, wrong_slot_code) = {
        let Ok(shown) = ceremony.show_codes(&mut entropy) else {
            panic!("show_codes must succeed");
        };
        let other_slot = if shown.challenge.index() == 0 {
            RecoverySlot::all().nth(1)
        } else {
            RecoverySlot::all().next()
        };
        let Some(other_slot) = other_slot else {
            panic!("alternate slot must exist");
        };
        (
            shown.challenge,
            shown.codes.code(shown.challenge).printed().to_string(),
            shown.codes.code(other_slot).printed().to_string(),
        )
    };
    assert_eq!(ceremony.stage(), CeremonyStage::CodesShown);

    // Malformed code and wrong-slot code fail without advancing stage.
    assert!(matches!(
        ceremony.prove_transcription("not-valid!"),
        Err(CeremonyError::NotACode(_))
    ));
    assert_eq!(ceremony.stage(), CeremonyStage::CodesShown);

    assert_eq!(
        ceremony.prove_transcription(&wrong_slot_code),
        Err(CeremonyError::WrongCode(challenge_slot.label()))
    );
    assert_eq!(ceremony.stage(), CeremonyStage::CodesShown);

    // Correct code advances to TranscriptionProven.
    assert_eq!(ceremony.prove_transcription(&right_code), Ok(()));
    assert_eq!(ceremony.stage(), CeremonyStage::TranscriptionProven);

    // Publish succeeds and exposes created() identity.
    let day = AdvisoryDay::containing(1_735_344_000);
    let Ok(identity) = ceremony.publish(day) else {
        panic!("publish must succeed");
    };
    assert_eq!(ceremony.stage(), CeremonyStage::Published);
    assert_eq!(ceremony.created(), Some(identity));

    // Abort after publish is refused with AlreadyPublished.
    let Err(boxed) = ceremony.abort() else {
        panic!("abort after publish must fail");
    };
    let (ceremony, err) = *boxed;
    assert_eq!(err, CeremonyError::AlreadyPublished);

    // Re-running begin on the same custody + publisher reports AlreadyCreated.
    let (custody, publisher) = ceremony.finish();
    let Ok(Begin::AlreadyCreated { identity: existing }) =
        SetupCeremony::begin(custody, publisher, &mut entropy)
    else {
        panic!("expected Begin::AlreadyCreated");
    };
    assert_eq!(existing, identity);
}

#[test]
fn ceremony_incomplete_resume_abort_and_publish_retry() {
    let mut entropy = FixedEntropy {
        key_byte: 0x5C,
        challenge: 2,
    };

    // Start fresh, then drop ceremony to simulate interruption before publish.
    let Ok(Begin::Fresh(ceremony)) =
        SetupCeremony::begin(MemCustody::empty(), MemPublisher::new(), &mut entropy)
    else {
        panic!("expected Begin::Fresh");
    };
    let (custody, mut publisher) = ceremony.finish();

    // Next begin sees Begin::Incomplete; abort destroys key cleanly.
    let Ok(Begin::Incomplete(incomplete)) = SetupCeremony::begin(custody, publisher, &mut entropy)
    else {
        panic!("expected Begin::Incomplete");
    };
    let held_id = incomplete.identity();
    let Ok((custody_after_abort, publisher_after_abort)) = incomplete.abort() else {
        panic!("incomplete abort must succeed");
    };
    assert_eq!(custody_after_abort.load(), Ok(None));

    // Start fresh again with transient publisher failure to verify Signed retry.
    publisher = publisher_after_abort;
    publisher.fail_next = true;
    let Ok(Begin::Fresh(mut ceremony)) =
        SetupCeremony::begin(custody_after_abort, publisher, &mut entropy)
    else {
        panic!("expected Begin::Fresh after abort");
    };
    assert_eq!(ceremony.attest_variant(CustodyVariant::B), Ok(()));
    let right_code = {
        let Ok(shown) = ceremony.show_codes(&mut entropy) else {
            panic!("show_codes");
        };
        shown.codes.code(shown.challenge).canonical().to_owned()
    };
    assert_eq!(ceremony.prove_transcription(&right_code), Ok(()));

    let day = AdvisoryDay::containing(1_735_344_000);
    let first_attempt = ceremony.publish(day);
    assert!(matches!(first_attempt, Err(CeremonyError::Publish(_))));
    assert_eq!(ceremony.stage(), CeremonyStage::Signed);
    assert_eq!(ceremony.created(), None);

    // Retry succeeds using the already-signed artefacts.
    let Ok(published_id) = ceremony.publish(day) else {
        panic!("retry publish must succeed");
    };
    assert_eq!(published_id, held_id);
    assert_eq!(ceremony.stage(), CeremonyStage::Published);
}
