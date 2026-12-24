#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log};
use id_directory::keyset_explain::{ROLE_LEVEL_NOTE, Role, explain};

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
fn explain_reports_admin_and_device_roles_from_genesis() {
    let admin = key(30);
    let admin_hex = hex_pub(&admin);
    let genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: admin_hex.clone(),
            device_key: admin_hex.clone(),
            label: "workstation".to_owned(),
        },
        None,
    )
    .unwrap();

    let mut log = Log::default();
    log.insert(genesis.clone()).unwrap();

    let exp = explain(&log, &genesis.hash).expect("explain succeeds");
    assert_eq!(exp.identity_id, admin_hex);
    assert_eq!(exp.timeline.len(), 1);

    let perms = exp.permissions_for(&admin_hex);
    assert!(perms.may_administer);
    assert!(perms.may_act_as_device);
    assert!(!perms.may_approve_recovery);
    assert_eq!(perms.scope_note, ROLE_LEVEL_NOTE);
    assert!(perms.roles.contains(&Role::Admin));
    assert!(perms.roles.contains(&Role::Device));
}

#[test]
fn explain_tracks_enrolled_device_and_unknown_key_permissions() {
    let admin = key(31);
    let laptop = key(32);
    let stranger = key(33);

    let genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_pub(&admin),
            device_key: hex_pub(&admin),
            label: "main".to_owned(),
        },
        None,
    )
    .unwrap();
    let enrol = KeysetRecord::sign(
        &admin,
        1,
        &genesis.hash,
        KeysetEntry::DeviceEnrolled {
            device_key: hex_pub(&laptop),
            label: "laptop".to_owned(),
        },
        Some(&laptop),
    )
    .unwrap();

    let mut log = Log::default();
    log.insert(genesis.clone()).unwrap();
    log.insert(enrol).unwrap();

    let exp = explain(&log, &genesis.hash).expect("explain succeeds");
    assert_eq!(exp.timeline.len(), 2);

    let laptop_perms = exp.permissions_for(&hex_pub(&laptop));
    assert!(!laptop_perms.may_administer);
    assert!(laptop_perms.may_act_as_device);

    let stranger_perms = exp.permissions_for(&hex_pub(&stranger));
    assert!(stranger_perms.roles.is_empty());
    assert!(!stranger_perms.may_administer);
    assert!(!stranger_perms.may_act_as_device);
}

#[test]
fn explain_rejects_mismatched_trusted_genesis_hash() {
    let admin = key(34);
    let genesis = KeysetRecord::sign(
        &admin,
        0,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_pub(&admin),
            device_key: hex_pub(&admin),
            label: "main".to_owned(),
        },
        None,
    )
    .unwrap();

    let mut log = Log::default();
    log.insert(genesis).unwrap();

    let wrong_hash = "00".repeat(32);
    assert!(explain(&log, &wrong_hash).is_err());
}
