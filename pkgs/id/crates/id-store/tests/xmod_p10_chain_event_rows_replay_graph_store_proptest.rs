//! Cross-module property-based integration tests for `chain`, `event_rows`,
//! `replay_graph`, and `store` (Refs #4405).
//!
//! Validates:
//! - [`chain::sign`] and [`chain::decode`] canonical CBOR round-trip, backlink
//!   enforcement (`seq_num == 0` forbids backlink; `seq_num > 0` requires it),
//!   and `ChainExt::validate` duplicate-`after` / empty-`kind` rejection.
//! - [`replay_graph::check_id`] hex-ID validation bounds (accepts 64 lowercase
//!   hex chars, rejects malformed/short/aliased spellings).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::chain::{ChainError, ChainExt, decode, sign};
use id_store::replay_graph::check_id;
use p2panda_core::Hash;
use p2panda_core::SigningKey;
use proptest::prelude::*;

fn empty_ext(kind: String, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `chain::sign` followed by `chain::decode` must round-trip losslessly for
    /// genesis (`seq_num == 0`) and chained (`seq_num > 0`) events, while
    /// enforcing backlink rules and rejecting duplicate `after` hashes or empty
    /// kinds.
    #[test]
    fn prop_chain_sign_decode_roundtrip_and_backlink_invariants(
        seed in any::<[u8; 32]>(),
        kind in "[a-z][a-z0-9._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..=64),
        seq_after in 1u64..=10_000u64,
        after_seeds in prop::collection::btree_set(any::<u8>(), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let after: Vec<Hash> = after_seeds
            .into_iter()
            .map(|b| Hash::digest([b]))
            .collect();
        let ext = empty_ext(kind.clone(), Some(Hash::digest(b"grp")), after);

        // Genesis event (seq 0, no backlink) must sign and decode cleanly.
        let genesis = sign(&key, 0, None, Some(&body), ext.clone()).unwrap();
        let decoded = decode(&genesis.bytes).unwrap();
        prop_assert_eq!(decoded.id, genesis.id);
        prop_assert_eq!(decoded.bytes, genesis.bytes);

        // Genesis with unexpected backlink must be rejected.
        prop_assert!(matches!(
            sign(&key, 0, Some(genesis.id), Some(&body), ext.clone()),
            Err(ChainError::UnexpectedBacklink)
        ), "assertion failed");

        // Non-zero seq without backlink must be rejected.
        prop_assert!(matches!(
            sign(&key, u32::try_from(seq_after).unwrap(), None, Some(&body), ext.clone()),
            Err(ChainError::MissingBacklink(s)) if u64::from(s) == seq_after
        ), "assertion failed");

        // Non-zero seq with valid backlink must sign and decode cleanly.
        let next = sign(&key, u32::try_from(seq_after).unwrap(), Some(genesis.id), Some(&body), ext).unwrap();
        let decoded_next = decode(&next.bytes).unwrap();
        prop_assert_eq!(decoded_next.id, next.id);

        // Empty kind must fail validation.
        let bad_kind = empty_ext(String::new(), None, Vec::new());
        prop_assert!(bad_kind.validate().is_err(), "assertion failed");

        // Duplicate `after` hash must fail validation.
        let dup = Hash::digest(b"dup");
        let dup_ext = empty_ext(kind, None, vec![dup, dup]);
        prop_assert!(dup_ext.validate().is_err(), "assertion failed");
    }

    /// `replay_graph::check_id` must accept any 32-byte lowercase hex encoding
    /// and reject truncated, padded, or non-hex spellings.
    #[test]
    fn prop_replay_graph_check_id_accepts_canonical_hex_and_rejects_bad(
        raw in any::<[u8; 32]>(),
        bad_suffix in "[g-z/ ?#]{1,8}",
    ) {
        let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(check_id(&hex).is_ok(), "assertion failed");

        // Truncated hex must fail.
        prop_assert!(check_id(&hex[..62]).is_err(), "assertion failed");
        // Appended non-hex characters must fail.
        let aliased = format!("{hex}{bad_suffix}");
        prop_assert!(check_id(&aliased).is_err(), "assertion failed");
        // Empty string must fail.
        prop_assert!(check_id("").is_err(), "assertion failed");
    }
}
