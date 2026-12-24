#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureEvent, FixtureHeader, INSTALL_NAME, MAX_FIXTURE_BYTES,
    NOTIFICATION_NAME, RecordSnapshot, check_module, decode, encode, first_divergence,
};
use id_worlds::world_session::module_hash;

#[test]
fn world_fixture_encodes_decodes_and_checks_module_hash() {
    assert_eq!(FIXTURE_VERSION, 1);
    assert!(MAX_FIXTURE_BYTES > 0);
    assert_eq!(INSTALL_NAME, "program_installed");
    assert_eq!(NOTIFICATION_NAME, "notification");

    let wasm = b"\0asm\x01\0\0\0";
    let header = FixtureHeader {
        world_id: "fix-world".to_owned(),
        module_hash: Some(module_hash(wasm)),
        current_sequence: 2,
        complete: true,
        records: None,
    };
    let events = vec![
        FixtureEvent::Chat {
            sequence: 1,
            participant_id: 1,
            text: "hi".to_owned(),
        },
        FixtureEvent::Input {
            sequence: 2,
            participant_id: 1,
            bytes: b"go".to_vec(),
        },
    ];
    assert_eq!(events[0].sequence(), 1);
    assert_eq!(events[1].sequence(), 2);

    let encoded = encode(&header, &events);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(decoded.header.world_id, "fix-world");
    assert_eq!(decoded.events.len(), 2);
    assert!(check_module(&decoded.header, wasm).is_ok());
    assert!(check_module(&decoded.header, b"wrong-wasm").is_err());
}

#[test]
fn first_divergence_finds_first_differing_record_key() {
    let mut a = BTreeMap::new();
    a.insert("score".to_owned(), serde_json::json!(1));
    let mut b = BTreeMap::new();
    b.insert("score".to_owned(), serde_json::json!(2));

    let s1 = vec![RecordSnapshot {
        sequence: 1,
        records: a.clone(),
    }];
    let s2 = vec![RecordSnapshot {
        sequence: 1,
        records: b,
    }];
    assert!(first_divergence(&s1, &s1).is_none());
    let div = first_divergence(&s1, &s2).unwrap();
    assert_eq!(div.sequence, 1);
    assert_eq!(div.key, "score");
}
