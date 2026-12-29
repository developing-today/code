//! Property-based tests for `id_sync::pio`.
//!
//! Covers capability hashing, `bind_hash` domain separation, epoch-scoped
//! `overlap` sorting and deduplication, `Fingerprint::EMPTY`, and exact
//! symmetric-difference invariants of `reconcile`.
//!
//! ABI.md drift audit (20261228-031324, base `12400e873ebd`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::pio::{
    BindHash, Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,16}", "[a-z0-9_/-]{0,16}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

#[test]
fn fingerprint_empty_is_zeroed() {
    assert_eq!(Fingerprint::EMPTY.count, 0);
    assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
}

#[test]
fn bind_hash_separates_namespace_and_topic_boundaries() {
    let cap = read_cap_hash(b"shared-cap");
    let left = Interest {
        namespace: "ab".to_owned(),
        topic: "c".to_owned(),
    };
    let right = Interest {
        namespace: "a".to_owned(),
        topic: "bc".to_owned(),
    };
    assert_ne!(bind_hash(&left, &cap), bind_hash(&right, &cap));
}

proptest! {
    #[test]
    fn read_cap_hash_is_deterministic_and_bit_sensitive(
        cap in prop::collection::vec(any::<u8>(), 1..64),
        flip_idx in any::<usize>(),
        flip_bit in 0u8..8,
    ) {
        let h1 = read_cap_hash(&cap);
        let h2 = read_cap_hash(&cap);
        prop_assert_eq!(h1, h2);

        let mut mutated = cap.clone();
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 1u8 << flip_bit;
        prop_assert_ne!(h1, read_cap_hash(&mutated));
    }

    #[test]
    fn bind_hash_is_deterministic_and_sensitive_to_cap(
        interest in arb_interest(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
    ) {
        let a1 = bind_hash(&interest, &cap_a);
        let a2 = bind_hash(&interest, &cap_a);
        prop_assert_eq!(a1, a2);
        if cap_a != cap_b {
            prop_assert_ne!(a1, bind_hash(&interest, &cap_b));
        }
    }

    #[test]
    fn overlap_is_sorted_deduped_and_epoch_scoped(
        mine in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..16),
        theirs_extra in prop::collection::vec((arb_interest(), any::<[u8; 32]>()), 0..16),
        epoch in any::<u64>(),
    ) {
        let mut announcements = Vec::new();
        for (interest, cap) in &mine {
            announcements.push(PioAnnouncement::new(interest, cap, epoch));
            announcements.push(PioAnnouncement::new(interest, cap, epoch));
            announcements.push(PioAnnouncement::new(interest, cap, epoch.wrapping_add(1)));
        }
        for (interest, cap) in &theirs_extra {
            announcements.push(PioAnnouncement::new(interest, cap, epoch));
        }

        let got = overlap(&mine, &announcements, epoch);

        // Strictly increasing guarantees sorted and deduplicated.
        for pair in got.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        let expected: BTreeSet<BindHash> = mine
            .iter()
            .map(|(interest, cap)| bind_hash(interest, cap))
            .collect();
        let got_set: BTreeSet<BindHash> = got.iter().copied().collect();
        prop_assert_eq!(got_set, expected);

        // Announcements only at a different epoch must never match.
        let wrong_epoch: Vec<PioAnnouncement> = mine
            .iter()
            .map(|(interest, cap)| PioAnnouncement::new(interest, cap, epoch.wrapping_add(1)))
            .collect();
        prop_assert!(overlap(&mine, &wrong_epoch, epoch).is_empty());
    }

    #[test]
    fn reconcile_computes_exact_symmetric_difference_and_is_antisymmetric(
        local in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        remote in prop::collection::btree_set(any::<[u8; 32]>(), 0..24),
        leaf_size in 0u64..16,
    ) {
        let rec = reconcile(&local, &remote, leaf_size);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_only_local);
        prop_assert_eq!(&rec.only_remote, &expected_only_remote);
        prop_assert!(rec.rounds >= 1);

        if local == remote {
            prop_assert_eq!(rec.rounds, 1);
            prop_assert!(rec.only_local.is_empty());
            prop_assert!(rec.only_remote.is_empty());
        }

        let swapped = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(swapped.only_local, rec.only_remote);
        prop_assert_eq!(swapped.only_remote, rec.only_local);
    }
}
