//! Property-based tests for `pio`, `relay_gate`, and `log_sync`.
//!
//! Covers PIO bind-hash length-prefix injectivity, overlap symmetry and epoch
//! isolation, exact RBSR symmetric-difference reconciliation, `RelayGate`
//! authorization/dedupe/loop/cap ordering invariants, and `log_sync` constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn hex_pubkey(sk: &SigningKey) -> String {
    let mut out = String::with_capacity(64);
    for b in sk.verifying_key().to_bytes() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn pio_bind_hash_injectivity_and_overlap_symmetry(
        ns_a in "[a-z]{1,8}",
        mid in "[a-z]{1,4}",
        topic_b in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in any::<u64>(),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);

        // Length-prefixing prevents concatenation collisions between (ns, topic) splits.
        let i1 = Interest {
            namespace: ns_a.clone(),
            topic: format!("{mid}{topic_b}"),
        };
        let i2 = Interest {
            namespace: format!("{ns_a}{mid}"),
            topic: topic_b,
        };
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));

        // Symmetry and epoch isolation of overlap().
        let a_interests = vec![(i1.clone(), cap_hash_a), (i2.clone(), cap_hash_b)];
        let b_interests = vec![(i1.clone(), cap_hash_a)];
        let a_ann: Vec<PioAnnouncement> = a_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();
        let b_ann: Vec<PioAnnouncement> = b_interests
            .iter()
            .map(|(i, c)| PioAnnouncement::new(i, c, epoch))
            .collect();

        let ab = overlap(&a_interests, &b_ann, epoch);
        let ba = overlap(&b_interests, &a_ann, epoch);
        prop_assert_eq!(&ab, &ba);
        prop_assert!(ab.contains(&bind_hash(&i1, &cap_hash_a)));

        // Announcements from a different epoch never match.
        let wrong_epoch = overlap(&a_interests, &b_ann, epoch.wrapping_add(1));
        prop_assert!(wrong_epoch.is_empty());
    }

    #[test]
    fn pio_reconcile_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..8u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);

        // Identical sets always converge in exactly one root fingerprint round.
        let same = reconcile(&local, &local, leaf_size);
        prop_assert!(same.only_local.is_empty());
        prop_assert!(same.only_remote.is_empty());
        prop_assert_eq!(same.rounds, 1);
    }

    #[test]
    fn relay_gate_auth_dedupe_loop_and_cap_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z][a-z0-9_-]{1,15}",
        sequence in 0u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        at in 1u64..1_000_000u64,
        max_hops in 1usize..5usize,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_sk = signing_key(origin_seed);
        let relay_sk = signing_key(relay_seed);
        let origin_id = hex_pubkey(&origin_sk);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            &group,
            sequence,
            Vec::new(),
            "chat",
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .unwrap();
        let msg = RelayedMessage::new(env);

        // Unauthorized origin is refused before touching dedupe state.
        let mut deny_gate = RelayGate::with_max_hops(&relay_sk, AllowlistFrontier::new(), max_hops);
        prop_assert_eq!(
            deny_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_id.clone(),
                group: group.clone(),
            })
        );
        prop_assert_eq!(deny_gate.forwarded(), 0);

        // Authorized origin forwards once, appends one hop, and refuses duplicate and echo loop.
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &origin_id);
        let mut allow_gate = RelayGate::with_max_hops(&relay_sk, frontier.clone(), max_hops);

        let forwarded = match allow_gate.decide(&msg, at + 1) {
            GateDecision::Forward(f) => f,
            other => {
                prop_assert!(false, "expected Forward, got {other:?}");
                unreachable!()
            }
        };
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(allow_gate.forwarded(), 1);

        // Re-delivery of original envelope is refused as Duplicate.
        prop_assert_eq!(
            allow_gate.decide(&msg, at + 2),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // Echo carrying our own hop is refused as AlreadyInChain.
        prop_assert_eq!(
            allow_gate.decide(&forwarded, at + 3),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );

        // Gate with max_hops == 0 refuses with CapReached.
        let mut zero_cap_gate = RelayGate::with_max_hops(&relay_sk, frontier, 0);
        prop_assert_eq!(
            zero_cap_gate.decide(&msg, at + 1),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }
}

#[test]
fn log_sync_protocol_constants_and_tally_defaults() {
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert!(SYNC_ALPN.starts_with(b"/id-sync/"));
    assert!(SYNC_ALPN_V2.starts_with(b"/id-sync/"));
    assert!(SESSION_DEADLINE.as_secs() > 0);

    let tally = Tally::default();
    assert_eq!(tally.accepted, 0);
    assert_eq!(tally.duplicates, 0);
    assert_eq!(tally.held, 0);
    assert_eq!(tally.refused, 0);
    assert_eq!(tally.forks, 0);
    assert_eq!(tally.voided, 0);
}
