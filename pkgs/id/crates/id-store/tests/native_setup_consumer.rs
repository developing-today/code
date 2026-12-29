//! A shared-crate consumer of the native setup API (#20411): the
//! public exports a host or firmware client needs, used together with
//! nothing copied from either crate. Each "process" below builds a new
//! custody and publisher over the same paths, as a restarted client
//! would. Oracles: #5884 §7 invariants 1–4 and §8's five checks, and
//! #5888 §3.3 (public objects hold commitments, never codes).
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::path::Path;

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySlot};
use id_core::setup_ceremony::{
    Begin, CeremonyEntropy, CeremonyStage, GenesisPublisher, KeyCustody, SetupCeremony,
};
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_custody::FileKeyCustody;
use id_store::setup_journal::DirGenesisPublisher;

const KEY_SEED: [u8; 32] = [9; 32];
const DAY: u64 = 1_796_601_600;

/// Host fixture entropy: the target supplies its own RNG here.
struct Fixed;

impl CeremonyEntropy for Fixed {
    fn key_seed(&mut self) -> [u8; 32] {
        KEY_SEED
    }
    fn code_seed(&mut self, slot: RecoverySlot) -> [u8; RECOVERY_SEED_LEN] {
        [0x40 | slot.index(); RECOVERY_SEED_LEN]
    }
    fn challenge_index(&mut self) -> usize {
        3
    }
}

fn identity() -> [u8; 32] {
    SigningKey::from_bytes(&KEY_SEED).verifying_key().to_bytes()
}

fn custody(dir: &Path) -> FileKeyCustody {
    FileKeyCustody::new(dir.join("native.key"))
}

fn publisher(dir: &Path) -> DirGenesisPublisher {
    DirGenesisPublisher::new(dir.join("journal"))
}

/// Run a fresh or resumed ceremony up to, but not including, publish.
/// Returns the ceremony and every printed code, as a client would show.
fn through_transcription(
    mut ceremony: SetupCeremony<FileKeyCustody, DirGenesisPublisher>,
) -> (
    SetupCeremony<FileKeyCustody, DirGenesisPublisher>,
    Vec<String>,
) {
    ceremony.attest_variant(CustodyVariant::C).unwrap();
    let (printed, typed) = {
        let shown = ceremony.show_codes(&mut Fixed).unwrap();
        let printed: Vec<String> = RecoverySlot::all()
            .map(|slot| shown.codes.code(slot).printed().as_str().to_owned())
            .collect();
        let typed = shown
            .codes
            .code(shown.challenge)
            .printed()
            .as_str()
            .to_owned();
        (printed, typed)
    };
    ceremony.prove_transcription(&typed).unwrap();
    assert_eq!(ceremony.stage(), CeremonyStage::TranscriptionProven);
    (ceremony, printed)
}

#[test]
fn an_interrupted_setup_resumes_with_the_same_key_and_publishes_a_verifiable_genesis() {
    let dir = tempfile::tempdir().unwrap();

    // Process 1: generates and stores the key, then stops before
    // publication (a crash, power loss, a closed terminal).
    let Begin::Fresh(ceremony) =
        SetupCeremony::begin(custody(dir.path()), publisher(dir.path()), &mut Fixed).unwrap()
    else {
        panic!("an empty custody begins fresh");
    };
    let (ceremony, _) = through_transcription(*ceremony);
    assert_eq!(
        ceremony.created(),
        None,
        "nothing is created before publication (§7 inv. 1)"
    );
    drop(ceremony);
    assert!(
        publisher(dir.path())
            .published(&identity())
            .unwrap()
            .is_none()
    );

    // Process 2: the held key with no genesis is an incomplete setup,
    // and resuming keeps the same key (§7 inv. 3).
    let Begin::Incomplete(incomplete) =
        SetupCeremony::begin(custody(dir.path()), publisher(dir.path()), &mut Fixed).unwrap()
    else {
        panic!("a held key without a genesis is incomplete");
    };
    assert_eq!(incomplete.identity(), identity());
    let (mut ceremony, printed) = through_transcription(incomplete.resume());
    let created = ceremony.publish(AdvisoryDay::containing(DAY + 60)).unwrap();
    assert_eq!(created, identity());
    assert_eq!(ceremony.created(), Some(identity()));

    // An independent verifier reads only the published bytes (§8).
    let record = std::fs::read(publisher(dir.path()).record_path(&identity())).unwrap();
    let artefacts = GenesisArtefacts::from_record_bytes(&record).unwrap();
    let verified = artefacts.verify().unwrap();
    assert_eq!(verified.identity, identity());
    assert_eq!(artefacts.setup.statement.custody_variant, CustodyVariant::C);
    assert_eq!(artefacts.setup.statement.prev, None);
    assert_eq!(
        artefacts.setup.statement.created_at,
        AdvisoryDay::containing(DAY)
    );
    for code in &printed {
        let canonical: String = code.chars().filter(|c| *c != '-').collect();
        assert!(
            !record
                .windows(canonical.len())
                .any(|w| w == canonical.as_bytes()),
            "the public record holds commitments, never codes (#5888 §3.3)"
        );
    }
    let key = std::fs::read(dir.path().join("native.key")).unwrap();
    assert!(
        !record.windows(key.len()).any(|w| w == key.as_slice()),
        "the public record never holds the secret key"
    );

    // Process 3: the published identity is already created and the
    // key stays in custody (§7 inv. 4: published is never rolled back).
    match SetupCeremony::begin(custody(dir.path()), publisher(dir.path()), &mut Fixed).unwrap() {
        Begin::AlreadyCreated { identity: id } => assert_eq!(id, identity()),
        other => panic!("expected AlreadyCreated, got {other:?}"),
    }
    assert!(custody(dir.path()).load().unwrap().is_some());
}

#[test]
fn abort_before_publication_destroys_the_key_and_publishes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let Begin::Fresh(ceremony) =
        SetupCeremony::begin(custody(dir.path()), publisher(dir.path()), &mut Fixed).unwrap()
    else {
        panic!("an empty custody begins fresh");
    };
    let (ceremony, _) = through_transcription(*ceremony);
    let (custody_back, publisher_back) = ceremony.abort().unwrap();
    assert!(
        custody_back.load().unwrap().is_none(),
        "§7 inv. 2: abort destroys the key"
    );
    assert!(publisher_back.published(&identity()).unwrap().is_none());
    assert!(!dir.path().join("native.key").exists());
    assert!(matches!(
        SetupCeremony::begin(custody(dir.path()), publisher(dir.path()), &mut Fixed).unwrap(),
        Begin::Fresh(_)
    ));
}
