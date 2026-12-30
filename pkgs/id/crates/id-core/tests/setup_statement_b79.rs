#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, GenesisIndex, SECONDS_PER_DAY, SetupError,
    verify_setup,
};

#[test]
fn custody_variant_and_advisory_day_round_trip() {
    for variant in [
        CustodyVariant::A,
        CustodyVariant::B,
        CustodyVariant::C,
        CustodyVariant::DReady,
    ] {
        assert_eq!(CustodyVariant::parse(variant.as_str()).unwrap(), variant);
    }
    assert!(matches!(
        CustodyVariant::parse("Z"),
        Err(SetupError::UnknownCustodyVariant(_))
    ));

    let day = AdvisoryDay::containing(SECONDS_PER_DAY * 10 + 123);
    assert_eq!(day.unix_seconds(), SECONDS_PER_DAY * 10);
    assert_eq!(
        AdvisoryDay::from_published(day.unix_seconds()).unwrap(),
        day
    );
    assert!(matches!(
        AdvisoryDay::from_published(SECONDS_PER_DAY * 10 + 1),
        Err(SetupError::NotDayGranular(_))
    ));
}

#[test]
fn genesis_artefacts_sign_verify_and_admit_into_index() {
    let key = SigningKey::from_bytes(&[0x33u8; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::generate(&identity);
    let day = AdvisoryDay::containing(SECONDS_PER_DAY * 20_000);

    let artefacts = GenesisArtefacts::sign(&key, CustodyVariant::B, &codes, day).unwrap();
    let verified = verify_setup(&artefacts.setup, &artefacts.recovery_set).unwrap();
    assert_eq!(verified.setup_hash, artefacts.setup.setup_hash);

    let mut index = GenesisIndex::new();
    let admitted = index
        .admit(&artefacts.setup, &artefacts.recovery_set)
        .unwrap();
    assert_eq!(admitted.setup_hash, verified.setup_hash);
    assert!(index.genesis_of(&identity).is_some());
}
