#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log};
use id_directory::keyset_explain::{ROLE_LEVEL_NOTE, Role, explain};

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn genesis_log(admin: &SigningKey, device: &SigningKey) -> (Log, String) {
    let rec = KeysetRecord::sign(
        admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(admin),
            device_key: hex_key(device),
            label: "laptop".to_owned(),
        },
        None,
    )
    .unwrap();
    let hash = rec.hash.clone();
    let mut log = Log::default();
    log.insert(rec).unwrap();
    (log, hash)
}

#[test]
fn explain_reports_admin_and_device_actors_and_timeline() {
    let admin = SigningKey::from_bytes(&[1; 32]);
    let device = SigningKey::from_bytes(&[2; 32]);
    let (log, genesis) = genesis_log(&admin, &device);

    let exp = explain(&log, &genesis).unwrap();
    assert_eq!(exp.head_hash, genesis);
    assert_eq!(exp.timeline.len(), 1);
    assert!(exp.actors.iter().any(|a| a.role == Role::Admin));
    assert!(exp.actors.iter().any(|a| a.role == Role::Device));
}

#[test]
fn permissions_for_distinguishes_admin_device_and_stranger() {
    let admin = SigningKey::from_bytes(&[3; 32]);
    let device = SigningKey::from_bytes(&[4; 32]);
    let stranger = SigningKey::from_bytes(&[5; 32]);
    let (log, genesis) = genesis_log(&admin, &device);

    let exp = explain(&log, &genesis).unwrap();
    let admin_p = exp.permissions_for(&hex_key(&admin));
    assert!(admin_p.may_administer);
    assert_eq!(admin_p.scope_note, ROLE_LEVEL_NOTE);

    let dev_p = exp.permissions_for(&hex_key(&device));
    assert!(dev_p.may_act_as_device);
    assert!(!dev_p.may_administer);

    let str_p = exp.permissions_for(&hex_key(&stranger));
    assert!(str_p.roles.is_empty());
    assert!(!str_p.may_administer);
    assert!(!str_p.may_act_as_device);
}

#[test]
fn explain_fails_when_trusted_genesis_hash_is_absent() {
    let admin = SigningKey::from_bytes(&[6; 32]);
    let device = SigningKey::from_bytes(&[7; 32]);
    let (log, _) = genesis_log(&admin, &device);
    assert!(explain(&log, &"0".repeat(64)).is_err());
}
