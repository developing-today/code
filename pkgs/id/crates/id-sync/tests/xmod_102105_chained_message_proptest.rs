//! Property-based tests for `id_sync::chained_message`
//! (Refs #2036, #3796).
//!
//! Covers envelope signing, verification, JSON round-trips, tamper rejection,
//! structural bounds, hop-chain independence from envelope validity and
//! message ID, hop-cap/loop/transplant detection, and `DedupeSet` FIFO
//! eviction and fork preservation invariants.

use std::collections::VecDeque;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_INLINE_CONTENT_BYTES,
    MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayRefusal, RelayedMessage, chain_contains_relay,
    check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

fn nfc_ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.-]{1,20}"
}

fn hex32_from_tag(tag: u64) -> String {
    let mut buf = [0u8; 32];
    buf[..8].copy_from_slice(&tag.to_be_bytes());
    buf[8] = 0xA5;
    hex_bytes(&buf)
}

proptest! {
    #[test]
    fn prop_envelope_sign_verify_json_roundtrip_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        group in nfc_ident_strategy(),
        class in nfc_ident_strategy(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        pred_count in 0usize..=4,
        use_blob in any::<bool>(),
        inline_bytes in prop::collection::vec(any::<u8>(), 0..=256),
        blob_hash_bytes in any::<[u8; 32]>(),
        blob_size in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let predecessors: Vec<String> = (0..pred_count)
            .map(|i| hex32_from_tag(u64::try_from(i).unwrap_or(0).saturating_add(1)))
            .collect();
        let content = if use_blob {
            ChainedContent::Blob {
                hash: hex_bytes(&blob_hash_bytes),
                size: blob_size,
            }
        } else {
            ChainedContent::Inline {
                bytes: inline_bytes,
            }
        };

        let signed = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            predecessors,
            &class,
            content,
            at,
        );
        prop_assert!(signed.is_ok());
        if let Ok(env) = signed {
            prop_assert!(env.verify().is_ok());
            let id1 = env.message_id();
            let id2 = env.message_id();
            prop_assert!(id1.is_ok());
            prop_assert_eq!(id1.as_ref().ok(), id2.as_ref().ok());
            if let Ok(ref id) = id1 {
                prop_assert_eq!(id.len(), 64);
                prop_assert!(id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            }

            let json = serde_json::to_string(&env);
            prop_assert!(json.is_ok());
            if let Ok(encoded) = json {
                let decoded = serde_json::from_str::<ChainedEnvelope>(&encoded);
                prop_assert!(decoded.is_ok());
                if let Ok(rt) = decoded {
                    prop_assert_eq!(&rt, &env);
                    prop_assert_eq!(rt.message_id().ok(), id1.ok());
                }
            }

            // Tampering any signed field must fail verification.
            let mut tampered_seq = env.clone();
            tampered_seq.sequence = tampered_seq.sequence.wrapping_add(1);
            prop_assert!(tampered_seq.verify().is_err());

            let mut tampered_at = env.clone();
            tampered_at.at = tampered_at.at.wrapping_add(1);
            prop_assert!(tampered_at.verify().is_err());

            let mut tampered_class = env;
            tampered_class.class.push('x');
            prop_assert!(tampered_class.verify().is_err());
        }
    }

    #[test]
    fn prop_envelope_structural_bounds_and_duplicate_predecessor_rejection(
        key_seed in any::<[u8; 32]>(),
        extra in 1usize..=32,
        dup_tag in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let ok_content = || ChainedContent::Inline {
            bytes: b"ok".to_vec(),
        };

        // Empty or over-bound group / class.
        prop_assert!(
            ChainedEnvelope::signed(&key, "", 0, Vec::new(), "durable", ok_content(), 1).is_err()
        );
        let long_text = "a".repeat(MAX_TEXT_BYTES.saturating_add(extra));
        prop_assert!(
            ChainedEnvelope::signed(&key, &long_text, 0, Vec::new(), "durable", ok_content(), 1)
                .is_err()
        );
        prop_assert!(
            ChainedEnvelope::signed(&key, "group-1", 0, Vec::new(), "", ok_content(), 1).is_err()
        );
        prop_assert!(
            ChainedEnvelope::signed(&key, "group-1", 0, Vec::new(), &long_text, ok_content(), 1)
                .is_err()
        );

        // Over-bound inline bytes.
        let big_inline = ChainedContent::Inline {
            bytes: vec![0x42; MAX_INLINE_CONTENT_BYTES.saturating_add(extra)],
        };
        prop_assert!(
            ChainedEnvelope::signed(&key, "group-1", 0, Vec::new(), "durable", big_inline, 1)
                .is_err()
        );

        // Too many predecessors.
        let too_many: Vec<String> = (0..=MAX_PREDECESSORS)
            .map(|i| hex32_from_tag(u64::try_from(i).unwrap_or(0)))
            .collect();
        prop_assert!(
            ChainedEnvelope::signed(&key, "group-1", 0, too_many, "durable", ok_content(), 1)
                .is_err()
        );

        // Duplicate predecessor.
        let dup_id = hex32_from_tag(dup_tag);
        prop_assert!(
            ChainedEnvelope::signed(
                &key,
                "group-1",
                0,
                vec![dup_id.clone(), dup_id],
                "durable",
                ok_content(),
                1,
            )
            .is_err()
        );

        // Malformed blob hash.
        let bad_blob = ChainedContent::Blob {
            hash: "abcd".to_owned(),
            size: 16,
        };
        prop_assert!(
            ChainedEnvelope::signed(&key, "group-1", 0, Vec::new(), "durable", bad_blob, 1)
                .is_err()
        );
    }

    #[test]
    fn prop_hop_chain_never_changes_message_id_or_envelope_validity(
        origin_seed in any::<[u8; 32]>(),
        hop_count in 1usize..=DEFAULT_MAX_HOPS,
        base_ts in 0u64..=1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env_res = ChainedEnvelope::signed(
            &origin_key,
            "group-hop",
            7,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: b"payload".to_vec(),
            },
            base_ts,
        );
        prop_assert!(env_res.is_ok());
        if let Ok(env) = env_res {
            let direct = RelayedMessage::new(env.clone());
            let direct_id = direct.message_id().ok();
            let mut relayed = RelayedMessage::new(env);

            let mut relay_keys = Vec::new();
            for i in 0..hop_count {
                let mut seed = [0u8; 32];
                seed[0] = u8::try_from(i.saturating_add(1)).unwrap_or(1);
                seed[1] = 0xE1;
                let rk = SigningKey::from_bytes(&seed);
                let ts = base_ts.saturating_add(u64::try_from(i.saturating_add(1)).unwrap_or(1));
                prop_assert!(relayed.append_hop(&rk, ts).is_ok());
                prop_assert_eq!(relayed.message_id().ok(), direct_id.clone());
                prop_assert!(relayed.verify_envelope().is_ok());
                prop_assert!(relayed.check_hops().is_ok());
                relay_keys.push(rk);
            }

            // Re-appending any already-present relay must be refused as AlreadyInChain.
            let first_relay_id = hex_bytes(&relay_keys[0].verifying_key().to_bytes());
            prop_assert!(chain_contains_relay(&relayed.hops, &first_relay_id));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &first_relay_id, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
            prop_assert!(relayed.append_hop(&relay_keys[0], base_ts.saturating_add(99)).is_err());

            // Corrupting a hop breaks check_hops but never verify_envelope or message_id.
            let mut corrupted = relayed;
            corrupted.hops[0].received_at = corrupted.hops[0].received_at.wrapping_add(1);
            prop_assert!(corrupted.check_hops().is_err());
            prop_assert!(corrupted.verify_envelope().is_ok());
            prop_assert_eq!(corrupted.message_id().ok(), direct_id);
        }
    }

    #[test]
    fn prop_hop_chain_cap_enforcement_and_transplant_rejection(
        seq_a in any::<u64>(),
        base_ts in 0u64..=1_000_000,
    ) {
        let seq_b = seq_a.wrapping_add(1);
        let origin_key = SigningKey::from_bytes(&[0x11; 32]);
        let env_a = ChainedEnvelope::signed(
            &origin_key,
            "group-cap",
            seq_a,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"a".to_vec() },
            base_ts,
        );
        let env_b = ChainedEnvelope::signed(
            &origin_key,
            "group-cap",
            seq_b,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"b".to_vec() },
            base_ts,
        );
        prop_assert!(env_a.is_ok() && env_b.is_ok());
        if let (Ok(ea), Ok(eb)) = (env_a, env_b) {
            let id_a = ea.message_id().ok();
            let id_b = eb.message_id().ok();
            prop_assert_ne!(&id_a, &id_b);

            let mut relayed = RelayedMessage::new(ea);
            for i in 0..DEFAULT_MAX_HOPS {
                let mut seed = [0u8; 32];
                seed[0] = u8::try_from(i.saturating_add(10)).unwrap_or(10);
                let rk = SigningKey::from_bytes(&seed);
                prop_assert!(
                    relayed
                        .append_hop(&rk, base_ts.saturating_add(u64::try_from(i).unwrap_or(0)))
                        .is_ok()
                );
            }

            let extra_key = SigningKey::from_bytes(&[0x99; 32]);
            let extra_id = hex_bytes(&extra_key.verifying_key().to_bytes());
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &extra_id, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::CapReached)
            );
            prop_assert!(relayed.append_hop(&extra_key, base_ts.saturating_add(50)).is_err());
            prop_assert_eq!(relayed.hops.len(), DEFAULT_MAX_HOPS);

            if let (Some(a_str), Some(b_str)) = (id_a, id_b) {
                prop_assert!(check_hop_chain(&a_str, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());
                prop_assert!(
                    check_hop_chain(&a_str, &relayed.hops, DEFAULT_MAX_HOPS.saturating_sub(1))
                        .is_err()
                );
                // Transplanting hops onto another message ID must fail.
                prop_assert!(check_hop_chain(&b_str, &relayed.hops, DEFAULT_MAX_HOPS).is_err());
            }
        }
    }

    #[test]
    fn prop_dedupe_set_fifo_eviction_and_fork_preservation(
        cap in 0usize..=6,
        msg_count in 1usize..=14,
    ) {
        let key = SigningKey::from_bytes(&[0x33; 32]);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        let mut oracle: VecDeque<String> = VecDeque::new();
        let mut expected_evicted = 0u64;

        for idx in 0..msg_count {
            let seq = u64::try_from(idx).unwrap_or(0);
            let env_res = ChainedEnvelope::signed(
                &key,
                "group-dedupe",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: seq.to_be_bytes().to_vec(),
                },
                1_000,
            );
            prop_assert!(env_res.is_ok());
            if let Ok(env) = env_res {
                let id_res = env.message_id();
                prop_assert!(id_res.is_ok());
                if let Ok(id) = id_res {
                    prop_assert_eq!(dedupe.observe(&env).ok(), Some(true));

                    if cap == 0 {
                        // Zero-capacity never retains or evicts.
                        prop_assert_eq!(dedupe.observe(&env).ok(), Some(true));
                        prop_assert_eq!(dedupe.len(), 0);
                        prop_assert_eq!(dedupe.evicted(), 0);
                        prop_assert!(!dedupe.contains(&id));
                    } else {
                        while oracle.len() >= cap {
                            if let Some(evicted_id) = oracle.pop_front() {
                                expected_evicted = expected_evicted.saturating_add(1);
                                prop_assert!(!dedupe.contains(&evicted_id));
                            }
                        }
                        oracle.push_back(id.clone());

                        // Immediate duplicate hit is suppressed and never evicts.
                        prop_assert_eq!(dedupe.observe(&env).ok(), Some(false));
                        prop_assert_eq!(dedupe.len(), oracle.len());
                        prop_assert_eq!(dedupe.evicted(), expected_evicted);
                        for retained in &oracle {
                            prop_assert!(dedupe.contains(retained));
                        }
                    }
                }
            }
        }
    }
}
