//! Property-based tests for `chained_message` (`ChainedEnvelope`, `RelayedMessage`,
//! `check_hop_chain`, `relay_refusal`, and `DedupeSet`)
//! (`id-sync` audit batch 20261223-010446, Rank 2).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_INLINE_CONTENT_BYTES, RelayRefusal,
    RelayedMessage, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn chained_envelope_signing_verifies_and_rejects_tampering_and_hop_mutation_does_not_change_id(
        origin_seed in any::<[u8; 32]>(),
        hop_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9_-]{1,24}",
        seq in any::<u64>(),
        at in any::<u64>(),
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let origin_key = signing_key(origin_seed);
        let hop_key = signing_key(hop_seed);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes },
            at,
        )
        .expect("valid chained envelope signs");
        prop_assert!(env.verify().is_ok());
        let id_before = env.message_id().expect("message_id hashes");

        // Appending a hop never alters the envelope's message_id.
        let mut relayed = RelayedMessage::new(env.clone());
        let hop = relayed.append_hop(&hop_key, at.saturating_add(1)).expect("hop appends");
        prop_assert_eq!(relayed.message_id().expect("relayed id"), id_before.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&id_before, &relayed.hops, 4).is_ok());

        // Relay already in chain is refused with AlreadyInChain.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hop.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Distinct relay at cap=1 is refused with CapReached.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "other-relay-not-in-chain", 1),
            Some(RelayRefusal::CapReached)
        );

        // Tampering with sequence breaks signature verification.
        let mut tampered = env;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn dedupe_set_enforces_fifo_eviction_and_zero_capacity_never_retains(
        origin_seed in any::<[u8; 32]>(),
        cap in 0usize..8,
        count in 1usize..20,
    ) {
        let key = signing_key(origin_seed);
        let envelopes: Vec<ChainedEnvelope> = (0..count)
            .map(|i| {
                ChainedEnvelope::signed(
                    &key,
                    "grp",
                    i as u64,
                    Vec::new(),
                    "durable",
                    ChainedContent::Inline {
                        bytes: vec![i as u8],
                    },
                    1_000 + i as u64,
                )
                .expect("envelope signs")
            })
            .collect();

        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        for env in &envelopes {
            let first = dedupe.observe(env).expect("observe succeeds");
            prop_assert!(first);
            let second = dedupe.observe(env).expect("duplicate observe succeeds");
            if cap == 0 {
                prop_assert!(second);
                prop_assert_eq!(dedupe.len(), 0);
                prop_assert_eq!(dedupe.evicted(), 0);
            } else {
                prop_assert!(!second);
                prop_assert!(dedupe.len() <= cap);
            }
        }

        if cap > 0 {
            let expected_evicted = count.saturating_sub(cap) as u64;
            prop_assert_eq!(dedupe.evicted(), expected_evicted);
            prop_assert_eq!(dedupe.len(), count.min(cap));

            // Oldest entries were evicted; newest `cap` entries remain retained.
            let split = count.saturating_sub(cap);
            for (idx, env) in envelopes.iter().enumerate() {
                let id = env.message_id().expect("id");
                prop_assert_eq!(dedupe.contains(&id), idx >= split);
            }
        }
    }
}

#[test]
fn chained_envelope_rejects_oversized_inline_content() {
    let key = signing_key([7u8; 32]);
    let res = ChainedEnvelope::signed(
        &key,
        "grp",
        1,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + 1],
        },
        10,
    );
    assert!(res.is_err());
}
