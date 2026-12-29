//! Property-based tests for `id_store::chain` (run `005326`, Refs #4405).
//!
//! Covers `sign`/`decode` canonical CBOR & signature round-trips, sequence/backlink
//! invariants, `after` frontier capacity and uniqueness, `kind` length and NFC
//! normalization checks, and tamper/truncation rejection.

use id_store::chain::{ChainError, ChainExt, MAX_AFTER, MAX_KIND_BYTES, decode, sign};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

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

fn plain_kind_strategy() -> impl Strategy<Value = String> {
    "[a-z]{1,8}\\.[a-z0-9_]{1,16}".prop_filter("avoid reserved payload kinds", |k| {
        !k.starts_with("tag.")
            && !k.starts_with("document.")
            && !k.starts_with("note.")
            && !k.starts_with("link.")
            && !k.starts_with("session.")
            && !k.starts_with("issuer.")
            && !k.starts_with("chat.")
            && !k.starts_with("thread.")
            && k != "remove"
    })
}

fn distinct_hashes(count: usize, salt: u64) -> Vec<Hash> {
    (0..count)
        .map(|i| {
            let mut buf = [0u8; 16];
            buf[..8].copy_from_slice(&salt.to_le_bytes());
            buf[8..].copy_from_slice(&(i as u64).to_le_bytes());
            Hash::digest(buf)
        })
        .collect()
}

proptest! {
    #[test]
    fn sign_and_decode_roundtrip_preserves_id_bytes_and_header(
        key_bytes in any::<[u8; 32]>(),
        seq_num in 0u64..1000u64,
        backlink_seed in any::<[u8; 8]>(),
        group_seed in prop::option::of(any::<[u8; 8]>()),
        body in prop::option::of(prop::collection::vec(any::<u8>(), 0..64)),
        after_count in 0usize..=MAX_AFTER,
        after_salt in any::<u64>(),
        kind in plain_kind_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let backlink = if seq_num == 0 {
            None
        } else {
            Some(Hash::digest(backlink_seed))
        };
        let group = group_seed.map(Hash::digest);
        let after = distinct_hashes(after_count, after_salt);
        let ext = plain_ext(kind, group, after);

        let Ok(signed) = sign(&key, seq_num, backlink, body.as_deref(), ext.clone()) else {
            return Err(TestCaseError::fail("expected sign to succeed for valid event"));
        };
        prop_assert_eq!(signed.id, Hash::digest(&signed.bytes));
        prop_assert_eq!(signed.header.seq_num, seq_num);
        prop_assert_eq!(signed.header.backlink, backlink);
        prop_assert_eq!(&signed.header.extensions, &ext);

        let Ok(decoded) = decode(&signed.bytes) else {
            return Err(TestCaseError::fail("expected decode to succeed on freshly signed bytes"));
        };
        prop_assert_eq!(decoded, signed);
    }

    #[test]
    fn sign_rejects_backlink_seq_mismatch(
        key_bytes in any::<[u8; 32]>(),
        nonzero_seq in 1u64..10_000u64,
        backlink_seed in any::<[u8; 8]>(),
        kind in plain_kind_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let backlink = Hash::digest(backlink_seed);

        let seq0 = sign(&key, 0, Some(backlink), None, plain_ext(kind.clone(), None, Vec::new()));
        prop_assert!(matches!(seq0, Err(ChainError::UnexpectedBacklink)));

        let missing = sign(&key, nonzero_seq, None, None, plain_ext(kind, None, Vec::new()));
        prop_assert!(matches!(
            missing,
            Err(ChainError::MissingBacklink(seq)) if seq == nonzero_seq
        ));
    }

    #[test]
    fn validate_rejects_after_cap_and_duplicates(
        overflow in 1usize..16usize,
        dup_seed in any::<[u8; 8]>(),
        salt in any::<u64>(),
        kind in plain_kind_strategy(),
    ) {
        let too_many = plain_ext(
            kind.clone(),
            None,
            distinct_hashes(MAX_AFTER + overflow, salt),
        );
        prop_assert!(matches!(
            too_many.validate(),
            Err(ChainError::TooManyAfter(n)) if n == MAX_AFTER + overflow
        ));

        let dup = Hash::digest(dup_seed);
        let with_dup = plain_ext(kind, None, vec![dup, dup]);
        prop_assert!(matches!(with_dup.validate(), Err(ChainError::DuplicateAfter)));
    }

    #[test]
    fn validate_rejects_empty_oversized_and_non_nfc_kind(
        extra in 1usize..32usize,
        suffix in "[a-z]{0,8}",
    ) {
        let empty = plain_ext(String::new(), None, Vec::new());
        prop_assert!(matches!(empty.validate(), Err(ChainError::KindLength(0))));

        let oversized_len = MAX_KIND_BYTES + extra;
        let oversized = plain_ext("a".repeat(oversized_len), None, Vec::new());
        prop_assert!(matches!(
            oversized.validate(),
            Err(ChainError::KindLength(n)) if n == oversized_len
        ));

        // U+0065 'e' + U+0301 combining acute accent is NFD (not NFC).
        let nfd_kind = format!("custom.e\u{0301}{suffix}");
        let non_nfc = plain_ext(nfd_kind, None, Vec::new());
        prop_assert!(matches!(non_nfc.validate(), Err(ChainError::KindNotNfc)));
    }

    #[test]
    fn decode_rejects_tampered_bytes_and_truncation(
        key_bytes in any::<[u8; 32]>(),
        kind in plain_kind_strategy(),
        bit_index in 0usize..512usize,
        trunc_frac in 0usize..100usize,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let Ok(signed) = sign(&key, 0, None, Some(b"payload"), plain_ext(kind, None, Vec::new())) else {
            return Err(TestCaseError::fail("expected sign to succeed"));
        };
        let len = signed.bytes.len();
        prop_assert!(len > 0);

        // Flip a single bit in the signed header bytes.
        let mut tampered = signed.bytes.clone();
        let byte_idx = (bit_index / 8) % len;
        let bit_mask = 1u8 << (bit_index % 8);
        tampered[byte_idx] ^= bit_mask;
        prop_assert!(decode(&tampered).is_err());

        // Truncate strictly shorter than the full encoded length.
        let cut = trunc_frac % len;
        prop_assert!(decode(&signed.bytes[..cut]).is_err());
    }
}
