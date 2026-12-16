#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log};
use id_directory::keyset_explain::{ROLE_LEVEL_NOTE, Role, explain};

#[test]
fn explain_reports_admin_and_device_roles_for_genesis_key() {
    let key = SigningKey::from_bytes(&[41u8; 32]);
    let pub_hex = hex_encode(&key.verifying_key().to_bytes());
    let genesis = KeysetRecord::sign(
        &key,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex.clone(),
            device_key: pub_hex.clone(),
            label: "primary".to_owned(),
        },
        None,
    )
    .expect("sign genesis");

    let mut log = Log::default();
    log.insert(genesis.clone()).expect("insert genesis");

    let explanation = explain(&log, &genesis.hash).expect("explain genesis chain");
    assert_eq!(explanation.identity_id, pub_hex);
    assert_eq!(explanation.head_hash, genesis.hash);
    assert_eq!(explanation.timeline.len(), 1);

    let perms = explanation.permissions_for(&pub_hex);
    assert!(perms.may_administer);
    assert!(perms.may_act_as_device);
    assert!(!perms.may_approve_recovery);
    assert_eq!(perms.scope_note, ROLE_LEVEL_NOTE);
    assert!(perms.roles.contains(&Role::Admin));
    assert!(perms.roles.contains(&Role::Device));
}

#[test]
fn explain_permissions_for_unknown_key_are_all_false() {
    let key = SigningKey::from_bytes(&[42u8; 32]);
    let pub_hex = hex_encode(&key.verifying_key().to_bytes());
    let genesis = KeysetRecord::sign(
        &key,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex.clone(),
            device_key: pub_hex,
            label: "workstation".to_owned(),
        },
        None,
    )
    .expect("sign genesis");

    let mut log = Log::default();
    log.insert(genesis.clone()).expect("insert genesis");
    let explanation = explain(&log, &genesis.hash).expect("explain");

    let perms = explanation.permissions_for(&"0".repeat(64));
    assert!(!perms.may_administer);
    assert!(!perms.may_act_as_device);
    assert!(!perms.may_approve_recovery);
    assert!(perms.roles.is_empty());
}

#[test]
fn explain_refuses_mismatched_trusted_genesis_hash() {
    let key = SigningKey::from_bytes(&[43u8; 32]);
    let pub_hex = hex_encode(&key.verifying_key().to_bytes());
    let genesis = KeysetRecord::sign(
        &key,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex.clone(),
            device_key: pub_hex,
            label: "tablet".to_owned(),
        },
        None,
    )
    .expect("sign genesis");

    let mut log = Log::default();
    log.insert(genesis).expect("insert genesis");
    assert!(explain(&log, &"f".repeat(64)).is_err());
}
