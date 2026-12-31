//! Pass-5 Batch 21 (`224803`) property-based tests for `id_store::chain` (`Refs #4405`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_store::chain::{
    ChainError, ChainExt, DOMAIN_TAG, MAX_AFTER, MAX_KIND_BYTES, decode, sign,
};
use p2panda_core::{Hash, SigningKey};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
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

fn arb_custom_kind() -> impl Strategy<Value = String> {
    // Custom non-reserved ASCII NFC kind within 1..=MAX_KIND_BYTES (prefix "custom.").
    "[a-z0-9_.-]{1,50}".prop_map(|suffix| format!("custom.{suffix}"))
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(|seed| Hash::digest(&seed))
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_sign_decode_roundtrip_and_blake3_id_invariant(
        key_bytes in any::<[u8; 32]>(),
        kind0 in arb_custom_kind(),
        kind1 in arb_custom_kind(),
        group_opt in proptest::option::of(arb_hash()),
        after_seeds in proptest::collection::btree_set(any::<[u8; 32]>(), 0..=MAX_AFTER),
        body_opt in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..=256)),
    ) {
        prop_assert_eq!(DOMAIN_TAG, "id.events.v1");
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let after: Vec<Hash> = after_seeds.into_iter().map(|s| Hash::digest(&s)).collect();

        let ext0 = plain_ext(kind0.clone(), group_opt, after.clone());
        let ev0 = match sign(&signing_key, 0, None, body_opt.as_deref(), ext0.clone()) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("seq 0 sign failed: {err}"))),
        };
        prop_assert_eq!(ev0.id, Hash::digest(&ev0.bytes));

        let decoded0 = match decode(&ev0.bytes) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("seq 0 decode failed: {err}"))),
        };
        prop_assert_eq!(decoded0.id, ev0.id);
        prop_assert_eq!(decoded0.bytes, ev0.bytes);
        prop_assert_eq!(decoded0.header.extensions, ext0);

        let ext1 = plain_ext(kind1, group_opt, after);
        let ev1 = match sign(&signing_key, 1, Some(ev0.id), None, ext1.clone()) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("seq 1 sign failed: {err}"))),
        };
        prop_assert_eq!(ev1.id, Hash::digest(&ev1.bytes));

        let decoded1 = match decode(&ev1.bytes) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("seq 1 decode failed: {err}"))),
        };
        prop_assert_eq!(decoded1.id, ev1.id);
        prop_assert_eq!(decoded1.header.extensions, ext1);
    }

    #[test]
    fn prop_chain_ext_validate_bounds_and_uniqueness(
        extra in 1usize..=8,
        dup_seed in any::<[u8; 32]>(),
        over_len in (MAX_KIND_BYTES + 1)..=(MAX_KIND_BYTES + 24),
    ) {
        // Empty kind is refused.
        let empty_ext = plain_ext(String::new(), None, Vec::new());
        prop_assert!(matches!(empty_ext.validate(), Err(ChainError::KindLength(0))));

        // Oversized kind is refused.
        let long_kind = "k".repeat(over_len);
        let long_ext = plain_ext(long_kind, None, Vec::new());
        prop_assert!(matches!(long_ext.validate(), Err(ChainError::KindLength(n)) if n == over_len));

        // Non-NFC kind (decomposed 'e' + combining acute accent) is refused.
        let non_nfc = plain_ext("custom.e\u{0301}".to_owned(), None, Vec::new());
        prop_assert!(matches!(non_nfc.validate(), Err(ChainError::KindNotNfc)));

        // Too many after hashes is refused.
        let total = MAX_AFTER + extra;
        let mut too_many = Vec::with_capacity(total);
        for idx in 0..total {
            too_many.push(Hash::digest(&idx.to_le_bytes()));
        }
        let too_many_ext = plain_ext("custom.ok".to_owned(), None, too_many);
        prop_assert!(matches!(too_many_ext.validate(), Err(ChainError::TooManyAfter(n)) if n == total));

        // Duplicate after hash is refused.
        let dup_hash = Hash::digest(&dup_seed);
        let dup_ext = plain_ext("custom.ok".to_owned(), None, vec![dup_hash, dup_hash]);
        prop_assert!(matches!(dup_ext.validate(), Err(ChainError::DuplicateAfter)));
    }

    #[test]
    fn prop_sign_seq_backlink_contract(
        key_bytes in any::<[u8; 32]>(),
        backlink in arb_hash(),
        nonzero_seq in 1u64..=10_000,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);

        let err_zero = sign(
            &signing_key,
            0,
            Some(backlink),
            None,
            plain_ext("custom.seq0".to_owned(), None, Vec::new()),
        );
        prop_assert!(matches!(err_zero, Err(ChainError::UnexpectedBacklink)));

        let err_nonzero = sign(
            &signing_key,
            nonzero_seq,
            None,
            None,
            plain_ext("custom.seqn".to_owned(), None, Vec::new()),
        );
        prop_assert!(matches!(err_nonzero, Err(ChainError::MissingBacklink(s)) if s == nonzero_seq));
    }

    #[test]
    fn prop_decode_tampered_bytes_rejected(
        key_bytes in any::<[u8; 32]>(),
        kind in arb_custom_kind(),
        flip_index_seed in any::<usize>(),
        bit_shift in 0u8..8,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let ev = match sign(&signing_key, 0, None, None, plain_ext(kind, None, Vec::new())) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        prop_assert!(!ev.bytes.is_empty());

        let mut tampered = ev.bytes;
        let idx = flip_index_seed % tampered.len();
        tampered[idx] ^= 1u8 << bit_shift;
        prop_assert!(decode(&tampered).is_err());
    }
}
