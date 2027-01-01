//! Offline-replay adversarial tests for `id_sync::registry_signals`.
//!
//! Exercises tampered signature rejection and same-`seq` equivocation refusal in
//! `SignalLists::verified`, idempotent same-state republication deduplication,
//! expiry boundaries and newest-snapshot precedence in `curators`, delist/relist
//! and contested-world detection in `history`/`signals`, clock-regression and
//! world-key equivocation detection in `continuity`, and snapshot order
//! invariance.

#![allow(clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};

const NOW: u64 = 1_763_500_000;
const WORLD_SEED: u8 = 7;

fn world_key() -> SigningKey {
    SigningKey::from_bytes(&[WORLD_SEED; 32])
}

fn world_id() -> [u8; 32] {
    world_key().verifying_key().to_bytes()
}

fn reg_key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn registry(seed: u8) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "curated worlds").expect("registry")
}

fn announce(seq: u64, issued_at: u64, expires_at: u64, description: &str) -> SignedAnnouncement {
    let key = world_key();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["sailing".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .expect("sign announcement")
}

fn resign(mut list: SignedRegistryList, seed: u8) -> SignedRegistryList {
    let signing = SigningKey::from_bytes(&[seed; 32]);
    let body = list.list.encode_body().expect("encode list body");
    list.signature = signing.sign(&body).to_bytes();
    list
}

#[test]
fn offline_replay_verified_rejects_tampered_signature_and_same_seq_equivocation() {
    let mut reg = registry(1);
    reg.include(announce(1, NOW - 200, NOW + 3_600, "v1"), NOW - 190)
        .expect("include");
    let snap1 = reg.publish(NOW - 180).expect("publish s1");
    let snap1_repub = reg.publish(NOW - 120).expect("republish s1");

    // 1. Tampered signature fails closed, naming the list index.
    let mut tampered = snap1.clone();
    tampered.signature[0] ^= 0x01;
    let err = SignalLists::verified(&[snap1.clone(), tampered])
        .expect_err("tampered list must fail verification");
    assert!(format!("{err:#}").contains("registry list 1"));

    // 2. Same-seq equivocation (two different signed contents at seq 1) fails closed.
    let mut forked = snap1.clone();
    forked.list.policy = "forged policy".to_owned();
    let forked = resign(forked, 1);
    let equiv_err = SignalLists::verified(&[snap1.clone(), forked])
        .expect_err("same-seq equivocation must be refused");
    assert!(format!("{equiv_err:#}").contains("two different lists at seq 1"));

    // 3. Same-state republication at same seq deduplicates idempotently to latest published_at.
    let snap1_pair = [snap1_repub, snap1];
    let verified = SignalLists::verified(&snap1_pair).expect("same-state republish accepted");
    let curators = verified.curators(&world_id(), NOW);
    assert_eq!(curators.len(), 1);
    assert_eq!(curators[0].published_at, NOW - 120);
}

#[test]
fn offline_replay_curators_enforces_expiry_boundary_and_newest_snapshot_precedence() {
    let mut reg1 = registry(1);
    reg1.include(announce(1, NOW - 100, NOW + 10, "live"), NOW - 90)
        .expect("include reg1");
    let r1_listed = reg1.publish(NOW - 80).expect("r1 s1");
    reg1.delist(world_id(), "policy violation", NOW - 70)
        .expect("delist reg1");
    let r1_delisted = reg1.publish(NOW - 60).expect("r1 s2");

    let mut reg2 = registry(2);
    reg2.include(announce(2, NOW - 50, NOW + 10, "live"), NOW - 40)
        .expect("include reg2");
    let r2_listed = reg2.publish(NOW - 30).expect("r2 s1");

    // Feed older snapshot after newer snapshot to prove ordering by seq, not input order.
    let lists = vec![r1_delisted, r2_listed, r1_listed];
    let verified = SignalLists::verified(&lists).expect("verified");

    // At NOW + 9 (strictly before expiry), only reg2 is a live curator.
    let before_expiry = verified.curators(&world_id(), NOW + 9);
    assert_eq!(before_expiry.len(), 1);
    assert_eq!(before_expiry[0].registry_key, reg_key_bytes(2));

    // At exact expiry boundary (NOW + 10), announcement is void (now >= expires_at).
    assert!(verified.curators(&world_id(), NOW + 10).is_empty());
}

#[test]
fn offline_replay_history_tracks_delist_relist_and_contested_status() {
    let mut reg1 = registry(1);
    reg1.include(announce(1, NOW - 500, NOW + 3_600, "v1"), NOW - 490)
        .expect("inc 1");
    let s1 = reg1.publish(NOW - 480).expect("s1");
    reg1.delist(world_id(), "spam", NOW - 400).expect("delist");
    let s2 = reg1.publish(NOW - 390).expect("s2");

    let mut reg2 = registry(2);
    reg2.include(announce(1, NOW - 500, NOW + 3_600, "v1"), NOW - 450)
        .expect("inc reg2");
    let r2_s1 = reg2.publish(NOW - 440).expect("r2 s1");

    // Contested: reg1's newest snapshot delists while reg2 lists.
    let contested_lists = vec![s1.clone(), s2.clone(), r2_s1.clone()];
    let contested_signals = SignalLists::verified(&contested_lists)
        .expect("verified contested")
        .signals(&world_id(), NOW);
    assert!(contested_signals.contested);

    // Once reg1 relists, relisted() is true and contested becomes false.
    reg1.include(announce(2, NOW - 300, NOW + 3_600, "v2"), NOW - 290)
        .expect("relist");
    let s3 = reg1.publish(NOW - 280).expect("s3");
    let relisted_lists = vec![s3, s1, s2, r2_s1];
    let relisted_signals = SignalLists::verified(&relisted_lists)
        .expect("verified relisted")
        .signals(&world_id(), NOW);
    assert!(!relisted_signals.contested);

    let r1_hist = relisted_signals
        .history
        .iter()
        .find(|h| h.registry_key == reg_key_bytes(1))
        .expect("reg1 history");
    assert!(r1_hist.relisted());
    assert!(matches!(
        r1_hist.current(),
        Some(HistoryState::Listed { .. })
    ));
    assert_eq!(r1_hist.events.len(), 3);
}

#[test]
fn offline_replay_continuity_detects_clock_regressions_and_world_key_equivocation() {
    let mut reg1 = registry(1);
    reg1.include(announce(1, NOW - 100, NOW + 3_600, "first"), NOW - 90)
        .expect("r1 seq 1");
    let r1_s1 = reg1.publish(NOW - 80).expect("r1 publish 1");
    // seq 2 has an earlier issued_at than seq 1 -> clock regression.
    reg1.include(announce(2, NOW - 250, NOW + 3_600, "branch-a"), NOW - 70)
        .expect("r1 seq 2");
    let r1_s2 = reg1.publish(NOW - 60).expect("r1 publish 2");

    // Registry 2 holds a DIFFERENT signed announcement from the same world key at seq 2.
    let mut reg2 = registry(2);
    reg2.include(announce(2, NOW - 250, NOW + 3_600, "branch-b"), NOW - 50)
        .expect("r2 seq 2");
    let r2_s1 = reg2.publish(NOW - 40).expect("r2 publish 1");

    let lists = vec![r1_s1, r1_s2, r2_s1];
    let continuity = SignalLists::verified(&lists)
        .expect("verified")
        .continuity(&world_id());

    assert_eq!(continuity.links.len(), 2);
    assert_eq!(continuity.regressions, vec![2]);
    assert_eq!(continuity.conflicting_seqs, vec![2]);
    assert_eq!(continuity.span_seconds(), 150);
    assert_eq!(continuity.latest().map(|l| l.seq), Some(2));
}

#[test]
fn offline_replay_signals_are_invariant_across_input_list_order() {
    let mut reg1 = registry(1);
    reg1.include(announce(1, NOW - 400, NOW + 3_600, "a"), NOW - 390)
        .expect("r1 1");
    let r1_s1 = reg1.publish(NOW - 380).expect("r1 p1");
    reg1.include(announce(2, NOW - 200, NOW + 3_600, "b"), NOW - 190)
        .expect("r1 2");
    let r1_s2 = reg1.publish(NOW - 180).expect("r1 p2");

    let mut reg2 = registry(2);
    reg2.include(announce(2, NOW - 200, NOW + 3_600, "b"), NOW - 170)
        .expect("r2 2");
    let r2_s1 = reg2.publish(NOW - 160).expect("r2 p1");

    let fwd = vec![r1_s1.clone(), r1_s2.clone(), r2_s1.clone()];
    let rev = vec![r2_s1, r1_s2, r1_s1];

    let sig_fwd = SignalLists::verified(&fwd)
        .expect("fwd")
        .signals(&world_id(), NOW);
    let sig_rev = SignalLists::verified(&rev)
        .expect("rev")
        .signals(&world_id(), NOW);

    assert_eq!(sig_fwd, sig_rev);
}
