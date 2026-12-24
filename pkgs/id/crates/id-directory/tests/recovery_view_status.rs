#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::{KeysetEntry, KeysetRecord};
use id_directory::recovery::RECOVERY_DELAY_SECONDS;
use id_directory::recovery_flow::{Progress, approve, request, rotate};
use id_directory::recovery_relay::{RecoveryRelay, RelayedRecord};
use id_directory::recovery_view::{RelayView, Status};
use tempfile::tempdir;

fn pub_hex(k: &SigningKey) -> String {
    hex_encode(&k.verifying_key().to_bytes())
}

#[test]
fn relay_view_tracks_open_ready_then_completed_status() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("view_relay.jsonl");
    let mut relay = RecoveryRelay::open(&path).unwrap();

    let g1_key = SigningKey::from_bytes(&[81u8; 32]);
    let g1_gen = KeysetRecord::sign(
        &g1_key,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&g1_key),
            device_key: pub_hex(&g1_key),
            label: "g1".to_owned(),
        },
        None,
    )
    .unwrap();
    relay
        .relay(RelayedRecord::Keyset(g1_gen.clone()), 10)
        .unwrap();

    let alice_key = SigningKey::from_bytes(&[80u8; 32]);
    let alice_gen = KeysetRecord::sign(
        &alice_key,
        1,
        "",
        KeysetEntry::Genesis {
            admin_key: pub_hex(&alice_key),
            device_key: pub_hex(&alice_key),
            label: "alice".to_owned(),
        },
        None,
    )
    .unwrap();
    let set_g = KeysetRecord::sign(
        &alice_key,
        2,
        &alice_gen.hash,
        KeysetEntry::GuardianSetUpdated {
            // Guardians are identity ids: the genesis admin key, not the
            // genesis record hash (recovery_view::geneses keys by admin_key).
            guardians: vec![pub_hex(&g1_key)],
            threshold: 1,
        },
        None,
    )
    .unwrap();
    relay
        .relay(RelayedRecord::Keyset(alice_gen.clone()), 20)
        .unwrap();
    relay.relay(RelayedRecord::Keyset(set_g), 30).unwrap();

    let view0 = RelayView::new(&relay, &pub_hex(&alice_key)).unwrap();
    let head = view0.head().unwrap();
    assert_eq!(view0.next_lamport().unwrap(), 3);

    let succ_admin = SigningKey::from_bytes(&[82u8; 32]);
    let succ_dev = SigningKey::from_bytes(&[83u8; 32]);
    let req = request(&succ_admin, &pub_hex(&succ_dev), &head, 1_000, "lost").unwrap();
    let appr = approve(&g1_key, &pub_hex(&g1_key), &req, 1_100).unwrap();
    relay
        .relay(RelayedRecord::Annex(req.clone()), 1_000)
        .unwrap();
    relay
        .relay(RelayedRecord::Annex(appr.clone()), 1_100)
        .unwrap();

    let ready_time = 1_000 + RECOVERY_DELAY_SECONDS;
    let view1 = RelayView::new(&relay, &pub_hex(&alice_key)).unwrap();
    assert!(view1.request(&req.hash).is_some());
    assert_eq!(
        view1.status(&req.hash, ready_time).unwrap(),
        Status::Open(Progress::Ready {
            approval_hashes: vec![appr.hash.clone()],
        })
    );

    let rot = rotate(
        &succ_admin,
        &req,
        vec![appr.hash],
        view1.next_lamport().unwrap(),
    )
    .unwrap();
    relay.relay(RelayedRecord::Keyset(rot), ready_time).unwrap();

    let view2 = RelayView::new(&relay, &pub_hex(&alice_key)).unwrap();
    assert_eq!(
        view2.status(&req.hash, ready_time + 1).unwrap(),
        Status::Completed
    );
}
