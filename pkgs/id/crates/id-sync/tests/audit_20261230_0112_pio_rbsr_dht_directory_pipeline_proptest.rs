//! Property-based tests for `id-sync` Private Interest Overlap (PIO),
//! range-based set reconciliation (RBSR), and opt-in mainline DHT policy &
//! public service directory validation (`pio`, `dht`, `dht::directory`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{ALPN, Directory, MAX_PEERS, validate};
use id_sync::pio::{
    Fingerprint, Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_interest() -> impl Strategy<Value = Interest> {
    ("[a-z0-9_-]{0,16}", "[a-z0-9_-]{0,16}").prop_map(|(namespace, topic)| Interest {
        namespace,
        topic,
    })
}

fn arb_valid_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("room"),
        Just("server"),
        Just("peer"),
        Just("presence"),
        Just("board"),
        Just("replay"),
    ]
}

fn arb_valid_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn arb_valid_selector() -> impl Strategy<Value = String> {
    (arb_valid_kind(), arb_valid_name()).prop_map(|(kind, name)| format!("{kind}:{name}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn pio_overlap_is_symmetric_sorted_deduped_and_epoch_isolated(
        shared_pairs in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..24)), 0..6),
        only_a in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..24)), 0..4),
        only_b in prop::collection::vec((arb_interest(), prop::collection::vec(any::<u8>(), 0..24)), 0..4),
        epoch in 0u64..1_000_000,
    ) {
        let mut a_interests: Vec<(Interest, [u8; 32])> = Vec::new();
        let mut b_interests: Vec<(Interest, [u8; 32])> = Vec::new();

        for (interest, cap) in &shared_pairs {
            let cap_hash = read_cap_hash(cap);
            a_interests.push((interest.clone(), cap_hash));
            // Duplicate shared entry to verify deduplication in overlap output.
            a_interests.push((interest.clone(), cap_hash));
            b_interests.push((interest.clone(), cap_hash));
        }
        for (interest, cap) in &only_a {
            a_interests.push((interest.clone(), read_cap_hash(cap)));
        }
        for (interest, cap) in &only_b {
            b_interests.push((interest.clone(), read_cap_hash(cap)));
        }

        let a_announcements: Vec<PioAnnouncement> = a_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let b_announcements: Vec<PioAnnouncement> = b_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&a_interests, &b_announcements, epoch);
        let ba = overlap(&b_interests, &a_announcements, epoch);

        // Symmetry: both peers learn the exact same overlapping bind hashes.
        prop_assert_eq!(&ab, &ba);

        // Strictly sorted and deduplicated.
        for win in ab.windows(2) {
            prop_assert!(win[0] < win[1]);
        }

        // Every shared (interest, cap) must appear in the overlap.
        for (interest, cap) in &shared_pairs {
            let expected = bind_hash(interest, &read_cap_hash(cap));
            prop_assert!(ab.contains(&expected));
        }

        // Different epoch isolates announcements completely.
        let other_epoch = epoch.wrapping_add(1);
        let cross_epoch = overlap(&a_interests, &b_announcements, other_epoch);
        prop_assert!(cross_epoch.is_empty());
    }

    #[test]
    fn pio_bind_hash_prevents_concatenation_and_capability_collisions(
        prefix in "[a-z]{1,8}",
        mid in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let i1 = Interest {
            namespace: format!("{prefix}{mid}"),
            topic: suffix.clone(),
        };
        let i2 = Interest {
            namespace: prefix,
            topic: format!("{mid}{suffix}"),
        };
        let cap_hash_a = read_cap_hash(&cap_a);
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));

        if cap_a != cap_b {
            let cap_hash_b = read_cap_hash(&cap_b);
            prop_assert_ne!(cap_hash_a, cap_hash_b);
            prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i1, &cap_hash_b));
        }
    }

    #[test]
    fn rbsr_reconcile_computes_exact_symmetric_difference_across_leaf_sizes(
        local_vec in prop::collection::vec(arb_bytes32(), 0..24),
        remote_vec in prop::collection::vec(arb_bytes32(), 0..24),
        leaf_a in 1u64..16,
        leaf_b in 1u64..32,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        let rec_a = reconcile(&local, &remote, leaf_a);
        let rec_b = reconcile(&local, &remote, leaf_b);
        let rec_rev = reconcile(&remote, &local, leaf_a);

        // Exact symmetric difference regardless of leaf_size.
        prop_assert_eq!(&rec_a.only_local, &expected_only_local);
        prop_assert_eq!(&rec_a.only_remote, &expected_only_remote);
        prop_assert_eq!(&rec_b.only_local, &expected_only_local);
        prop_assert_eq!(&rec_b.only_remote, &expected_only_remote);

        // Symmetry when swapping local and remote.
        prop_assert_eq!(&rec_rev.only_local, &expected_only_remote);
        prop_assert_eq!(&rec_rev.only_remote, &expected_only_local);

        // At least the root fingerprint comparison round always runs.
        prop_assert!(rec_a.rounds >= 1);

        // Self-reconciliation always finishes in 1 round with empty diffs.
        let rec_self = reconcile(&local, &local, leaf_a);
        prop_assert!(rec_self.only_local.is_empty());
        prop_assert!(rec_self.only_remote.is_empty());
        prop_assert_eq!(rec_self.rounds, 1);

        // Empty fingerprint constant invariant.
        prop_assert_eq!(Fingerprint::EMPTY.count, 0);
        prop_assert_eq!(Fingerprint::EMPTY.xor, [0u8; 32]);
    }

    #[test]
    fn dht_policy_mode_predicates_and_sorted_opted_in_worlds(
        worlds in prop::collection::vec("[a-z0-9_-]{1,12}", 0..12),
        probe in "[a-z0-9_-]{1,12}",
        server_enabled in any::<bool>(),
    ) {
        let server_policy = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(server_policy.is_on(), server_enabled);
        prop_assert_eq!(server_policy.is_off(), !server_enabled);
        prop_assert_eq!(server_policy.is_server_wide(), server_enabled);
        prop_assert_eq!(server_policy.opted_in_count(), 0);
        prop_assert!(!server_policy.has_opted_in_world(&probe));
        prop_assert_eq!(server_policy.opted_in().count(), 0);

        let world_policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let unique: BTreeSet<String> = worlds.into_iter().collect();

        if unique.is_empty() {
            prop_assert!(world_policy.is_off());
            prop_assert!(!world_policy.is_on());
            prop_assert_eq!(world_policy.opted_in_count(), 0);
        } else {
            prop_assert!(world_policy.is_on());
            prop_assert!(!world_policy.is_off());
            prop_assert!(!world_policy.is_server_wide());
            prop_assert_eq!(world_policy.opted_in_count(), unique.len());
            prop_assert_eq!(world_policy.has_opted_in_world(&probe), unique.contains(&probe));

            let listed: Vec<&str> = world_policy.opted_in().collect();
            let expected: Vec<&str> = unique.iter().map(String::as_str).collect();
            prop_assert_eq!(listed, expected);
        }
    }

    #[test]
    fn dht_directory_selector_validation_and_capacity_bounds(
        valid_selectors in prop::collection::vec(arb_valid_selector(), 1..=32),
        bad_kind in "[a-z]{1,8}".prop_filter(
            "must not be a known kind",
            |k| !matches!(k.as_str(), "room" | "server" | "peer" | "presence" | "board" | "replay")
        ),
        bad_name_upper in "[A-Z][a-z0-9]{0,12}",
        overlong_name in "[a-z0-9]{65,80}",
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        for sel in &valid_selectors {
            prop_assert!(validate(sel).is_ok());
        }
        prop_assert!(Directory::new(valid_selectors.clone()).is_ok());

        // Empty list and >32 entries are rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());
        let mut too_many = Vec::with_capacity(33);
        for i in 0..33 {
            too_many.push(format!("room:svc-{i}"));
        }
        prop_assert!(Directory::new(too_many).is_err());

        // Invalid kinds, missing colons, uppercase chars, empty names, and >64-byte names fail closed.
        { let candidate = format!("{bad_kind}:valid"); prop_assert!(validate(&candidate).is_err()); }
        prop_assert!(validate("room").is_err());
        prop_assert!(validate("room:").is_err());
        { let candidate = format!("room:{bad_name_upper}"); prop_assert!(validate(&candidate).is_err()); }
        { let candidate = format!("room:{overlong_name}"); prop_assert!(validate(&candidate).is_err()); }
        prop_assert!(validate("room:bad/path").is_err());
        prop_assert!(validate("room:bad space").is_err());
    }
}
