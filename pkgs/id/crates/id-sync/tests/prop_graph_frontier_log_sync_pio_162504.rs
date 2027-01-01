//! Property-based tests for `pio`, `log_sync`, and `graph_frontier` invariants.
//!
//! Producer batch `20261224-162504` (Run 60, Rank #2).

use std::collections::BTreeSet;

use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_read_cap_hash_determinism_and_separation(
        cap1 in prop::collection::vec(any::<u8>(), 0..=64),
        cap2 in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let h1 = read_cap_hash(&cap1);
        prop_assert_eq!(h1, read_cap_hash(&cap1));
        if cap1 != cap2 {
            prop_assert_ne!(h1, read_cap_hash(&cap2));
        }
    }

    #[test]
    fn prop_bind_hash_prevents_concatenation_collisions(
        a in "[a-z0-9]{1,12}",
        b in "[a-z0-9]{1,12}",
        c in "[a-z0-9]{1,12}",
        cap in any::<[u8; 32]>(),
    ) {
        let i1 = Interest {
            namespace: format!("{a}{b}"),
            topic: c.clone(),
        };
        let i2 = Interest {
            namespace: a,
            topic: format!("{b}{c}"),
        };
        prop_assert_ne!(&i1, &i2);
        prop_assert_ne!(bind_hash(&i1, &cap), bind_hash(&i2, &cap));
    }

    #[test]
    fn prop_pio_overlap_symmetry_dedup_and_epoch_isolation(
        ns in "[a-z]{1,8}",
        t_shared in "[a-z]{1,8}",
        t_only_a in "[a-z]{1,8}",
        t_only_b in "[a-z]{1,8}",
        cap_shared in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        epoch in 0u64..=10_000,
    ) {
        let shared = Interest { namespace: ns.clone(), topic: t_shared };
        let only_a = Interest { namespace: ns.clone(), topic: format!("a_{t_only_a}") };
        let only_b = Interest { namespace: ns, topic: format!("b_{t_only_b}") };

        let my_interests = vec![
            (shared.clone(), cap_shared),
            (shared.clone(), cap_shared),
            (only_a.clone(), cap_a),
        ];
        let their_announcements = vec![
            PioAnnouncement::new(&shared, &cap_shared, epoch),
            PioAnnouncement::new(&only_b, &cap_b, epoch),
            PioAnnouncement::new(&only_a, &cap_a, epoch.wrapping_add(1)),
        ];

        let ab = overlap(&my_interests, &their_announcements, epoch);
        prop_assert_eq!(ab.as_slice(), &[bind_hash(&shared, &cap_shared)]);

        // Reverse perspective: peer's interests vs my announcements in the same epoch.
        let their_interests = vec![
            (shared.clone(), cap_shared),
            (only_b, cap_b),
        ];
        let my_announcements = vec![
            PioAnnouncement::new(&shared, &cap_shared, epoch),
            PioAnnouncement::new(&only_a, &cap_a, epoch),
        ];
        let ba = overlap(&their_interests, &my_announcements, epoch);
        prop_assert_eq!(ab, ba);
    }

    #[test]
    fn prop_rbsr_reconcile_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        leaf_size in 1u64..=8,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(&rec.only_local, &expected_local);
        prop_assert_eq!(&rec.only_remote, &expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Symmetry check
        let rev = reconcile(&remote, &local, leaf_size);
        prop_assert_eq!(rev.only_local, rec.only_remote);
        prop_assert_eq!(rev.only_remote, rec.only_local);

        // Reflexivity check
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }
}

#[test]
fn log_sync_protocol_constants_are_distinct_and_nonempty() {
    assert!(!SYNC_ALPN.is_empty());
    assert!(!SYNC_ALPN_V2.is_empty());
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert!(SESSION_DEADLINE.as_secs() > 0);
}
