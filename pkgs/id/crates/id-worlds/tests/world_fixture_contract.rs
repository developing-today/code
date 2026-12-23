#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureEvent, FixtureHeader, RecordSnapshot, check_module, decode, encode,
    first_divergence,
};
use serde_json::json;

#[test]
fn fixture_encode_decode_round_trip_and_module_hash_check() {
    assert_eq!(FIXTURE_VERSION, 1);

    let wasm = b"sample-wasm-bytes";
    let hash = blake3::hash(wasm).to_hex().to_string();
    let header = FixtureHeader {
        world_id: "lobby".to_owned(),
        module_hash: Some(hash),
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
            bytes: vec![1, 2, 3],
        },
    ];

    assert!(check_module(&header, wasm).is_ok());
    assert!(check_module(&header, b"different-wasm").is_err());

    let encoded = encode(&header, &events);
    let decoded = decode(&encoded).unwrap();
    assert_eq!(decoded.header, header);
    assert_eq!(decoded.events, events);
}

#[test]
fn first_divergence_detects_first_differing_sorted_key() {
    let snap_a = RecordSnapshot {
        sequence: 1,
        records: BTreeMap::from([
            ("a".to_owned(), json!(1)),
            ("b".to_owned(), json!("ok")),
        ]),
    };
    let snap_b = RecordSnapshot {
        sequence: 1,
        records: BTreeMap::from([
            ("a".to_owned(), json!(1)),
            ("b".to_owned(), json!("changed")),
        ]),
    };
    assert!(first_divergence(&[snap_a.clone()], &[snap_a.clone()]).is_none());
    let div = first_divergence(&[snap_a], &[snap_b]).unwrap();
    assert_eq!(div.sequence, 1);
    assert_eq!(div.key, "b");
    assert_eq!(div.first, Some(json!("ok")));
    assert_eq!(div.second, Some(json!("changed")));
}
