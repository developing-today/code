#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::cell::RefCell;
use std::rc::Rc;

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySlot};
use id_core::setup_ceremony::{
    Begin, CeremonyEntropy, CeremonyError, CeremonyStage, CustodyError, GenesisPublisher,
    KeyCustody, PublishError, SetupCeremony,
};
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts, GenesisIndex};

const DAY: u64 = 1_796_601_600;

#[derive(Debug, Clone, Default)]
struct MemCustody {
    file: Rc<RefCell<Option<[u8; 32]>>>,
    fail_create: Rc<RefCell<bool>>,
    fail_destroy: Rc<RefCell<bool>>,
}

impl MemCustody {
    fn held(&self) -> Option<[u8; 32]> {
        self.file
            .borrow()
            .as_ref()
            .map(|seed| SigningKey::from_bytes(seed).verifying_key().to_bytes())
    }
}

impl KeyCustody for MemCustody {
    fn load(&self) -> Result<Option<SigningKey>, CustodyError> {
        Ok(self.file.borrow().as_ref().map(SigningKey::from_bytes))
    }

    fn create(&mut self, key: &SigningKey) -> Result<(), CustodyError> {
        if std::mem::take(&mut *self.fail_create.borrow_mut()) {
            return Err(CustodyError("disk full".to_owned()));
        }
        let mut file = self.file.borrow_mut();
        if file.is_some() {
            return Err(CustodyError("key file exists".to_owned()));
        }
        *file = Some(key.to_bytes());
        Ok(())
    }

    fn destroy(&mut self) -> Result<(), CustodyError> {
        if std::mem::take(&mut *self.fail_destroy.borrow_mut()) {
            return Err(CustodyError("unlink failed".to_owned()));
        }
        *self.file.borrow_mut() = None;
        Ok(())
    }
}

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

#[test]
fn out_of_order_steps_are_refused() {
    let custody = MemCustody::default();
    let publisher = MemPublisher::default();
    let mut entropy = Counter(2);

    let mut ceremony = match SetupCeremony::begin(custody, publisher, &mut entropy).unwrap() {
        Begin::Fresh(c) => *c,
        other => panic!("expected Fresh, got {other:?}"),
    };

    assert!(matches!(
        ceremony.show_codes(&mut entropy),
        Err(CeremonyError::OutOfOrder {
            step: "show_codes",
            stage: CeremonyStage::KeyHeld,
        })
    ));
    assert!(matches!(
        ceremony.prove_transcription("00000-00000-00000-00000"),
        Err(CeremonyError::OutOfOrder {
            step: "prove_transcription",
            stage: CeremonyStage::KeyHeld,
        })
    ));
    assert!(matches!(
        ceremony.publish(AdvisoryDay::from_unix_secs(DAY)),
        Err(CeremonyError::OutOfOrder {
            step: "publish",
            stage: CeremonyStage::KeyHeld,
        })
    ));

    ceremony.attest_variant(CustodyVariant::UserHeld).unwrap();
    assert!(matches!(
        ceremony.attest_variant(CustodyVariant::UserHeld),
        Err(CeremonyError::OutOfOrder {
            step: "attest_variant",
            stage: CeremonyStage::VariantAttested,
        })
    ));
    assert!(matches!(
        ceremony.publish(AdvisoryDay::from_unix_secs(DAY)),
        Err(CeremonyError::OutOfOrder {
            step: "publish",
            stage: CeremonyStage::VariantAttested,
        })
    ));
}
