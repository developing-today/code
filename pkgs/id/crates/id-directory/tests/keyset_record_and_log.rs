#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, merge};

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn record_sign_verify_and_countersignature_rules() {
    let admin = SigningKey::from_bytes(&[1u8; 32]);
    let dev1 = SigningKey::from_bytes(&[2u8; 32]);
    let dev2 = SigningKey::from_bytes(&[3u8; 32]);

    let genesis = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&dev1),
            label: "laptop".to_owned(),
        },
        None,
    )
    .unwrap();
    genesis.verify().unwrap();

    // DeviceEnrolled requires countersignature from the enrolled device.
    let missing_cs = KeysetRecord::sign(
        &admin,
        2,
        &genesis.hash,
        KeysetEntry::DeviceEnrolled {
            device_key: pub_hex(&dev2),
            label: "phone".to_owned(),
        },
        None,
    );
    assert!(missing_cs.is_err());

    let enrolled = KeysetRecord::sign(
        &admin,
        2,
        &genesis.hash,
        KeysetEntry::DeviceEnrolled {
            device_key: pub_hex(&dev2),
            label: "phone".to_owned(),
        },
        Some(&dev2),
    )
    .unwrap();
    enrolled.verify().unwrap();
}

#[test]
fn log_insert_deduplicates_and_merge_is_commutative() {
    let admin = SigningKey::from_bytes(&[4u8; 32]);
    let dev = SigningKey::from_bytes(&[5u8; 32]);
    let genesis = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&dev),
            label: "primary".to_owned(),
        },
        None,
    )
    .unwrap();
    let bind = KeysetRecord::sign(
        &admin,
        2,
        &genesis.hash,
        KeysetEntry::IdpBindingBound {
            binding_id: "oidc:example:1".to_owned(),
        },
        None,
    )
    .unwrap();

    let mut a = Log::default();
    assert!(a.insert(genesis.clone()).unwrap());
    assert!(!a.insert(genesis.clone()).unwrap());

    let mut b = Log::default();
    assert!(b.insert(bind.clone()).unwrap());

    let ab = merge(&a, &b);
    let ba = merge(&b, &a);
    let ab_keys: Vec<_> = ab.records().map(KeysetRecord::key).collect();
    let ba_keys: Vec<_> = ba.records().map(KeysetRecord::key).collect();
    assert_eq!(ab_keys, ba_keys);
    assert_eq!(ab_keys.len(), 2);
}
