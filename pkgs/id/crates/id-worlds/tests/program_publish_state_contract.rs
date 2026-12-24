#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, record_fact, record_key,
    state_in,
};
use id_worlds::world::Records;

#[test]
fn draft_and_published_facts_roundtrip_in_records() {
    let author = SigningKey::from_bytes(&[14; 32]);
    let bundle = export(
        b"\0asm\x01\0\0\0publish-state".to_vec(),
        ProgramSpec {
            name: "notes",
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

    let mut records = Records::new();
    assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Draft);
    assert!(fact_in(&records, &id).unwrap().is_none());

    let draft = ProgramPublishFact::draft(id.clone());
    draft.validate().unwrap();
    record_fact(&mut records, &draft).unwrap();
    assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Draft);

    let published = ProgramPublishFact::published(id.clone(), bundle.record()).unwrap();
    published.validate().unwrap();
    record_fact(&mut records, &published).unwrap();
    assert_eq!(
        state_in(&records, &id).unwrap(),
        ProgramPublishState::Published
    );
    assert_eq!(fact_in(&records, &id).unwrap(), Some(published));
}
