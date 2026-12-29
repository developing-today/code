//! Host-side Rust lifecycle tests for `id_directory::recovery_flow` (`request`, `approve`, `cancel`, `progress`).
//! Operates above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord, Log, fold};
use id_directory::recovery::{RECOVERY_DELAY_SECONDS, RecoveryEvidence, Seen};
use id_directory::recovery_flow::{Progress, approve, cancel, progress, request};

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
fn progress_transitions_waiting_to_ready_and_cancelled() {
    let (g1_key, _, g1_state, _) = make_identity(71);
    // A guardian is named by identity id, which is the genesis admin key
    // (keyset fold: identity_id = genesis admin_key), not the genesis hash
    // make_identity returns for chaining.
    let g1_id = pub_hex(&g1_key);
    let (alice_key, alice_gen, _, mut alice_log) = make_identity(70);
    let set_g = KeysetRecord::sign(
        &alice_key,
        2,
        &alice_gen,
        KeysetEntry::GuardianSetUpdated {
            guardians: vec![g1_id.clone()],
            threshold: 1,
        },
        None,
    )
    .unwrap();
    alice_log.insert(set_g).unwrap();
    let head = fold(&alice_log, &alice_gen).unwrap();

    let succ_admin = SigningKey::from_bytes(&[72u8; 32]);
    let succ_dev = SigningKey::from_bytes(&[73u8; 32]);
    let req = request(&succ_admin, &pub_hex(&succ_dev), &head, 5_000, "lost").unwrap();
    let appr = approve(&g1_key, &g1_id, &req, 5_100).unwrap();

    let mut guardian_folds = BTreeMap::new();
    guardian_folds.insert(g1_id, g1_state);
    let keyset_first_seen = BTreeMap::new();

    // Waiting: 0 approvals
    let annex_req_only = vec![Seen {
        record: &req,
        first_seen: 5_000,
    }];
    let ev0 = RecoveryEvidence {
        annex: &annex_req_only,
        guardian_folds: &guardian_folds,
        keyset_first_seen: &keyset_first_seen,
    };
    assert_eq!(
        progress(&ev0, &head, &req.hash, 5_000).unwrap(),
        Progress::Waiting {
            approvals: 0,
            threshold: 1,
            ready_at: 5_000 + RECOVERY_DELAY_SECONDS,
        }
    );

    // Waiting on delay, then Ready once delay elapses
    let annex_approved = vec![
        Seen {
            record: &req,
            first_seen: 5_000,
        },
        Seen {
            record: &appr,
            first_seen: 5_100,
        },
    ];
    let ev1 = RecoveryEvidence {
        annex: &annex_approved,
        guardian_folds: &guardian_folds,
        keyset_first_seen: &keyset_first_seen,
    };
    assert!(matches!(
        progress(&ev1, &head, &req.hash, 5_100).unwrap(),
        Progress::Waiting { approvals: 1, .. }
    ));
    assert_eq!(
        progress(&ev1, &head, &req.hash, 5_000 + RECOVERY_DELAY_SECONDS).unwrap(),
        Progress::Ready {
            approval_hashes: vec![appr.hash.clone()],
        }
    );

    // Cancelled by surviving key
    let canc = cancel(&alice_key, &req).unwrap();
    let annex_cancelled = vec![
        Seen {
            record: &req,
            first_seen: 5_000,
        },
        Seen {
            record: &appr,
            first_seen: 5_100,
        },
        Seen {
            record: &canc,
            first_seen: 6_000,
        },
    ];
    let ev2 = RecoveryEvidence {
        annex: &annex_cancelled,
        guardian_folds: &guardian_folds,
        keyset_first_seen: &keyset_first_seen,
    };
    assert_eq!(
        progress(&ev2, &head, &req.hash, 5_000 + RECOVERY_DELAY_SECONDS).unwrap(),
        Progress::Cancelled {
            by: pub_hex(&alice_key),
        }
    );
}
