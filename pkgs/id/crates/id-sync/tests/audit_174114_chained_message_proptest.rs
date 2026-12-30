//! Property-based audit tests for `id_sync::chained_message` (Run 205).
//!
//! Covers envelope signing/verification, tamper sensitivity, structural bounds,
//! hop-chain isolation, hop-record message binding, cap/loop refusal, and
//! `DedupeSet` FIFO retention and fork separation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_ENTRIES, DEFAULT_MAX_HOPS, DedupeSet, HopRecord,
    MAX_HOPS, MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal,
    RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn key_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let first = chars.next().unwrap_or('0');
    let replacement = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(replacement);
    out.extend(chars);
    out
}

fn arb_nfc_token() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}"
}

fn arb_hex32() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|b| hex_encode(&b))
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=256).prop_map(|bytes| ChainedContent::Inline {
            bytes
        }),
        (arb_hex32(), any::<u64>()).prop_map(|(hash, size)| ChainedContent::Blob { hash, size }),
    ]
}

fn unique_predecessors(raw: Vec<[u8; 32]>) -> Vec<String> {
    let mut out = Vec::with_capacity(raw.len());
    for bytes in raw {
        let hex = hex_encode(&bytes);
        if !out.contains(&hex) {
            out.push(hex);
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn envelope_signed_verifies_and_json_roundtrips(
        seed in any::<[u8; 32]>(),
        group in arb_nfc_token(),
        sequence in any::<u64>(),
        raw_preds in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        class in arb_nfc_token(),
        content in arb_content(),
        at in any::<u64>(),
    ) {
        let key = signing_key(seed);
        let preds = unique_predecessors(raw_preds);
        let env = ChainedEnvelope::signed(&key, &group, sequence, preds, &class, content, at)
            .expect("valid inputs must sign");

        prop_assert_eq!(&env.origin, &key_hex(&key));
        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let msg_id = env.message_id().expect("message_id");
        prop_assert_eq!(msg_id.len(), 64);
        prop_assert!(msg_id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let json = serde_json::to_vec(&env).expect("serialize envelope");
        let decoded: ChainedEnvelope = serde_json::from_slice(&json).expect("deserialize envelope");
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().expect("decoded id"), msg_id);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn envelope_tampering_breaks_verification(
        seed in any::<[u8; 32]>(),
        group in arb_nfc_token(),
        sequence in any::<u64>(),
        class in arb_nfc_token(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        at in any::<u64>(),
    ) {
        let key = signing_key(seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .expect("sign");

        let mut bad_seq = env.clone();
        bad_seq.sequence = bad_seq.sequence.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_at = env.clone();
        bad_at.at = bad_at.at.wrapping_add(1);
        prop_assert!(bad_at.verify().is_err());

        let mut bad_sig = env.clone();
        bad_sig.signature = flip_first_hex_nibble(&bad_sig.signature);
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_class = env;
        bad_class.class = if bad_class.class == "x" {
            String::from("y")
        } else {
            String::from("x")
        };
        prop_assert!(bad_class.verify().is_err());
    }

    #[test]
    fn envelope_rejects_structural_bounds(
        seed in any::<[u8; 32]>(),
        dup_bytes in any::<[u8; 32]>(),
        sequence in any::<u64>(),
        at in any::<u64>(),
    ) {
        let key = signing_key(seed);
        let inline_empty = || ChainedContent::Inline { bytes: Vec::new() };

        // Empty and over-bound text fields
        prop_assert!(ChainedEnvelope::signed(&key, "", sequence, vec![], "durable", inline_empty(), at).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", sequence, vec![], "", inline_empty(), at).is_err());
        let too_long = "a".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(ChainedEnvelope::signed(&key, &too_long, sequence, vec![], "durable", inline_empty(), at).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", sequence, vec![], &too_long, inline_empty(), at).is_err());

        // Non-NFC text (decomposed 'e' + combining acute). Hoisted out of
        // prop_assert!: its format-string expansion would parse the
        // unicode-escape braces. Production rejects non-NFC group/class
        // text in validate_text (chained_message.rs:636-646), called by
        // ChainedEnvelope::signed via validate (chained_message.rs:156-178).
        let decomposed = "e\u{0301}";
        prop_assert!(ChainedEnvelope::signed(&key, decomposed, sequence, vec![], "durable", inline_empty(), at).is_err());
        prop_assert!(ChainedEnvelope::signed(&key, "grp", sequence, vec![], decomposed, inline_empty(), at).is_err());

        // Duplicate and over-bound predecessors
        let dup_hex = hex_encode(&dup_bytes);
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            sequence,
            vec![dup_hex.clone(), dup_hex],
            "durable",
            inline_empty(),
            at,
        )
        .is_err());

        let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|idx| {
                let mut buf = [0_u8; 32];
                let idx_bytes = idx.to_le_bytes();
                buf[..idx_bytes.len()].copy_from_slice(&idx_bytes);
                hex_encode(&buf)
            })
            .collect();
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            sequence,
            too_many_preds,
            "durable",
            inline_empty(),
            at,
        )
        .is_err());

        // Over-bound inline content and malformed blob hash. Content
        // values hoisted out of prop_assert!: its format-string expansion
        // would parse the struct-literal braces. Production bounds inline
        // bytes and blob-hash shape in validate
        // (chained_message.rs:222-233).
        let over_bound_inline = ChainedContent::Inline {
            bytes: vec![0_u8; MAX_INLINE_CONTENT_BYTES + 1],
        };
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            sequence,
            vec![],
            "durable",
            over_bound_inline,
            at,
        )
        .is_err());
        let malformed_blob = ChainedContent::Blob {
            hash: String::from("not-a-blake3-hash"),
            size: 12,
        };
        prop_assert!(ChainedEnvelope::signed(
            &key,
            "grp",
            sequence,
            vec![],
            "durable",
            malformed_blob,
            at,
        )
        .is_err());
    }

    #[test]
    fn relayed_message_envelope_invariant_under_hops_and_cap_enforced(
        origin_seed in any::<[u8; 32]>(),
        base_relay_tag in 1_u8..=200_u8,
        hop_count in 0_usize..=DEFAULT_MAX_HOPS,
        at in any::<u64>(),
    ) {
        let origin_key = signing_key(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "group-alpha",
            1,
            vec![],
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            at,
        )
        .expect("sign origin");
        let direct_id = env.message_id().expect("direct id");

        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.check_hops().is_ok());

        let mut relay_keys = Vec::with_capacity(DEFAULT_MAX_HOPS + 1);
        for offset in 0..=DEFAULT_MAX_HOPS {
            let mut s = [0_u8; 32];
            s[0] = base_relay_tag.wrapping_add(u8::try_from(offset).unwrap());
            s[31] = u8::try_from(offset + 1).unwrap();
            relay_keys.push(signing_key(s));
        }

        for (i, rkey) in relay_keys.iter().take(hop_count).enumerate() {
            let rhex = key_hex(rkey);
            prop_assert!(!chain_contains_relay(&relayed.hops, &rhex));
            prop_assert_eq!(relay_refusal(&relayed.hops, &rhex, DEFAULT_MAX_HOPS), None);

            let ts = at.saturating_add(u64::try_from(i + 1).unwrap());
            let record = relayed.append_hop(rkey, ts).expect("append hop");
            prop_assert_eq!(record.relay, rhex);
            prop_assert!(chain_contains_relay(&relayed.hops, &key_hex(rkey)));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &key_hex(rkey), DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
            // Re-appending an already-present relay must fail
            prop_assert!(relayed.append_hop(rkey, ts.saturating_add(1)).is_err());
        }

        // By-reference compare: MessageId is String (non-Copy,
        // chained_message.rs:70), returned by RelayedMessage::message_id
        // (chained_message.rs:408-410); direct_id is reused below.
        let relayed_id = relayed.message_id().expect("relayed id");
        prop_assert_eq!(&relayed_id, &direct_id);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        if hop_count == DEFAULT_MAX_HOPS {
            let extra = &relay_keys[DEFAULT_MAX_HOPS];
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &key_hex(extra), DEFAULT_MAX_HOPS),
                Some(RelayRefusal::CapReached)
            );
            prop_assert!(relayed.append_hop(extra, at.saturating_add(99)).is_err());
        }

        // Corrupting a hop record breaks check_hops() but never verify_envelope() or message_id()
        if let Some(first_hop) = relayed.hops.first_mut() {
            first_hop.signature = flip_first_hex_nibble(&first_hop.signature);
            prop_assert!(relayed.check_hops().is_err());
            prop_assert!(relayed.verify_envelope().is_ok());
            let corrupt_hop_id = relayed.message_id().expect("id after corrupt hop");
            prop_assert_eq!(&corrupt_hop_id, &direct_id);
        }

        // Stripping hops leaves envelope validity and message_id intact
        relayed.hops.clear();
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        let stripped_id = relayed.message_id().expect("id after strip");
        prop_assert_eq!(&stripped_id, &direct_id);
    }

    #[test]
    fn hop_record_binds_to_message_id_and_rejects_self_hop(
        relay_seed in any::<[u8; 32]>(),
        msg_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        received_at in any::<u64>(),
    ) {
        prop_assume!(msg_bytes != other_bytes);
        let key = signing_key(relay_seed);
        let rhex = key_hex(&key);
        let msg_id = hex_encode(&msg_bytes);
        let other_id = hex_encode(&other_bytes);

        // Self-hop must be rejected at signing time
        prop_assert!(HopRecord::signed(&key, &msg_id, Some(&rhex), received_at).is_err());

        let hop = HopRecord::signed(&key, &msg_id, None, received_at).expect("valid hop");
        prop_assert!(hop.verify(&msg_id).is_ok());
        prop_assert!(hop.verify(&other_id).is_err());
        prop_assert!(check_hop_chain(&msg_id, std::slice::from_ref(&hop), 1).is_ok());
        prop_assert!(check_hop_chain(&msg_id, std::slice::from_ref(&hop), 0).is_err());
    }

    #[test]
    fn dedupe_set_fifo_eviction_and_fork_separation(
        origin_seed in any::<[u8; 32]>(),
        cap in 1_usize..=8_usize,
        events in prop::collection::vec(0_u8..12_u8, 1..=48),
    ) {
        prop_assert!(MAX_HOPS >= DEFAULT_MAX_HOPS);
        prop_assert_eq!(DedupeSet::new().capacity(), DEFAULT_MAX_ENTRIES);

        let key = signing_key(origin_seed);
        let envelopes: Vec<ChainedEnvelope> = (0_u8..12_u8)
            .map(|i| {
                ChainedEnvelope::signed(
                    &key,
                    "grp",
                    1, // same sequence — distinct content/at represent forks
                    vec![],
                    "durable",
                    ChainedContent::Inline { bytes: vec![i] },
                    u64::from(i),
                )
                .expect("sign fork")
            })
            .collect();

        // Zero-capacity set never retains or evicts
        let mut zero_set = DedupeSet::with_capacity(0);
        for &idx in &events {
            let env = &envelopes[usize::from(idx)];
            prop_assert!(zero_set.observe(env).expect("observe cap 0"));
            prop_assert!(zero_set.is_empty());
            prop_assert_eq!(zero_set.len(), 0);
            prop_assert_eq!(zero_set.evicted(), 0);
        }

        // Bounded FIFO model equivalence
        let mut dedupe = DedupeSet::with_capacity(cap);
        let mut model: VecDeque<String> = VecDeque::new();
        let mut expected_evicted = 0_u64;

        for &idx in &events {
            let env = &envelopes[usize::from(idx)];
            let id = env.message_id().expect("id");
            let was_new = dedupe.observe(env).expect("observe");
            let model_has = model.contains(&id);

            prop_assert_eq!(was_new, !model_has);
            if !model_has {
                if model.len() >= cap {
                    model.pop_front();
                    expected_evicted = expected_evicted.saturating_add(1);
                }
                model.push_back(id.clone());
            }

            prop_assert_eq!(dedupe.len(), model.len());
            prop_assert!(dedupe.len() <= cap);
            prop_assert_eq!(dedupe.evicted(), expected_evicted);
            prop_assert_eq!(dedupe.capacity(), cap);
            for retained in &model {
                prop_assert!(dedupe.contains(retained));
            }
        }
    }
}
