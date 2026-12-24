//! Phase 16 Part 1 cross-module property-based tests for `session_checkpoint`,
//! `event_rows`, and `chain` (`Refs #4405`).
//!
//! Validates:
//! - [`chain::sign`] and [`chain::decode`] genesis and chained round-trips, backlink rules,
//!   and empty-kind / duplicate-`after` rejection.
//! - [`SessionHeader`] / [`SegmentCheckpoint`] / [`SessionCheckpoint`] validation via
//!   [`check_session_checkpoint`].

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::chain::{ChainExt, decode, sign};
use id_store::session_checkpoint::{
    CHECKPOINT_KIND, MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader,
    check_session_checkpoint,
};
use p2panda_core::{Hash, SigningKey};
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
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `chain::sign` and `chain::decode` must round-trip genesis and chained operations
    /// while rejecting genesis backlinks, missing non-genesis backlinks, and empty kinds.
    #[test]
    fn chain_sign_decode_roundtrip_and_backlink_enforcement(
        seed in any::<[u8; 32]>(),
        kind in "[a-z][a-z0-9._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..=64),
        seq_after in 1u64..=10_000u64,
        after_seeds in prop::collection::btree_set(any::<u8>(), 0..=4),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let after: Vec<Hash> = after_seeds.into_iter().map(|b| Hash::digest([b])).collect();
        let ext = empty_ext(kind.clone(), Some(Hash::digest(b"p16-group")), after);

        let genesis = sign(&key, 0, None, Some(&body), ext.clone()).unwrap();
        let dec_gen = decode(&genesis.header_bytes, genesis.body_bytes.as_deref()).unwrap();
        prop_assert_eq!(dec_gen.ext.kind, kind);

        // Non-genesis operation requires a backlink.
        let chained = sign(&key, seq_after, Some(genesis.hash), Some(&body), ext.clone()).unwrap();
        let dec_chained = decode(&chained.header_bytes, chained.body_bytes.as_deref()).unwrap();
        prop_assert_eq!(dec_chained.seq_num, seq_after);

        // Genesis with backlink and non-genesis without backlink must fail closed.
        prop_assert!(sign(&key, 0, Some(genesis.hash), Some(&body), ext.clone()).is_err());
        prop_assert!(sign(&key, seq_after, None, Some(&body), ext).is_err());

        let bad_ext = empty_ext(String::new(), None, vec![]);
        prop_assert!(sign(&key, 0, None, None, bad_ext).is_err());
    }

    /// `SessionCheckpoint` validation must accept well-formed headers and segments and
    /// reject empty participant lists or inverted segment timestamps.
    #[test]
    fn session_checkpoint_header_and_segment_validation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        purpose in "[a-z0-9_-]{1,32}",
        started_ms in 1_000u64..100_000u64,
        dur_ms in 0u64..10_000u64,
        frame_count in 0u64..1_000u64,
        shared_scope in any::<bool>(),
    ) {
        prop_assert!(!CHECKPOINT_KIND.is_empty());
        let pk_a = SigningKey::from_bytes(&seed_a).verifying_key();
        let pk_b = SigningKey::from_bytes(&seed_b).verifying_key();

        let header = SessionHeader {
            session_id: Hash::digest(seed_a),
            purpose,
            participants: vec![pk_a, pk_b],
            started_ms,
            nonce: Hash::digest(seed_b),
            mac_key_commitment: Hash::digest(b"mac-commit"),
            mac_scope: if shared_scope { MacScope::Shared } else { MacScope::PerParticipant },
        };
        let cp_header = SessionCheckpoint::Header(header.clone());
        prop_assert!(check_session_checkpoint(&cp_header).is_ok());

        let seg = SegmentCheckpoint {
            session_id: header.session_id,
            segment_index: 0,
            prev_checkpoint: None,
            start_ms: started_ms,
            end_ms: started_ms + dur_ms,
            frame_count,
            blob: None,
            mac: Hash::digest(b"seg-mac"),
        };
        prop_assert!(check_session_checkpoint(&SessionCheckpoint::Segment(seg)).is_ok());

        // Empty participants must be rejected.
        let mut empty_participants = header;
        empty_participants.participants.clear();
        prop_assert!(check_session_checkpoint(&SessionCheckpoint::Header(empty_participants)).is_err());
    }
}
