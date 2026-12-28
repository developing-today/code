//! Defensive offline-replay verification suite for `id_sync::registry_signals` (Refs #18466).
//!
//! Validates verifiable registry signals computed solely from signed lists:
//! fail-closed rejection of tampered lists and same-seq equivocating snapshots,
//! unchanged-state deduplication keeping latest `published_at`, `curators()`
//! expiry and latest-snapshot delisting enforcement, `history()` state
//! transitions (`Listed`/`Delisted`/`Absent`) and `relisted()`, `continuity()`
//! backward-clock regression and world-key equivocation (`conflicting_seqs`)
//! detection, and `contested` signal flagging across registries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{RegistryEntry, RegistryList, SignedRegistryList, Tombstone};
use id_sync::registry_signals::{HistoryState, SignalLists};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_announcement(
    world_key: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    name: &str,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "offline replay test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, ann).unwrap()
}

fn sign_list(
    reg_key: &SigningKey,
    policy: &str,
    seq: u64,
    published_at: u64,
    entries: Vec<RegistryEntry>,
    tombstones: Vec<Tombstone>,
) -> SignedRegistryList {
    let list = RegistryList {
        registry_key: reg_key.verifying_key().to_bytes(),
        policy: policy.to_owned(),
        seq,
        published_at,
        entries,
        tombstones,
    };
    let body = list.encode_body().unwrap();
    let signature = reg_key.sign(&body).to_bytes();
    SignedRegistryList { list, signature }
}

#[test]
fn verified_rejects_tampered_list_and_same_seq_equivocation() {
    let reg = key(0x31);
    let world = key(0x41);
    let ann = sign_announcement(&world, 1, 1_000, 5_000, "alpha");

    let mut tampered = sign_list(
        &reg,
        "strict",
        1,
        1_100,
        vec![RegistryEntry {
            announcement: ann.clone(),
            included_at: 1_050,
            registry_seq: 1,
        }],
        Vec::new(),
    );
    tampered.signature[0] ^= 0xff;
    assert!(SignalLists::verified(&[tampered]).is_err());

    // Two validly signed lists from the same registry at seq=1 with different
    // policies (equivocation) must be rejected rather than merged.
    let list_a = sign_list(&reg, "policy-a", 1, 1_100, Vec::new(), Vec::new());
    let list_b = sign_list(&reg, "policy-b", 1, 1_200, Vec::new(), Vec::new());
    assert!(SignalLists::verified(&[list_a, list_b]).is_err());
}

#[test]
fn verified_deduplicates_unchanged_same_seq_keeping_latest_published_at() {
    let reg = key(0x32);
    let world = key(0x42);
    let wid = world.verifying_key().to_bytes();
    let ann = sign_announcement(&world, 1, 1_000, 5_000, "beta");

    let entry = RegistryEntry {
        announcement: ann,
        included_at: 1_010,
        registry_seq: 1,
    };
    let older = sign_list(&reg, "open", 1, 1_100, vec![entry.clone()], Vec::new());
    let newer = sign_list(&reg, "open", 1, 1_500, vec![entry], Vec::new());

    let binding_on = [older, newer];
    let lists = SignalLists::verified(&binding_on).unwrap();
    let curators = lists.curators(&wid, 2_000);
    assert_eq!(curators.len(), 1);
    assert_eq!(curators[0].published_at, 1_500);
    assert_eq!(curators[0].list_seq, 1);
}

#[test]
fn curators_enforces_expiry_boundary_and_latest_snapshot_delisting() {
    let reg = key(0x33);
    let world = key(0x43);
    let wid = world.verifying_key().to_bytes();
    let ann = sign_announcement(&world, 1, 1_000, 3_000, "gamma");

    let s1 = sign_list(
        &reg,
        "curated",
        1,
        1_100,
        vec![RegistryEntry {
            announcement: ann,
            included_at: 1_050,
            registry_seq: 1,
        }],
        Vec::new(),
    );
    let binding_live = [s1.clone()];
    let lists_live = SignalLists::verified(&binding_live).unwrap();
    assert_eq!(lists_live.curators(&wid, 2_999).len(), 1);
    // At now == expires_at, curator inclusion ends.
    assert!(lists_live.curators(&wid, 3_000).is_empty());

    // Newer snapshot with a tombstone revokes inclusion even before expiry.
    let s2 = sign_list(
        &reg,
        "curated",
        2,
        1_500,
        Vec::new(),
        vec![Tombstone {
            world_id: wid,
            removed_at: 1_450,
            reason: "policy violation".to_owned(),
            registry_seq: 2,
        }],
    );
    let binding_del = [s1, s2];
    let lists_delisted = SignalLists::verified(&binding_del).unwrap();
    assert!(lists_delisted.curators(&wid, 2_000).is_empty());
}

#[test]
fn history_tracks_listed_delisted_absent_and_relisted_transitions() {
    let reg = key(0x34);
    let world = key(0x44);
    let wid = world.verifying_key().to_bytes();
    let ann1 = sign_announcement(&world, 1, 1_000, 9_000, "delta");
    let ann2 = sign_announcement(&world, 2, 2_000, 9_000, "delta");

    let s1 = sign_list(
        &reg,
        "curated",
        1,
        1_100,
        vec![RegistryEntry {
            announcement: ann1,
            included_at: 1_050,
            registry_seq: 1,
        }],
        Vec::new(),
    );
    let s2 = sign_list(
        &reg,
        "curated",
        2,
        1_500,
        Vec::new(),
        vec![Tombstone {
            world_id: wid,
            removed_at: 1_450,
            reason: "spam".to_owned(),
            registry_seq: 2,
        }],
    );
    let s3 = sign_list(&reg, "curated", 3, 1_800, Vec::new(), Vec::new());
    let s4 = sign_list(
        &reg,
        "curated",
        4,
        2_100,
        vec![RegistryEntry {
            announcement: ann2,
            included_at: 2_050,
            registry_seq: 4,
        }],
        Vec::new(),
    );

    // Deliberately pass snapshots out of order to verify seq-based sorting.
    let binding_hist = [s4, s2, s1, s3];
    let lists = SignalLists::verified(&binding_hist).unwrap();
    let hist = lists.history(&wid);
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].events.len(), 4);
    assert!(matches!(
        hist[0].events[0].state,
        HistoryState::Listed { .. }
    ));
    assert!(matches!(
        hist[0].events[1].state,
        HistoryState::Delisted { .. }
    ));
    assert_eq!(hist[0].events[2].state, HistoryState::Absent);
    assert!(matches!(
        hist[0].events[3].state,
        HistoryState::Listed { .. }
    ));
    assert!(hist[0].relisted());
}

#[test]
fn continuity_detects_clock_regression_and_world_key_equivocation() {
    let reg_a = key(0x35);
    let reg_b = key(0x36);
    let world = key(0x45);
    let wid = world.verifying_key().to_bytes();

    // seq=1 issued at 5_000, seq=2 issued earlier at 4_000 -> clock regression on seq 2.
    // Two distinct signed announcements at seq=2 across registries -> conflicting_seqs contains 2.
    let ann1 = sign_announcement(&world, 1, 5_000, 9_000, "epsilon");
    let ann2_a = sign_announcement(&world, 2, 4_000, 9_000, "epsilon-a");
    let ann2_b = sign_announcement(&world, 2, 4_000, 9_000, "epsilon-b");

    let la1 = sign_list(
        &reg_a,
        "a",
        1,
        5_100,
        vec![RegistryEntry {
            announcement: ann1,
            included_at: 5_050,
            registry_seq: 1,
        }],
        Vec::new(),
    );
    let la2 = sign_list(
        &reg_a,
        "a",
        2,
        5_200,
        vec![RegistryEntry {
            announcement: ann2_a,
            included_at: 5_150,
            registry_seq: 2,
        }],
        Vec::new(),
    );
    let lb1 = sign_list(
        &reg_b,
        "b",
        1,
        5_300,
        vec![RegistryEntry {
            announcement: ann2_b,
            included_at: 5_250,
            registry_seq: 1,
        }],
        Vec::new(),
    );

    let binding_cont = [la1, la2, lb1];
    let lists = SignalLists::verified(&binding_cont).unwrap();
    let cont = lists.continuity(&wid);
    assert_eq!(cont.links.len(), 2);
    assert_eq!(cont.regressions, vec![2]);
    assert_eq!(cont.conflicting_seqs, vec![2]);
    assert_eq!(cont.span_seconds(), 1_000);
    assert_eq!(cont.latest().unwrap().seq, 2);
}

#[test]
fn signals_marks_world_contested_when_one_registry_delists_and_another_lists() {
    let reg_a = key(0x37);
    let reg_b = key(0x38);
    let world = key(0x46);
    let wid = world.verifying_key().to_bytes();
    let ann = sign_announcement(&world, 1, 1_000, 9_000, "zeta");

    let list_a = sign_list(
        &reg_a,
        "a",
        1,
        1_100,
        vec![RegistryEntry {
            announcement: ann,
            included_at: 1_050,
            registry_seq: 1,
        }],
        Vec::new(),
    );
    let list_b = sign_list(
        &reg_b,
        "b",
        1,
        1_200,
        Vec::new(),
        vec![Tombstone {
            world_id: wid,
            removed_at: 1_150,
            reason: "abuse".to_owned(),
            registry_seq: 1,
        }],
    );

    let binding_sig = [list_a, list_b];
    let lists = SignalLists::verified(&binding_sig).unwrap();
    let sig = lists.signals(&wid, 2_000);
    assert_eq!(sig.world_id, wid);
    assert_eq!(sig.curators.len(), 1);
    assert_eq!(sig.history.len(), 2);
    assert!(sig.contested);
}
