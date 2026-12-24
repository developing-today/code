#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord};
use id_directory::recovery_flow::request;
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};
use id_directory::recovery_view::RelayView;
use tempfile::tempdir;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn relay_view_folds_head_and_computes_next_lamport() {
    let dir = tempdir().unwrap();
    let mut relay = RecoveryRelay::open(dir.path().join("rv.jsonl")).unwrap();
    let admin = SigningKey::from_bytes(&[70; 32]);
    let dev = SigningKey::from_bytes(&[71; 32]);
    let generation = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(&admin),
            device_key: hex_key(&dev),
            label: "host".to_owned(),
        },
        None,
    )
    .unwrap();
    let generation_hash = generation.hash.clone();
    relay.relay(RelayedRecord::Keyset(generation), 100).unwrap();

    let identity = hex_key(&admin);
    let view = RelayView::new(&relay, &identity).unwrap();
    let head = view.head().unwrap();
    assert_eq!(head.head_hash, generation_hash);
    assert_eq!(view.next_lamport().unwrap(), 2);
}

#[test]
fn relay_view_finds_relayed_recovery_request() {
    let dir = tempdir().unwrap();
    let mut relay = RecoveryRelay::open(dir.path().join("rv2.jsonl")).unwrap();
    let admin = SigningKey::from_bytes(&[72; 32]);
    let dev = SigningKey::from_bytes(&[73; 32]);
    let succ_admin = SigningKey::from_bytes(&[74; 32]);
    let succ_dev = SigningKey::from_bytes(&[75; 32]);
    let generation = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(&admin),
            device_key: hex_key(&dev),
            label: "host".to_owned(),
        },
        None,
    )
    .unwrap();
    relay.relay(RelayedRecord::Keyset(generation), 100).unwrap();

    let identity = hex_key(&admin);
    let head = RelayView::new(&relay, &identity).unwrap().head().unwrap();
    let req = request(&succ_admin, &hex_key(&succ_dev), &head, 200, "lost").unwrap();
    let req_hash = req.hash.clone();
    relay.relay(RelayedRecord::Annex(req), 205).unwrap();

    let view = RelayView::new(&relay, &identity).unwrap();
    assert!(view.request(&req_hash).is_some());
    assert!(view.request(&"0".repeat(64)).is_none());
}

#[test]
fn relay_view_fails_for_unknown_identity() {
    let dir = tempdir().unwrap();
    let relay = RecoveryRelay::open(dir.path().join("rv3.jsonl")).unwrap();
    assert!(RelayView::new(&relay, &"0".repeat(64)).is_err());
}
