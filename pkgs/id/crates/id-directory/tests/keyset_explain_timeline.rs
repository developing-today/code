#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log};
use id_directory::keyset_explain::{ROLE_LEVEL_NOTE, Role, explain};

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn explain_reports_actors_timeline_and_key_permissions() {
    let admin = SigningKey::from_bytes(&[40u8; 32]);
    let dev = SigningKey::from_bytes(&[41u8; 32]);
    let stranger = SigningKey::from_bytes(&[42u8; 32]);

    let mut log = Log::default();
    let g = KeysetRecord::sign(
        &admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin),
            device_key: pub_hex(&dev),
            label: "desk".to_owned(),
        },
        None,
    )
    .unwrap();
    log.insert(g.clone()).unwrap();

    let exp = explain(&log, &g.hash).unwrap();
    assert_eq!(exp.head_hash, g.hash);
    assert_eq!(exp.timeline.len(), 1);

    let admin_perms = exp.permissions_for(&pub_hex(&admin));
    assert!(admin_perms.may_administer);
    assert!(!admin_perms.may_act_as_device);
    assert!(admin_perms.roles.contains(&Role::Admin));
    assert_eq!(admin_perms.scope_note, ROLE_LEVEL_NOTE);

    let dev_perms = exp.permissions_for(&pub_hex(&dev));
    assert!(!dev_perms.may_administer);
    assert!(dev_perms.may_act_as_device);
    assert!(dev_perms.roles.contains(&Role::Device));

    let none_perms = exp.permissions_for(&pub_hex(&stranger));
    assert!(none_perms.roles.is_empty());
    assert!(!none_perms.may_administer);
    assert!(!none_perms.may_act_as_device);
}
