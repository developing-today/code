//! Pass-4 property-based audit tests for `id_store::chain` (Refs #3794, Refs #3799, Refs #3814).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use id_store::chat::{CHAT_MESSAGE_KIND, ChatMessage};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn plain_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `sign` -> `decode` roundtrip preserves `id`, `bytes`, `seq_num`, `backlink`,
    /// `kind`, `group`, and `after` for arbitrary valid custom kinds and frontiers.
    #[test]
    fn sign_decode_roundtrip_and_tamper_rejection(
        key_seed in 1u8..200u8,
        kind in "[a-z][a-z0-9._-]{0,30}",
        has_group in any::<bool>(),
        after_count in 0usize..=8usize,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        flip_idx in 0usize..256usize,
    ) {
        // Skip reserved kinds that require typed extension payloads.
        prop_assume!(
            !kind.starts_with("tag.")
                && !kind.starts_with("document.")
                && !kind.starts_with("note.")
                && !kind.starts_with("session.")
                && !kind.starts_with("issuer.")
                && !kind.starts_with("chat.")
        );

        let key = sk(key_seed);
        let group = has_group.then(|| Hash::digest([key_seed.wrapping_add(1)]));
        let after: Vec<Hash> = (0..after_count)
            .map(|i| Hash::digest([key_seed, i as u8]))
            .collect();
        let ext = plain_ext(kind.clone(), group, after.clone());

        let signed = sign(&key, 0, None, Some(&payload), ext.clone()).unwrap();
        let decoded = decode(&signed.bytes).unwrap();
        prop_assert_eq!(decoded.id, signed.id);
        prop_assert_eq!(&decoded.bytes, &signed.bytes);
        prop_assert_eq!(&decoded.header.extensions, &ext);

        // Chaining seq_num = 1 with backlink = Some(signed.id) also roundtrips.
        let ext2 = plain_ext(kind, group, after);
        let signed2 = sign(&key, 1, Some(signed.id), None, ext2.clone()).unwrap();
        let decoded2 = decode(&signed2.bytes).unwrap();
        prop_assert_eq!(decoded2.id, signed2.id);
        prop_assert_eq!(&decoded2.header.extensions, &ext2);

        // Flipping any single bit in the encoded header must fail strict decode/signature check.
        let mut tampered = signed.bytes.clone();
        let pos = flip_idx % tampered.len();
        tampered[pos] ^= 0x01;
        prop_assert!(decode(&tampered).is_err());
    }

    /// Backlink, `MAX_AFTER`, duplicate `after`, and `MAX_KIND_BYTES` boundary checks.
    #[test]
    fn validation_boundary_guards(
        key_seed in 1u8..100u8,
        seq in 1u64..100u64,
        extra_after in 1usize..5usize,
    ) {
        let key = sk(key_seed);

        // seq 0 with backlink -> UnexpectedBacklink.
        let ext0 = plain_ext("custom.op".to_owned(), None, vec![]);
        prop_assert!(matches!(
            sign(&key, 0, Some(Hash::digest([1])), None, ext0),
            Err(ChainError::UnexpectedBacklink)
        ));

        // seq > 0 without backlink -> MissingBacklink.
        let ext1 = plain_ext("custom.op".to_owned(), None, vec![]);
        prop_assert!(matches!(
            sign(&key, u64::from(seq), None, None, ext1),
            Err(ChainError::MissingBacklink(s)) if s == seq
        ), "expected the missing-backlink refusal");

        // Duplicate `after` hash -> DuplicateAfter.
        let dup_hash = Hash::digest([key_seed]);
        let ext_dup = plain_ext("custom.op".to_owned(), None, vec![dup_hash, dup_hash]);
        prop_assert!(matches!(ext_dup.validate(), Err(ChainError::DuplicateAfter)));

        // Exceeding MAX_AFTER -> TooManyAfter.
        let too_many: Vec<Hash> = (0..(MAX_AFTER + extra_after))
            .map(|i| Hash::digest([i as u8, (i >> 8) as u8]))
            .collect();
        let ext_many = plain_ext("custom.op".to_owned(), None, too_many);
        prop_assert!(matches!(
            ext_many.validate(),
            Err(ChainError::TooManyAfter(n)) if n == MAX_AFTER + extra_after
        ));

        // Empty kind and > MAX_KIND_BYTES kind -> KindLength.
        let ext_empty = plain_ext(String::new(), None, vec![]);
        prop_assert!(matches!(ext_empty.validate(), Err(ChainError::KindLength(0))));

        let overlong = "a".repeat(MAX_KIND_BYTES + 1);
        let ext_long = plain_ext(overlong, None, vec![]);
        prop_assert!(matches!(
            ext_long.validate(),
            Err(ChainError::KindLength(n)) if n == MAX_KIND_BYTES + 1
        ));

        // Non-NFC kind (decomposed 'e' + combining acute accent) -> KindNotNfc.
        let ext_nfd = plain_ext("cafe\u{0301}".to_owned(), None, vec![]);
        prop_assert!(matches!(ext_nfd.validate(), Err(ChainError::KindNotNfc)));
    }

    /// Multi-chunk UTF-8 `chat.message.v1` text (>512 bytes, <=2048 bytes) roundtrips
    /// losslessly through `HeaderChatMessage` chunking in `sign` -> `decode`.
    #[test]
    fn long_utf8_chat_message_chunks_roundtrip(
        repeat_count in 140usize..350usize,
    ) {
        let key = sk(77);
        // 4-byte UTF-8 sequence ("é" is 2 bytes, "a" is 1 byte, total 3 bytes per repeat -> 420..1050 bytes).
        let text: String = "a\u{00e9}".repeat(repeat_count);
        let msg = ChatMessage {
            text: text.clone(),
            links: vec![],
        };
        let ext = ChainExt {
            kind: CHAT_MESSAGE_KIND.to_owned(),
            group: None,
            after: vec![],
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: Some(msg),
            anchor: None,
            thread: None,
        };
        let signed = sign(&key, 0, None, None, ext).unwrap();
        let decoded = decode(&signed.bytes).unwrap();
        prop_assert_eq!(decoded.header.extensions.chat.unwrap().text, text);
    }
}
