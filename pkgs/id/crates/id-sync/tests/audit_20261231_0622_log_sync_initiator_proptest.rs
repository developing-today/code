#![allow(clippy::expect_used)]

//! Property-based tests for `id_sync::log_sync::Initiator`:
//! constructor equivalence, unbootstrapped peer estimates selecting `SyncMethod::Log`,
//! `note_local_writes` persistence, and `SyncHistory` serialization round-trips.

use id_core::sync_history::SyncHistory;
use id_core::sync_method::{SyncMethod, choose};
use id_sync::log_sync::Initiator;
use iroh::SecretKey;
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn initiator_new_matches_default_and_unbootstrapped_peer_chooses_log_sync(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        chains in 0u64..10_000,
        now_ms in 0u64..10_000_000,
    ) {
        let init_new = Initiator::new();
        let init_def = Initiator::default();
        prop_assert_eq!(&init_new, &init_def);

        let topic = Hash::from_bytes(topic_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();
        let est = init_new.estimate(topic, peer, chains, now_ms);

        prop_assert_eq!(est.chains, chains);
        prop_assert_eq!(est.last_completed_sync_ms, None);
        prop_assert_eq!(choose(&est), SyncMethod::Log);
    }

    #[test]
    fn initiator_history_round_trips_through_bytes_and_preserves_estimates(
        topic_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        writes in prop::collection::vec(0u64..500, 0..=8),
        chains in 0u64..10_000,
        now_ms in 0u64..10_000_000,
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        let mut initiator = Initiator::new();
        for &count in &writes {
            initiator.note_local_writes(topic, count);
        }

        let before = initiator.estimate(topic, peer, chains, now_ms);
        let encoded = initiator.history().to_bytes().expect("serialize SyncHistory");
        let decoded = SyncHistory::from_bytes(&encoded).expect("deserialize SyncHistory");
        let restored = Initiator::from_history(decoded);

        prop_assert_eq!(&restored, &initiator);
        prop_assert_eq!(restored.estimate(topic, peer, chains, now_ms), before);
    }

    #[test]
    fn initiator_estimates_are_independent_across_distinct_topics(
        topic_a_bytes in any::<[u8; 32]>(),
        topic_b_bytes in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        writes_a in 1u64..1_000,
        chains in 0u64..1_000,
        now_ms in 0u64..10_000_000,
    ) {
        prop_assume!(topic_a_bytes != topic_b_bytes);
        let topic_a = Hash::from_bytes(topic_a_bytes);
        let topic_b = Hash::from_bytes(topic_b_bytes);
        let peer = SecretKey::from_bytes(&peer_seed).public();

        let baseline = Initiator::new().estimate(topic_b, peer, chains, now_ms);
        let mut initiator = Initiator::new();
        initiator.note_local_writes(topic_a, writes_a);

        // Writes on topic_a do not alter estimates for an unrelated topic_b.
        prop_assert_eq!(initiator.estimate(topic_b, peer, chains, now_ms), baseline);
    }
}
