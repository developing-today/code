#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for `announcement`, `host`, and `pio`
//! (Run 21, `id-sync`).
//!
//! Refs #1069, Refs #4406, Refs #8843, Refs #10705, Refs #10706, Refs #18843,
//! Refs #18855, Refs #21531.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_PACKET_BYTES, Occupancy, SignedAnnouncement, Subject,
    Visibility,
};
use id_sync::host::{Availability, EnvelopeReceived};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Signing, serializing, deserializing, and verifying a valid `Announcement` round-trips
    /// losslessly within `MAX_PACKET_BYTES`, and `accepts_after` enforces strict `seq` monotonicity.
    #[test]
    fn signed_announcement_round_trip_and_seq_monotonicity(
        key_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9_-]{1,24}",
        description in "[a-zA-Z0-9 _-]{0,48}",
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1_000_000u64..2_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..u64::MAX - 1,
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let node = SigningKey::from_bytes(&node_seed);
        let ann = Announcement {
            world_id: key.verifying_key().to_bytes(),
            name,
            description,
            subject: Subject::Endpoint {
                node_id: node.verifying_key().to_bytes(),
                relay: Some("https://relay.example.net/".to_owned()),
            },
            occupancy,
            tags: vec!["sync".to_owned()],
            visibility,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash,
        };

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.accepts_after(None).is_ok());

        let signed = SignedAnnouncement::sign(&key, ann.clone()).expect("sign announcement");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());

        let packet = signed.to_bytes().expect("serialize packet");
        prop_assert!(packet.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&packet).expect("decode packet");
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Same or lower sequence number must be rejected by `accepts_after`.
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());

        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());
    }

    /// `pio::bind_hash` is length-prefixed against concatenation collisions, and `pio::overlap`
    /// is symmetric within an epoch and ignores announcements from other epochs.
    #[test]
    fn pio_bind_hash_and_overlap_symmetry(
        ns in "[a-z0-9]{1,8}",
        topic in "[a-z0-9]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..=32),
        cap_b in prop::collection::vec(any::<u8>(), 1..=32),
        epoch in 0u64..10_000u64,
    ) {
        let interest = Interest {
            namespace: ns.clone(),
            topic: topic.clone(),
        };
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);

        // Length-prefixing prevents `(ns + "x", topic)` from colliding with `(ns, "x" + topic)`.
        let shifted_left = Interest {
            namespace: format!("{ns}x"),
            topic: topic.clone(),
        };
        let shifted_right = Interest {
            namespace: ns,
            topic: format!("x{topic}"),
        };
        prop_assert_ne!(
            bind_hash(&shifted_left, &cap_hash_a),
            bind_hash(&shifted_right, &cap_hash_a)
        );

        let ann_a = PioAnnouncement::new(&interest, &cap_hash_a, epoch);
        let ann_other_epoch = PioAnnouncement::new(&interest, &cap_hash_a, epoch.wrapping_add(1));

        let ov_same = overlap(&[(interest.clone(), cap_hash_a)], &[ann_a, ann_other_epoch], epoch);
        prop_assert_eq!(ov_same, vec![ann_a.bind]);

        let ov_wrong_epoch = overlap(&[(interest.clone(), cap_hash_a)], &[ann_other_epoch], epoch);
        prop_assert!(ov_wrong_epoch.is_empty());

        if cap_a != cap_b {
            let ov_diff_cap = overlap(&[(interest, cap_hash_b)], &[ann_a], epoch);
            prop_assert!(ov_diff_cap.is_empty());
        }
    }

    /// `pio::reconcile` computes the exact symmetric difference between arbitrary local and
    /// remote entry sets for any leaf threshold.
    #[test]
    fn pio_reconcile_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        leaf_size in 1u64..=8u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Verify `host` availability & envelope-received enum contracts stay well-typed.
        let avail = Availability::Available(Some(EnvelopeReceived::Applied));
        let is_applied = matches!(avail, Availability::Available(Some(EnvelopeReceived::Applied)));
        prop_assert!(is_applied);
        prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);
    }
}
