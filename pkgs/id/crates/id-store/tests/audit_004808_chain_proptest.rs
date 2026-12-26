//! Property-based tests for `id_store::chain` header signing, canonical CBOR
//! decoding, causal frontier bounds, and multi-byte chat chunking
//! (Refs #7849, #5870, #5526, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::HashSet;

use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use id_store::chat::{CHAT_MESSAGE_KIND, ChatMessage};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn base_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
    ChainExt {
        kind,
        group,
        after,
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    }
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(|bytes| Hash::digest(&bytes))
}

fn arb_generic_kind() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,31}".prop_map(|suffix| format!("custom.{suffix}"))
}

fn arb_unique_after(max_len: usize) -> impl Strategy<Value = Vec<Hash>> {
    prop::collection::vec(arb_hash(), 0..=max_len).prop_map(|hashes| {
        let mut seen = HashSet::with_capacity(hashes.len());
        hashes.into_iter().filter(|h| seen.insert(*h)).collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn sign_and_decode_round_trip_generic_kind_and_causal_frontier(
        key_bytes in any::<[u8; 32]>(),
        kind in arb_generic_kind(),
        group in prop::option::of(arb_hash()),
        after in arb_unique_after(MAX_AFTER),
        seq_num in 0u32..16,
        backlink_seed in arb_hash(),
        body in prop::option::of(prop::collection::vec(any::<u8>(), 0..128)),
        flip_idx in any::<usize>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let backlink = if seq_num == 0 { None } else { Some(backlink_seed) };
        let ext = base_ext(kind, group, after);

        let signed = sign(&key, seq_num, backlink, body.as_deref(), ext.clone())
            .expect("valid generic header must sign");
        prop_assert_eq!(signed.id, Hash::digest(&signed.bytes));
        prop_assert_eq!(&signed.header.extensions, &ext);

        let decoded = decode(&signed.bytes).expect("signed canonical bytes must decode");
        prop_assert_eq!(&decoded, &signed);

        // Flipping any single bit in the encoded header bytes must be rejected
        // by canonical CBOR validation or strict Ed25519 signature verification.
        let mut tampered = decoded.bytes;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(decode(&tampered).is_err());
    }

    #[test]
    fn validate_rejects_after_overflow_duplicates_and_kind_bounds(
        overflow in (MAX_AFTER + 1)..=(MAX_AFTER + 8),
        dup_hash in arb_hash(),
        extra_kind_bytes in 1usize..=24,
    ) {
        let too_many: Vec<Hash> = (0..overflow)
            .map(|i| Hash::digest(&i.to_le_bytes()))
            .collect();
        let ext_many = base_ext("custom.ok".to_owned(), None, too_many);
        prop_assert!(matches!(
            ext_many.validate(),
            Err(ChainError::TooManyAfter(n)) if n == overflow
        ));

        let ext_dup = base_ext("custom.ok".to_owned(), None, vec![dup_hash, dup_hash]);
        prop_assert!(matches!(ext_dup.validate(), Err(ChainError::DuplicateAfter)));

        let ext_empty = base_ext(String::new(), None, Vec::new());
        prop_assert!(matches!(ext_empty.validate(), Err(ChainError::KindLength(0))));

        let long_kind = "k".repeat(MAX_KIND_BYTES + extra_kind_bytes);
        let ext_long = base_ext(long_kind, None, Vec::new());
        prop_assert!(matches!(
            ext_long.validate(),
            Err(ChainError::KindLength(len)) if len == MAX_KIND_BYTES + extra_kind_bytes
        ));

        // Decomposed "e\u{0301}" is NFD, not NFC.
        let ext_nfd = base_ext("custom.e\u{0301}".to_owned(), None, Vec::new());
        prop_assert!(matches!(ext_nfd.validate(), Err(ChainError::KindNotNfc)));
    }

    #[test]
    fn sign_enforces_seq_num_backlink_invariant(
        key_bytes in any::<[u8; 32]>(),
        nonzero_seq in 1u32..1000,
        backlink in arb_hash(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ext = base_ext("custom.seq".to_owned(), None, Vec::new());

        let err_zero = sign(&key, 0, Some(backlink), None, ext.clone());
        prop_assert!(matches!(err_zero, Err(ChainError::UnexpectedBacklink)));

        let err_missing = sign(&key, nonzero_seq, None, None, ext);
        prop_assert!(matches!(
            err_missing,
            Err(ChainError::MissingBacklink(seq)) if seq == nonzero_seq
        ));
    }

    #[test]
    fn chat_message_chunking_round_trips_across_512_byte_multibyte_boundaries(
        key_bytes in any::<[u8; 32]>(),
        units in prop::collection::vec(
            prop_oneof![Just("a"), Just("\u{00e9}"), Just("\u{65e5}"), Just("\u{1f680}")],
            160..420,
        ),
    ) {
        let raw_text: String = units.into_iter().collect();
        // Keep within ChatMessage's 2,048-byte limit while exceeding 512 bytes.
        let mut bounded = String::new();
        for ch in raw_text.chars() {
            if bounded.len() + ch.len_utf8() > 1900 {
                break;
            }
            bounded.push(ch);
        }
        prop_assume!(bounded.len() > 512);

        let message = ChatMessage::new(&bounded, Vec::new()).expect("valid NFC chat text");
        let mut ext = base_ext(CHAT_MESSAGE_KIND.to_owned(), Some(Hash::digest(b"grp")), Vec::new());
        ext.chat = Some(message.clone());

        let key = SigningKey::from_bytes(&key_bytes);
        let signed = sign(&key, 0, None, None, ext).expect("chunked chat header must sign");
        let decoded = decode(&signed.bytes).expect("chunked chat header must decode");
        prop_assert_eq!(decoded.header.extensions.chat, Some(message));
    }

    #[test]
    fn decode_rejects_truncated_and_arbitrary_bytes_without_panicking(
        key_bytes in any::<[u8; 32]>(),
        junk in prop::collection::vec(any::<u8>(), 0..128),
        cut_ratio in 0usize..100,
    ) {
        let _ = decode(&junk);

        let key = SigningKey::from_bytes(&key_bytes);
        let ext = base_ext("custom.trunc".to_owned(), None, Vec::new());
        let signed = sign(&key, 0, None, None, ext).expect("valid sign");
        let cut = (signed.bytes.len().saturating_sub(1) * cut_ratio) / 100;
        prop_assert!(decode(&signed.bytes[..cut]).is_err());
    }
}
