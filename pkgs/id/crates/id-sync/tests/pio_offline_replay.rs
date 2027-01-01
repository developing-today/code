//! Defensive offline-replay verification suite for `id_sync::pio` (Refs #21531).
//!
//! Validates WGPS Confidential Sync Private Interest Overlap (PIO) bind-hash
//! capability binding, length-prefixed collision resistance, epoch-isolated
//! overlap deduplication, and 3D range-based set reconciliation (RBSR) exact
//! symmetric difference and deep-prefix split convergence.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side integration
//! test executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::pio::{
    Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};

fn interest(ns: &str, topic: &str) -> Interest {
    Interest {
        namespace: ns.to_owned(),
        topic: topic.to_owned(),
    }
}

fn entry_hash(tag: u8) -> [u8; 32] {
    *blake3::hash(&[tag]).as_bytes()
}

#[test]
fn bind_hash_requires_capability_and_prevents_concatenation_collisions() {
    let cap_a = read_cap_hash(b"cap-secret-a");
    let cap_b = read_cap_hash(b"cap-secret-b");
    assert_ne!(cap_a, cap_b);

    let i1 = interest("world", "chat");
    let b1 = bind_hash(&i1, &cap_a);
    let b1_repeat = bind_hash(&i1, &cap_a);
    assert_eq!(b1, b1_repeat);

    // Different capability over identical public interest produces distinct bind hash.
    assert_ne!(b1, bind_hash(&i1, &cap_b));

    // Length-prefixing prevents ("ab", "c") vs ("a", "bc") concatenation collisions.
    let left = interest("ab", "c");
    let right = interest("a", "bc");
    assert_ne!(bind_hash(&left, &cap_a), bind_hash(&right, &cap_a));
}

#[test]
fn overlap_enforces_epoch_isolation_and_deduplicates_sorted_matches() {
    let cap_shared = read_cap_hash(b"shared-read-cap");
    let cap_other = read_cap_hash(b"other-read-cap");

    let i_shared_1 = interest("w1", "events");
    let i_shared_2 = interest("w1", "files");
    let i_private = interest("w1", "private");

    let mine = vec![
        (i_shared_1.clone(), cap_shared),
        (i_shared_2.clone(), cap_shared),
        (i_shared_1.clone(), cap_shared), // duplicate local entry
        (i_private, cap_shared),
    ];

    let theirs = vec![
        PioAnnouncement::new(&i_shared_1, &cap_shared, 5),
        PioAnnouncement::new(&i_shared_1, &cap_shared, 5), // duplicate remote announcement
        PioAnnouncement::new(&i_shared_2, &cap_shared, 4), // stale epoch (4 != 5)
        PioAnnouncement::new(&i_shared_2, &cap_other, 5),  // wrong capability
    ];

    let matched = overlap(&mine, &theirs, 5);
    assert_eq!(matched, vec![bind_hash(&i_shared_1, &cap_shared)]);

    // Querying epoch 4 matches only the epoch-4 announcement.
    let epoch4 = overlap(&mine, &theirs, 4);
    assert_eq!(epoch4, vec![bind_hash(&i_shared_2, &cap_shared)]);
}

#[test]
fn reconcile_identical_and_empty_sets_converge_in_single_round() {
    let empty: BTreeSet<[u8; 32]> = BTreeSet::new();
    let res_empty = reconcile(&empty, &empty, 4);
    assert!(res_empty.only_local.is_empty());
    assert!(res_empty.only_remote.is_empty());
    assert_eq!(res_empty.rounds, 1);

    let set: BTreeSet<[u8; 32]> = (0_u8..16).map(entry_hash).collect();
    let res_same = reconcile(&set, &set, 4);
    assert!(res_same.only_local.is_empty());
    assert!(res_same.only_remote.is_empty());
    assert_eq!(res_same.rounds, 1);
}

#[test]
fn reconcile_computes_exact_symmetric_difference_across_leaf_sizes() {
    let shared: Vec<[u8; 32]> = (0_u8..20).map(entry_hash).collect();
    let local_extra: Vec<[u8; 32]> = (100_u8..105).map(entry_hash).collect();
    let remote_extra: Vec<[u8; 32]> = (200_u8..207).map(entry_hash).collect();

    let mut local: BTreeSet<[u8; 32]> = shared.iter().copied().collect();
    local.extend(local_extra.iter().copied());

    let mut remote: BTreeSet<[u8; 32]> = shared.iter().copied().collect();
    remote.extend(remote_extra.iter().copied());

    let expected_local: BTreeSet<[u8; 32]> = local_extra.into_iter().collect();
    let expected_remote: BTreeSet<[u8; 32]> = remote_extra.into_iter().collect();

    for leaf_size in [1_u64, 2, 4, 8, 64] {
        let out = reconcile(&local, &remote, leaf_size);
        assert_eq!(out.only_local, expected_local);
        assert_eq!(out.only_remote, expected_remote);
        assert!(out.rounds >= 1);
    }
}

#[test]
fn reconcile_deep_prefix_collision_splits_to_leaf_without_data_loss() {
    // Two hashes differing only in the very last bit (bit 255).
    let mut h1 = [0xAA_u8; 32];
    let mut h2 = [0xAA_u8; 32];
    h1[31] &= 0xFE;
    h2[31] |= 0x01;

    let mut local = BTreeSet::new();
    local.insert(h1);
    let mut remote = BTreeSet::new();
    remote.insert(h2);

    // With leaf_size = 1, count_local + count_remote == 2 > 1 until split separates them at depth 256.
    let out = reconcile(&local, &remote, 1);
    assert_eq!(out.only_local, local);
    assert_eq!(out.only_remote, remote);
    assert!(out.rounds > 256);
}

#[test]
fn fingerprint_empty_and_announcement_binding_are_deterministic() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0_u8; 32]);

    let cap = read_cap_hash(b"deterministic-cap");
    let i = interest("world-z", "sync-log");
    let ann1 = PioAnnouncement::new(&i, &cap, 42);
    let ann2 = PioAnnouncement::new(&i, &cap, 42);
    assert_eq!(ann1, ann2);
    assert_eq!(ann1.epoch, 42);
    assert_eq!(ann1.bind, bind_hash(&i, &cap));
}
