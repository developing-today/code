#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery_flow::request;
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};
use tempfile::tempdir;

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn relay_persists_records_and_preserves_first_seen() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("relay.jsonl");

    let admin = SigningKey::from_bytes(&[75u8; 32]);
    let succ_admin = SigningKey::from_bytes(&[76u8; 32]);
    let succ_dev = SigningKey::from_bytes(&[77u8; 32]);

    let genesis = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&admin),
            label: "a".to_owned(),
        },
        None,
    )
    .unwrap();
    let mut log = Log::default();
    log.insert(genesis.clone()).unwrap();
    let head = fold(&log, &genesis.hash).unwrap();
    let req = request(&succ_admin, &pub_hex(&succ_dev), &head, 1_000, "lost").unwrap();

    let mut relay = RecoveryRelay::open(&path).unwrap();
    let r1 = relay
        .relay(RelayedRecord::Keyset(genesis.clone()), 100)
        .unwrap();
    assert!(r1.new);
    assert_eq!(r1.first_seen, 100);

    // Re-relaying at a later timestamp preserves original first_seen.
    let r1_dup = relay
        .relay(RelayedRecord::Keyset(genesis.clone()), 999)
        .unwrap();
    assert!(!r1_dup.new);
    assert_eq!(r1_dup.first_seen, 100);

    let r2 = relay.relay(RelayedRecord::Annex(req.clone()), 200).unwrap();
    assert!(r2.new);
    // Current contract (recovery_relay::RelayedRecord::floor / relay): a
    // request is never attested before its own created_at (1_000 here), so
    // relaying at 200 attests 1_000, not 200.
    assert_eq!(relay.first_seen(&req.hash), Some(1_000));

    let reopened = RecoveryRelay::open(&path).unwrap();
    assert_eq!(reopened.first_seen(&genesis.hash), Some(100));
    // annex() is keyed by identity id (the genesis admin key), not hash.
    assert_eq!(reopened.annex(&pub_hex(&admin)).len(), 1);
    assert!(reopened.annex_record(&req.hash).is_some());
    assert_eq!(reopened.keyset_first_seen().get(&genesis.hash), Some(&100));
    assert_eq!(reopened.keyset_records().count(), 1);
}
