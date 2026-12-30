#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;

#[test]
fn transitions_program_state_from_draft_to_published_in_records() {
    let author = SigningKey::from_bytes(&[26_u8; 32]);
    let bundle = export(
        b"\0asm\x01\0\0\0 state-test".to_vec(),
        ProgramSpec {
            name: "stateful",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .unwrap();
    let id = bundle.identity();
    assert!(record_key(&id).starts_with(RECORD_KEY_PREFIX));

    let mut records = Records::default();
    assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Draft);

    let draft_fact = ProgramPublishFact::draft(id.clone());
    draft_fact.validate().unwrap();
    record_fact(&mut records, &draft_fact).unwrap();
    assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Draft);

    let pub_fact = ProgramPublishFact::published(id.clone(), bundle.record()).unwrap();
    pub_fact.validate().unwrap();
    let val = serde_json::to_value(&pub_fact).unwrap();
    assert_eq!(
        parse_fact(&val).unwrap().state,
        ProgramPublishState::Published
    );

    record_fact(&mut records, &pub_fact).unwrap();
    assert_eq!(
        state_in(&records, &id).unwrap(),
        ProgramPublishState::Published
    );
    assert!(
        fact_in(&records, &id)
            .unwrap()
            .unwrap()
            .publication
            .is_some()
    );
}
