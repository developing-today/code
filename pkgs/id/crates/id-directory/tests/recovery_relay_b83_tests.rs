#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord};
use id_directory::recovery::{AnnexEntry, AnnexRecord};
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};
use tempfile::tempdir;

#[test]
fn recovery_relay_records_first_seen_and_deduplicates_replays() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("relay.jsonl");
    let mut relay = RecoveryRelay::open(&path).expect("open empty relay");

    let key = SigningKey::from_bytes(&[81u8; 32]);
    let pub_hex = hex_encode(&key.verifying_key().to_bytes());
    let genesis = KeysetRecord::sign(
        &key,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex.clone(),
            device_key: pub_hex,
            label: "relay-host".to_owned(),
        },
        None,
    )
    .expect("sign genesis");
    let hash = genesis.hash.clone();

    let first = relay
        .relay(RelayedRecord::Keyset(genesis.clone()), 1_000)
        .expect("first relay");
    assert!(first.new);
    assert_eq!(first.first_seen, 1_000);

    let second = relay
        .relay(RelayedRecord::Keyset(genesis), 5_000)
        .expect("duplicate relay");
    assert!(!second.new);
    assert_eq!(second.first_seen, 1_000);
    assert_eq!(relay.first_seen(&hash), Some(1_000));
}

#[test]
fn recovery_relay_persists_annex_records_across_reopen() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("relay_annex.jsonl");
    let id_key = SigningKey::from_bytes(&[82u8; 32]);
    let succ_key = SigningKey::from_bytes(&[83u8; 32]);
    let identity_id = hex_encode(&id_key.verifying_key().to_bytes());
    let succ_hex = hex_encode(&succ_key.verifying_key().to_bytes());

    let annex = AnnexRecord::sign(
        &succ_key,
        // prev_hash must be the pinned keyset head (see recovery_b83_tests).
        "c".repeat(64),
        AnnexEntry::RecoveryRequest {
            identity_id: identity_id.clone(),
            keyset_head_hash: "c".repeat(64),
            successor_admin_key: succ_hex.clone(),
            successor_device_key: succ_hex,
            created_at: 3_000,
            reason: "recovery test".to_owned(),
        },
    )
    .expect("sign annex");
    let annex_hash = annex.hash.clone();

    {
        let mut relay = RecoveryRelay::open(&path).expect("open relay");
        let res = relay
            .relay(RelayedRecord::Annex(annex), 3_010)
            .expect("relay annex");
        assert!(res.new);
    }

    let reopened = RecoveryRelay::open(&path).expect("reopen relay");
    assert_eq!(reopened.first_seen(&annex_hash), Some(3_010));
    assert!(reopened.annex_record(&annex_hash).is_some());
    assert_eq!(reopened.annex(&identity_id).len(), 1);
}

#[test]
fn relayed_record_hash_and_verify_delegate_cleanly() {
    let key = SigningKey::from_bytes(&[84u8; 32]);
    let pub_hex = hex_encode(&key.verifying_key().to_bytes());
    let rec = KeysetRecord::sign(
        &key,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex.clone(),
            device_key: pub_hex,
            label: "node".to_owned(),
        },
        None,
    )
    .expect("sign");
    let expected_hash = rec.hash.clone();
    let wrapped = RelayedRecord::Keyset(rec);
    assert_eq!(wrapped.hash(), expected_hash);
    assert!(wrapped.verify().is_ok());
}
