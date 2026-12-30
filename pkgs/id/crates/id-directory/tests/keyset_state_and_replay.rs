#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{
    AdminKeyState, BindingState, GuardianSet, KeysetEntry, KeysetRecord, Log, fold,
};

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn fold_tracks_devices_admin_rotation_and_idp_bindings() {
    let admin1 = SigningKey::from_bytes(&[10u8; 32]);
    let admin2 = SigningKey::from_bytes(&[11u8; 32]);
    let dev1 = SigningKey::from_bytes(&[12u8; 32]);
    let dev2 = SigningKey::from_bytes(&[13u8; 32]);

    let mut log = Log::default();
    let g = KeysetRecord::sign(
        &admin1,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&admin1),
            device_key: pub_hex(&dev1),
            label: "d1".to_owned(),
        },
        None,
    )
    .unwrap();
    let r2 = KeysetRecord::sign(
        &admin1,
        2,
        &g.hash,
        KeysetEntry::DeviceEnrolled {
            device_key: pub_hex(&dev2),
            label: "d2".to_owned(),
        },
        Some(&dev2),
    )
    .unwrap();
    let r3 = KeysetRecord::sign(
        &admin1,
        3,
        &r2.hash,
        KeysetEntry::DeviceRevoked {
            device_key: pub_hex(&dev1),
            reason: "lost".to_owned(),
        },
        None,
    )
    .unwrap();
    let r4 = KeysetRecord::sign(
        &admin1,
        4,
        &r3.hash,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: pub_hex(&admin2),
        },
        Some(&admin2),
    )
    .unwrap();
    let r5 = KeysetRecord::sign(
        &admin2,
        5,
        &r4.hash,
        KeysetEntry::IdpBindingBound {
            binding_id: "idp:sub-1".to_owned(),
        },
        None,
    )
    .unwrap();

    for rec in [&g, &r2, &r3, &r4, &r5] {
        log.insert(rec.clone()).unwrap();
    }

    let state = fold(&log, &g.hash).unwrap();
    assert!(!state.is_device(&pub_hex(&dev1)));
    assert!(state.is_device(&pub_hex(&dev2)));
    assert_eq!(state.active_device_keys().len(), 1);
    assert!(!state.is_admin(&pub_hex(&admin1)));
    assert!(state.is_admin(&pub_hex(&admin2)));
    assert_eq!(
        state.admin_keys.get(&pub_hex(&admin1)),
        Some(&AdminKeyState::Rotated)
    );
    assert_eq!(
        state.idp_bindings.get("idp:sub-1"),
        Some(&BindingState::Bound)
    );
    assert_eq!(state.state_hash().unwrap().len(), 64);
}

#[test]
fn guardian_set_widens_to_detects_new_members_or_raised_threshold() {
    // Current contract (keyset::GuardianSet::widens_to, Decision 6): a
    // change widens only if it keeps every current guardian and does not
    // lower the threshold. Lowering the threshold or removing a guardian
    // is a narrowing change that waits out the recovery delay.
    let base = GuardianSet {
        guardians: vec!["a".repeat(64), "b".repeat(64)],
        threshold: 2,
    };
    let lower_thresh = GuardianSet {
        guardians: vec!["a".repeat(64), "b".repeat(64)],
        threshold: 1,
    };
    let added = GuardianSet {
        guardians: vec!["a".repeat(64), "b".repeat(64), "c".repeat(64)],
        threshold: 2,
    };
    let raised = GuardianSet {
        guardians: vec!["a".repeat(64), "b".repeat(64)],
        threshold: 3,
    };
    let removed = GuardianSet {
        guardians: vec!["a".repeat(64)],
        threshold: 2,
    };

    assert!(!base.widens_to(&lower_thresh));
    assert!(base.widens_to(&added));
    assert!(base.widens_to(&raised));
    assert!(!base.widens_to(&removed));
}
