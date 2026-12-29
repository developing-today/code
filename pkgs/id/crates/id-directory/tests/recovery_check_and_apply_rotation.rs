//! ABI boundary note (Refs #20792, #20785):
//! Host-side Rust integration tests for `id_directory::recovery`
//! (`check_rotation`, `apply_rotation`, `RotationCheck`, `Seen`) and
//! `id_directory::recovery_flow`. Exposes no `extern "C"` FFI symbols or
//! Wasm32 guest ABI shims; operates strictly above the Roc guest/host
//! boundary documented in `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{
    RECOVERY_DELAY_SECONDS, RotationCheck, Seen, apply_rotation, check_rotation,
};
use id_directory::recovery_flow::{approve, cancel, request, rotate};

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

fn make_identity(seed: u8) -> (SigningKey, String, id_directory::keyset::KeysetState, Log) {
    let k = SigningKey::from_bytes(&[seed; 32]);
    let g = KeysetRecord::sign(
        &k,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&k),
            device_key: pub_hex(&k),
            label: "init".to_owned(),
        },
        None,
    )
    .unwrap();
    let mut log = Log::default();
    log.insert(g.clone()).unwrap();
    let st = fold(&log, &g.hash).unwrap();
    (k, g.hash, st, log)
}

#[test]
fn check_rotation_enforces_delay_cancellation_and_applies_successor() {
    let (g1_key, _, g1_state, _) = make_identity(61);
    let (g2_key, _, g2_state, _) = make_identity(62);
    // Guardians are identity ids (genesis admin keys), not genesis hashes —
    // same fix as recovery_flow_lifecycle.
    let g1_id = pub_hex(&g1_key);
    let g2_id = pub_hex(&g2_key);
    let mut guardians = vec![g1_id.clone(), g2_id.clone()];
    guardians.sort();

    let (alice_key, alice_gen, _, mut alice_log) = make_identity(60);
    let set_g = KeysetRecord::sign(
        &alice_key,
        2,
        &alice_gen,
        KeysetEntry::GuardianSetUpdated {
            guardians,
            threshold: 2,
        },
        None,
    )
    .unwrap();
    alice_log.insert(set_g).unwrap();
    let head = fold(&alice_log, &alice_gen).unwrap();

    let succ_admin = SigningKey::from_bytes(&[63u8; 32]);
    let succ_dev = SigningKey::from_bytes(&[64u8; 32]);
    let req = request(&succ_admin, &pub_hex(&succ_dev), &head, 1_000, "lost").unwrap();
    let a1 = approve(&g1_key, &g1_id, &req, 1_100).unwrap();
    let a2 = approve(&g2_key, &g2_id, &req, 1_200).unwrap();
    let mut appr_hashes = vec![a1.hash.clone(), a2.hash.clone()];
    appr_hashes.sort();
    let rot = rotate(&succ_admin, &req, appr_hashes, 3).unwrap();

    let mut guardian_folds = BTreeMap::new();
    guardian_folds.insert(g1_id, g1_state);
    guardian_folds.insert(g2_id, g2_state);
    let approvals = vec![a1, a2];
    let consumed = BTreeSet::new();

    // Too early (before RECOVERY_DELAY_SECONDS).
    let early = RotationCheck {
        head: &head,
        request: Seen {
            record: &req,
            first_seen: 1_000,
        },
        approvals: &approvals,
        guardian_folds: &guardian_folds,
        cancellations: &[],
        consumed: &consumed,
        rotation: &rot,
        rotation_first_seen: 1_000 + RECOVERY_DELAY_SECONDS - 1,
    };
    assert!(check_rotation(&early).is_err());

    // After delay -> succeeds.
    let ready_at = 1_000 + RECOVERY_DELAY_SECONDS;
    let ok = RotationCheck {
        rotation_first_seen: ready_at,
        ..early
    };
    let succ = check_rotation(&ok).unwrap();
    let next_state = apply_rotation(&head, &rot, &succ).unwrap();
    assert!(next_state.is_admin(&pub_hex(&succ_admin)));
    assert!(next_state.is_device(&pub_hex(&succ_dev)));
    assert!(!next_state.is_admin(&pub_hex(&alice_key)));

    // Surviving-key cancellation vetoes the rotation.
    let cancel_rec = cancel(&alice_key, &req).unwrap();
    let cancels = vec![Seen {
        record: &cancel_rec,
        first_seen: 2_000,
    }];
    let cancelled = RotationCheck {
        cancellations: &cancels,
        ..ok
    };
    assert!(check_rotation(&cancelled).is_err());
}
