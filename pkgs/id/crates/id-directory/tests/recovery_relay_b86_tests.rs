#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord};
use id_directory::recovery::{AnnexEntry, AnnexRecord};
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_pub(k: &SigningKey) -> String {
    k.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn relay_persists_keyset_and_annex_records_and_deduplicates_first_seen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("relay.jsonl");
    let admin = key(70);
    let successor = key(71);

    let genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_pub(&admin),
            device_key: hex_pub(&admin),
            label: "primary".to_owned(),
        },
        None,
    )
    .unwrap();
    let annex = AnnexRecord::sign(
        &successor,
        &genesis.hash,
        AnnexEntry::RecoveryRequest {
            identity_id: hex_pub(&admin),
            keyset_head_hash: genesis.hash.clone(),
            successor_admin_key: hex_pub(&successor),
            successor_device_key: hex_pub(&successor),
            created_at: 1_700_000_000,
            reason: "device lost".to_owned(),
        },
    )
    .unwrap();

    let mut relay = RecoveryRelay::open(&path).expect("open relay");
    let r1 = relay
        .relay(RelayedRecord::Keyset(genesis.clone()), 100)
        .expect("relay keyset");
    assert!(r1.new);
    assert_eq!(r1.first_seen, 100);

    // Relaying the same record later preserves original first_seen
    let r1_dup = relay
        .relay(RelayedRecord::Keyset(genesis.clone()), 250)
        .expect("duplicate relay");
    assert!(!r1_dup.new);
    assert_eq!(r1_dup.first_seen, 100);

    let r2 = relay
        .relay(RelayedRecord::Annex(annex.clone()), 200)
        .expect("relay annex");
    assert!(r2.new);
    // A request is never attested before its own created_at
    // (recovery_relay floor): created 1_700_000_000, relayed at 200.
    assert_eq!(relay.first_seen(&annex.hash), Some(1_700_000_000));
    assert_eq!(relay.annex(&hex_pub(&admin)).len(), 1);
    assert_eq!(relay.annex_record(&annex.hash), Some(&annex));
    assert_eq!(relay.keyset_records().count(), 1);
}

#[test]
fn relay_reopens_persisted_records_from_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("relay-reopen.jsonl");
    let admin = key(72);
    let genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_pub(&admin),
            device_key: hex_pub(&admin),
            label: "desk".to_owned(),
        },
        None,
    )
    .unwrap();

    {
        let mut relay = RecoveryRelay::open(&path).unwrap();
        relay
            .relay(RelayedRecord::Keyset(genesis.clone()), 500)
            .unwrap();
    }

    let reopened = RecoveryRelay::open(&path).expect("reopen relay");
    assert_eq!(reopened.first_seen(&genesis.hash), Some(500));
    assert_eq!(reopened.keyset_records().count(), 1);
}

#[test]
fn relayed_record_verify_rejects_tampered_payload() {
    let admin = key(73);
    let mut genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_pub(&admin),
            device_key: hex_pub(&admin),
            label: "desk".to_owned(),
        },
        None,
    )
    .unwrap();
    genesis.lamport = 99;
    let rec = RelayedRecord::Keyset(genesis);
    assert!(!rec.hash().is_empty());
    assert!(rec.verify().is_err());
}
