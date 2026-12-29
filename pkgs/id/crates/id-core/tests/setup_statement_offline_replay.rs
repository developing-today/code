#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification tests for `id_core::setup_statement` (#20411).
//!
//! Covers canonical CBOR decoding, domain-separated Ed25519 signature verification,
//! genesis `prev: null` and generation-1 enforcement, cross-identity recovery-set
//! swap rejection, `GenesisIndex` idempotency and second-genesis equivocation
//! rejection, and advisory day-granularity / ceremony / custody-variant validation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GENESIS_RECORD_VERSION, GenesisArtefacts, GenesisIndex,
    GenesisRejection, RECOVERY_SET_VERSION, RecoverySet, SECONDS_PER_DAY, SETUP_CEREMONY,
    SETUP_STATEMENT_VERSION, SetupCheckFailure, SetupError, SetupStatement, SignedRecoverySet,
    SignedSetupStatement, verify_setup,
};

const BASE_DAY: u64 = 1_798_243_200; // 2026-12-26T00:00:00Z

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn codes_for(identity_key: &SigningKey, seed: u8) -> GeneratedRecoveryCodes {
    let identity = identity_key.verifying_key().to_bytes();
    GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13])
}

fn make_genesis(seed: u8, variant: CustodyVariant, day: u64) -> GenesisArtefacts {
    let identity_key = key(seed);
    let codes = codes_for(&identity_key, seed);
    let advisory = AdvisoryDay::from_published(day).expect("valid UTC day start");
    GenesisArtefacts::sign(&identity_key, variant, &codes, advisory)
        .expect("genesis artefacts sign cleanly")
}

#[test]
fn genesis_record_round_trip_and_strict_canonical_decode() {
    let artefacts = make_genesis(0x11, CustodyVariant::B, BASE_DAY);
    let record_bytes = artefacts.to_record_bytes().expect("encode genesis record");

    let decoded =
        GenesisArtefacts::from_record_bytes(&record_bytes).expect("decode genesis record");
    assert_eq!(decoded, artefacts);

    let verified = decoded.verify().expect("valid genesis verifies offline");
    assert_eq!(verified.identity, artefacts.setup.statement.identity);
    assert_eq!(verified.setup_hash, artefacts.setup.setup_hash);

    // Trailing bytes must be rejected by canonical CBOR decoding.
    let mut with_trailing = record_bytes.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        GenesisArtefacts::from_record_bytes(&with_trailing),
        Err(SetupError::Encoding(_))
    ));

    // Unknown critical field in genesis record must be rejected.
    let unknown_field_map = Value::Map(vec![
        (
            Value::Text("version".to_owned()),
            Value::UInt(GENESIS_RECORD_VERSION),
        ),
        (Value::Text("extra".to_owned()), Value::UInt(1)),
    ]);
    let unknown_bytes = encode_canonical(&unknown_field_map).expect("encode map");
    assert_eq!(
        GenesisArtefacts::from_record_bytes(&unknown_bytes),
        Err(SetupError::UnknownField("extra".to_owned()))
    );

    // Unsupported record version must be rejected.
    let bad_ver_map = Value::Map(vec![
        (
            Value::Text("version".to_owned()),
            Value::UInt(GENESIS_RECORD_VERSION + 1),
        ),
        (Value::Text("setup".to_owned()), Value::Bytes(vec![])),
        (
            Value::Text("setup_hash".to_owned()),
            Value::Bytes(vec![0; 32]),
        ),
        (
            Value::Text("setup_sig".to_owned()),
            Value::Bytes(vec![0; 64]),
        ),
        (Value::Text("recovery_set".to_owned()), Value::Bytes(vec![])),
        (
            Value::Text("recovery_set_sig".to_owned()),
            Value::Bytes(vec![0; 64]),
        ),
    ]);
    let bad_ver_bytes = encode_canonical(&bad_ver_map).expect("encode map");
    assert_eq!(
        GenesisArtefacts::from_record_bytes(&bad_ver_bytes),
        Err(SetupError::UnsupportedVersion(GENESIS_RECORD_VERSION + 1))
    );
}

#[test]
fn setup_hash_and_domain_separated_signature_tamper_rejected() {
    let identity_key = key(0x22);
    let rogue_key = key(0x23);
    let artefacts = make_genesis(0x22, CustodyVariant::A, BASE_DAY);

    // Mutating setup_hash fails check 1.
    let mut bad_hash = artefacts.clone();
    bad_hash.setup.setup_hash[0] ^= 0xFF;
    assert_eq!(bad_hash.verify(), Err(SetupCheckFailure::SetupHashMismatch));

    // Mutating statement without recomputing setup_hash fails check 1.
    let mut mutated_stmt = artefacts.clone();
    mutated_stmt.setup.statement.custody_variant = CustodyVariant::DReady;
    assert_eq!(
        mutated_stmt.verify(),
        Err(SetupCheckFailure::SetupHashMismatch)
    );

    // Recomputing setup_hash without re-signing fails check 2.
    let mut stale_sig = mutated_stmt;
    stale_sig.setup.setup_hash = stale_sig
        .setup
        .statement
        .setup_hash()
        .expect("compute setup hash");
    assert_eq!(
        stale_sig.verify(),
        Err(SetupCheckFailure::BadSetupSignature)
    );

    // Signing raw setup_hash without SETUP_DOMAIN prefix fails check 2.
    let mut undomained = artefacts.clone();
    undomained.setup.signature = identity_key.sign(&undomained.setup.setup_hash).to_bytes();
    assert_eq!(
        undomained.verify(),
        Err(SetupCheckFailure::BadSetupSignature)
    );

    // Attempting to sign with a rogue key is refused at sign time.
    assert_eq!(
        artefacts.setup.statement.clone().sign(&rogue_key),
        Err(SetupError::WrongKey)
    );
}

#[test]
fn non_genesis_prev_and_wrong_generation_rejected() {
    let identity_key = key(0x33);
    let artefacts = make_genesis(0x33, CustodyVariant::B, BASE_DAY);

    // Setting prev != None and re-signing fails check 3 (NotGenesis).
    let mut non_genesis_stmt = artefacts.setup.statement.clone();
    non_genesis_stmt.prev = Some([0xAA; 32]);
    let signed_non_genesis = non_genesis_stmt
        .sign(&identity_key)
        .expect("re-sign with identity key");
    assert_eq!(
        verify_setup(&signed_non_genesis, &artefacts.recovery_set),
        Err(SetupCheckFailure::NotGenesis)
    );

    // Generation-2 recovery set fails check 5 (NotFirstGeneration) even when validly signed.
    let mut gen2_set = artefacts.recovery_set.set.clone();
    gen2_set.set_generation = 2;
    let gen2_stmt = SetupStatement::genesis(CustodyVariant::B, &gen2_set, gen2_set.created_at)
        .expect("build statement")
        .sign(&identity_key)
        .expect("sign statement");
    let gen2_signed_set = gen2_set.sign(&identity_key).expect("sign gen-2 set");
    assert_eq!(
        verify_setup(&gen2_stmt, &gen2_signed_set),
        Err(SetupCheckFailure::NotFirstGeneration)
    );

    // Decoding a recovery set with set_generation == 0 fails with ZeroGeneration.
    let zero_gen_map = Value::Map(vec![
        (
            Value::Text("version".to_owned()),
            Value::UInt(RECOVERY_SET_VERSION),
        ),
        (
            Value::Text("identity".to_owned()),
            Value::Bytes(artefacts.recovery_set.set.identity.to_vec()),
        ),
        (Value::Text("set_generation".to_owned()), Value::UInt(0)),
        (
            Value::Text("slots".to_owned()),
            Value::Array(vec![Value::Bytes(vec![0; 32]); 10]),
        ),
        (Value::Text("created_at".to_owned()), Value::UInt(BASE_DAY)),
    ]);
    let zero_gen_bytes = encode_canonical(&zero_gen_map).expect("encode map");
    assert_eq!(
        RecoverySet::from_canonical_bytes(&zero_gen_bytes),
        Err(SetupError::ZeroGeneration)
    );
}

#[test]
fn recovery_set_commitment_and_cross_identity_swap_rejected() {
    let identity_key = key(0x44);
    let alice = make_genesis(0x44, CustodyVariant::B, BASE_DAY);
    let bob = make_genesis(0x45, CustodyVariant::B, BASE_DAY);

    // Cross-identity recovery set swap fails check 4 (RecoverySetMismatch).
    assert_eq!(
        verify_setup(&alice.setup, &bob.recovery_set),
        Err(SetupCheckFailure::RecoverySetMismatch)
    );

    // Corrupted recovery-set signature fails check 5 (BadRecoverySetSignature).
    let mut bad_set_sig = alice.recovery_set.clone();
    bad_set_sig.signature[0] ^= 0x01;
    assert_eq!(
        verify_setup(&alice.setup, &bad_set_sig),
        Err(SetupCheckFailure::BadRecoverySetSignature)
    );

    // Signing raw canonical CBOR of RecoverySet without RECOVERY_SET_DOMAIN fails check 5.
    let raw_cbor = alice
        .recovery_set
        .set
        .canonical_bytes()
        .expect("canonical recovery set");
    let undomained_set = SignedRecoverySet {
        set: alice.recovery_set.set.clone(),
        signature: identity_key.sign(&raw_cbor).to_bytes(),
    };
    assert_eq!(
        verify_setup(&alice.setup, &undomained_set),
        Err(SetupCheckFailure::BadRecoverySetSignature)
    );
}

#[test]
fn genesis_index_idempotent_replay_and_second_genesis_equivocation_rejected() {
    let first = make_genesis(0x55, CustodyVariant::B, BASE_DAY);
    let second_equivocating = make_genesis(0x55, CustodyVariant::C, BASE_DAY + SECONDS_PER_DAY);

    let mut index = GenesisIndex::new();
    let admitted = index
        .admit(&first.setup, &first.recovery_set)
        .expect("first genesis admitted");
    assert_eq!(
        index.genesis_of(&first.setup.statement.identity),
        Some(admitted.setup_hash)
    );

    // Re-admitting the exact same genesis is idempotent.
    let replayed = index
        .admit(&first.setup, &first.recovery_set)
        .expect("idempotent replay succeeds");
    assert_eq!(replayed, admitted);

    // Admitting a different valid genesis for the same identity is refused.
    assert_eq!(
        index.admit(
            &second_equivocating.setup,
            &second_equivocating.recovery_set
        ),
        Err(GenesisRejection::SecondGenesis {
            existing: admitted.setup_hash,
        })
    );
    assert_eq!(
        index.genesis_of(&first.setup.statement.identity),
        Some(admitted.setup_hash)
    );
}

#[test]
fn advisory_day_granularity_and_unknown_ceremony_or_custody_rejected() {
    assert!(AdvisoryDay::from_published(0).is_ok());
    assert!(AdvisoryDay::from_published(BASE_DAY).is_ok());
    assert_eq!(
        AdvisoryDay::from_published(BASE_DAY + 1),
        Err(SetupError::NotDayGranular(BASE_DAY + 1))
    );
    assert_eq!(
        CustodyVariant::parse("e-unknown"),
        Err(SetupError::UnknownCustodyVariant("e-unknown".to_owned()))
    );

    // SetupStatement with unknown ceremony fails strict canonical decode.
    let bad_ceremony = Value::Map(vec![
        (
            Value::Text("version".to_owned()),
            Value::UInt(SETUP_STATEMENT_VERSION),
        ),
        (
            Value::Text("identity".to_owned()),
            Value::Bytes(vec![0x66; 32]),
        ),
        (
            Value::Text("ceremony".to_owned()),
            Value::Text("native-setup-v2".to_owned()),
        ),
        (
            Value::Text("custody_variant".to_owned()),
            Value::Text("b".to_owned()),
        ),
        (
            Value::Text("recovery_set".to_owned()),
            Value::Bytes(vec![0x77; 32]),
        ),
        (Value::Text("prev".to_owned()), Value::Null),
        (Value::Text("created_at".to_owned()), Value::UInt(BASE_DAY)),
    ]);
    let bytes = encode_canonical(&bad_ceremony).expect("encode map");
    assert_eq!(
        SetupStatement::from_canonical_bytes(&bytes),
        Err(SetupError::UnknownCeremony("native-setup-v2".to_owned()))
    );
    assert_eq!(SETUP_CEREMONY, "native-setup-v1");

    // Ensure SignedSetupStatement with bad signature is also refused by GenesisIndex.
    let mut bad = make_genesis(0x66, CustodyVariant::B, BASE_DAY);
    bad.setup = SignedSetupStatement {
        signature: [0u8; 64],
        ..bad.setup
    };
    let mut idx = GenesisIndex::new();
    assert_eq!(
        idx.admit(&bad.setup, &bad.recovery_set),
        Err(GenesisRejection::Invalid(
            SetupCheckFailure::BadSetupSignature
        ))
    );
}
