//! Cross-module property-based tests coupling:
//! - `id_sync::admission`
//! - `id_sync::transfer`
//! - `id_sync::pio`
//!
//! Verifies `pio::{read_cap_hash, bind_hash, PioAnnouncement, overlap, reconcile}`
//! capability-bound privacy, epoch isolation, exact RBSR symmetric difference,
//! and domain constants / receipt invariants linking `admission::{SYNC_DOMAIN,
//! BRIDGE_ADMISSION_DOMAIN}` and `transfer::TransferReceipt`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, SYNC_DOMAIN};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z][a-z0-9_-]{0,12}", "[a-z][a-z0-9_/-]{0,16}")
        .prop_map(|(namespace, topic)| Interest { namespace, topic })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `pio::bind_hash` is length-prefixed (preventing concatenation collisions
    /// across `namespace` and `topic`), depends on `read_cap_hash`, and
    /// `pio::overlap` only matches announcements in the exact queried epoch.
    #[test]
    fn pio_bind_hash_injectivity_and_epoch_scoped_overlap(
        ns_a in "[a-z]{1,8}",
        topic_a in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 1u64..10_000,
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);

        let i1 = Interest {
            namespace: ns_a.clone(),
            topic: topic_a.clone(),
        };
        let b1 = bind_hash(&i1, &cap_hash_a);
        prop_assert_eq!(b1, bind_hash(&i1, &cap_hash_a));

        // Shifting boundary between namespace and topic cannot collide.
        if ns_a.len() > 1 {
            let split = Interest {
                namespace: ns_a[..ns_a.len() - 1].to_owned(),
                topic: format!("{}{}", &ns_a[ns_a.len() - 1..], topic_a),
            };
            prop_assert_ne!(b1, bind_hash(&split, &cap_hash_a));
        }

        if cap_a != cap_b {
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(b1, bind_hash(&i1, &cap_hash_b));
        }

        let ann_same = PioAnnouncement::new(&i1, &cap_hash_a, epoch);
        let ann_other_epoch = PioAnnouncement::new(&i1, &cap_hash_a, epoch.saturating_add(1));

        let mine = vec![(i1, cap_hash_a)];
        prop_assert_eq!(overlap(&mine, &[ann_same], epoch), vec![b1]);
        prop_assert!(overlap(&mine, &[ann_other_epoch], epoch).is_empty());
        prop_assert_eq!(overlap(&mine, &[ann_same, ann_same], epoch), vec![b1]);
    }

    /// `pio::reconcile` always recovers the exact symmetric difference between
    /// any two `BTreeSet<[u8; 32]>` entry sets for any positive `leaf_size`,
    /// performs at least 1 round, and completes in exactly 1 round when equal.
    #[test]
    fn pio_reconcile_recovers_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..=8,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);

        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    /// `TransferReceipt` preserves content hash and retry/replacement flags
    /// alongside `pio::bind_hash` interest binding for transferred names.
    #[test]
    fn transfer_receipt_binds_content_hash_and_pio_interest(
        seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        interest in arb_interest(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let secret = SecretKey::from_bytes(&seed);
        let dest = secret.public();
        let hash = Hash::new(&payload);

        let receipt = TransferReceipt {
            hash,
            source_name: interest.topic.clone(),
            dest_name: format!("{}/{}", interest.namespace, interest.topic),
            dest,
            already_present,
            replaced: !already_present && replaced,
        };
        prop_assert_eq!(receipt.hash, Hash::new(&payload));
        prop_assert_eq!(receipt.dest, dest);
        prop_assert!(!(receipt.already_present && receipt.replaced));

        // Content hash bytes can serve as capability material for PIO binding.
        let cap = read_cap_hash(receipt.hash.as_bytes());
        let b = bind_hash(&interest, &cap);
        let ann = PioAnnouncement::new(&interest, &cap, 1);
        prop_assert_eq!(ann.bind, b);
    }
}
