#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{RecoveryEvidence, Seen};
use id_directory::recovery_flow::{Progress, approve, cancel, progress, request};

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn head_with_guardian(
    admin: &SigningKey,
    device: &SigningKey,
    guardian_id: &str,
) -> id_directory::keyset::KeysetState {
    let generation = KeysetRecord::sign(
        admin,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: hex_key(admin),
            device_key: hex_key(device),
            label: "main".to_owned(),
        },
        None,
    )
    .unwrap();
    let generation_hash = generation.hash.clone();
    let guard_rec = KeysetRecord::sign(
        admin,
        2,
        generation_hash.clone(),
        KeysetEntry::GuardianSetUpdated {
            guardians: vec![guardian_id.to_owned()],
            threshold: 1,
        },
        None,
    )
    .unwrap();
    let mut log = Log::default();
    log.insert(generation).unwrap();
    log.insert(guard_rec).unwrap();
    fold(&log, &generation_hash).unwrap()
}

#[test]
fn request_and_approve_produce_verifiable_annex_records() {
    let admin = SigningKey::from_bytes(&[40; 32]);
    let device = SigningKey::from_bytes(&[41; 32]);
    let guardian = SigningKey::from_bytes(&[42; 32]);
    let succ_admin = SigningKey::from_bytes(&[43; 32]);
    let succ_dev = SigningKey::from_bytes(&[44; 32]);

    let head = head_with_guardian(&admin, &device, &hex_key(&guardian));
    let req = request(&succ_admin, &hex_key(&succ_dev), &head, 1_000, "lost").unwrap();
    assert!(req.verify().is_ok());
    assert_eq!(req.request_id(), Some(req.hash.as_str()));

    let app = approve(&guardian, &hex_key(&guardian), &req, 1_010).unwrap();
    assert!(app.verify().is_ok());
    assert_eq!(app.request_id(), None);
    assert!(matches!(
        &app.entry,
        id_directory::recovery::AnnexEntry::RecoveryApproval { request_id, .. }
            if request_id == &req.hash
    ));
}

#[test]
fn progress_reports_waiting_before_approvals_or_delay() {
    let admin = SigningKey::from_bytes(&[45; 32]);
    let device = SigningKey::from_bytes(&[46; 32]);
    let guardian = SigningKey::from_bytes(&[47; 32]);
    let succ_admin = SigningKey::from_bytes(&[48; 32]);
    let succ_dev = SigningKey::from_bytes(&[49; 32]);

    let head = head_with_guardian(&admin, &device, &hex_key(&guardian));
    let req = request(&succ_admin, &hex_key(&succ_dev), &head, 1_000, "lost").unwrap();
    let annex = vec![Seen {
        record: &req,
        first_seen: 1_000,
    }];
    let gfolds = BTreeMap::new();
    let kfs = BTreeMap::new();
    let ev = RecoveryEvidence {
        annex: &annex,
        guardian_folds: &gfolds,
        keyset_first_seen: &kfs,
    };
    let p = progress(&ev, &head, &req.hash, 1_050).unwrap();
    assert!(matches!(
        p,
        Progress::Waiting {
            approvals: 0,
            threshold: 1,
            ..
        }
    ));
}

#[test]
fn progress_reports_cancelled_when_surviving_key_cancels() {
    let admin = SigningKey::from_bytes(&[50; 32]);
    let device = SigningKey::from_bytes(&[51; 32]);
    let guardian = SigningKey::from_bytes(&[52; 32]);
    let succ_admin = SigningKey::from_bytes(&[53; 32]);
    let succ_dev = SigningKey::from_bytes(&[54; 32]);

    let head = head_with_guardian(&admin, &device, &hex_key(&guardian));
    let req = request(&succ_admin, &hex_key(&succ_dev), &head, 1_000, "lost").unwrap();
    let can = cancel(&admin, &req).unwrap();
    let annex = vec![
        Seen {
            record: &req,
            first_seen: 1_000,
        },
        Seen {
            record: &can,
            first_seen: 1_020,
        },
    ];
    let gfolds = BTreeMap::new();
    let kfs = BTreeMap::new();
    let ev = RecoveryEvidence {
        annex: &annex,
        guardian_folds: &gfolds,
        keyset_first_seen: &kfs,
    };
    let p = progress(&ev, &head, &req.hash, 1_050).unwrap();
    assert_eq!(
        p,
        Progress::Cancelled {
            by: hex_key(&admin)
        }
    );
}
