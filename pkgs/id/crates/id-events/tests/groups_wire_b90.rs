#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::{Key, Role, wire};
use p2panda_core::Hash;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireEnvelope {
    #[serde(with = "wire::key")]
    k: Key,
    #[serde(with = "wire::opt_key")]
    ok: Option<Key>,
    #[serde(with = "wire::hash")]
    h: Hash,
    #[serde(with = "wire::opt_hash")]
    oh: Option<Hash>,
    #[serde(with = "wire::hashes")]
    hs: Vec<Hash>,
    #[serde(with = "wire::members")]
    ms: Vec<(Key, Role)>,
}

#[test]
fn wire_helpers_roundtrip_populated_values() {
    let env = WireEnvelope {
        k: [0xAB; 32],
        ok: Some([0xCD; 32]),
        h: Hash::digest(b"h1"),
        oh: Some(Hash::digest(b"h2")),
        hs: vec![Hash::digest(b"h3"), Hash::digest(b"h4")],
        ms: vec![([0x01; 32], Role::Admin), ([0x02; 32], Role::Read)],
    };

    let json = serde_json::to_string(&env).unwrap();
    let decoded: WireEnvelope = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, env);
}

#[test]
fn wire_helpers_roundtrip_empty_and_none_fields() {
    let env = WireEnvelope {
        k: [0x00; 32],
        ok: None,
        h: Hash::digest(b"zero"),
        oh: None,
        hs: Vec::new(),
        ms: Vec::new(),
    };

    let json = serde_json::to_string(&env).unwrap();
    let decoded: WireEnvelope = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, env);
}

#[test]
fn wire_key_rejects_short_or_non_hex_strings() {
    let bad = format!(
        r#"{{"k":"zz","ok":null,"h":"{}","oh":null,"hs":[],"ms":[]}}"#,
        Hash::digest(b"x").to_hex()
    );
    assert!(serde_json::from_str::<WireEnvelope>(&bad).is_err());
}
