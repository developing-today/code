//! Phase 14 cross-module property-based integration tests for `store`,
//! `store_traits`, `default_home_store`, `port_adapter`, `range`,
//! `stream_subscribe`, `event_rows`, and `event_types` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::HashSet;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::stream_record::{ChunkRecordId, NamespaceId};
use id_store::STORE_PATH;
use id_store::default_home_store::{
    DEFAULT_HOME_SCHEMA_VERSION, DEFAULT_HOME_STORE_FILE_NAME, JournalOp, QotdQuote,
    ScopedHashRecord,
};
use id_store::event_types::{Chain, FILE_NAME, StoreError, be_u64, hash_of, seq_num};
use id_store::port_adapter::{AtomicScope, redb_profile, turso_profile};
use id_store::range::KEY_LEN as RANGE_KEY_LEN;
use id_store::stream_subscribe::{
    SUBSCRIBE_FORMAT_VERSION, StreamCursor, SubscribeError, SubscriberContext,
};
use p2panda_core::Hash;
use proptest::prelude::*;

const ALL_JOURNAL_OPS: [(JournalOp, &str); 10] = [
    (JournalOp::SeedInitial, "seed_initial"),
    (JournalOp::AddQotd, "add_qotd"),
    (JournalOp::AppendStream, "append_stream"),
    (JournalOp::UpsertSession, "upsert_session"),
    (JournalOp::PutScopedHash, "put_scoped_hash"),
    (JournalOp::PinTofu, "pin_tofu"),
    (JournalOp::RevokeCap, "revoke_cap"),
    (JournalOp::PutRecoEdge, "put_reco_edge"),
    (JournalOp::SaveRouteState, "save_route_state"),
    (JournalOp::DeleteRouteState, "delete_route_state"),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Chain::encode`/`decode` must round-trip for every valid sequence and
    /// frozen flag, and reject invalid frozen bytes or truncated rows.
    #[test]
    fn prop_chain_codec_and_event_type_helpers(
        next_seq in 0u64..1_000_000u64,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
        raw_u64 in any::<u64>(),
    ) {
        prop_assert!(!STORE_PATH.is_empty());
        prop_assert_eq!(FILE_NAME, "events.redb");
        prop_assert!(RANGE_KEY_LEN > 0);

        let be_bytes = raw_u64.to_be_bytes();
        prop_assert_eq!(be_u64(&be_bytes).unwrap(), raw_u64);
        { let __pa = matches!(be_u64(&be_bytes[..7]), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };

        let parsed_hash = hash_of(&head_bytes).unwrap();
        prop_assert_eq!(parsed_hash, Hash::from_bytes(head_bytes));
        { let __pa = matches!(hash_of(&head_bytes[..31]), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };

        let chain = Chain {
            next_seq: seq_num(next_seq).unwrap(),
            head: if next_seq == 0 { None } else { Some(parsed_hash) },
            frozen,
        };
        let encoded = chain.encode();
        prop_assert_eq!(Chain::decode(&encoded).unwrap(), chain);

        let mut bad_row = encoded;
        bad_row[40] = bad_flag;
        { let __pa = matches!(Chain::decode(&bad_row), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };
        { let __pa = matches!(Chain::decode(&encoded[..40]), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };
    }

    /// `redb_profile()` and `turso_profile()` must deduplicate write policies
    /// in first-seen order and agree between `declares_scope` and `check_commit`.
    #[test]
    fn prop_port_adapter_write_policy_dedup_and_scope_agreement(
        declared in prop::collection::vec("[a-z0-9._:/-]{1,32}", 0..16),
        probe in "[a-z0-9._:/-]{1,32}",
    ) {
        let local = redb_profile().with_enforced_write_policies(declared.iter().cloned());
        let hosted = turso_profile().with_enforced_write_policies(declared.iter().cloned());

        prop_assert!(local.is_local());
        prop_assert!(!hosted.is_local());

        let mut expected = Vec::new();
        let mut seen = HashSet::new();
        for token in &declared {
            if seen.insert(token.clone()) {
                expected.push(token.clone());
            }
        }
        prop_assert_eq!(local.enforced_write_policies(), expected.as_slice());
        prop_assert_eq!(hosted.enforced_write_policies(), expected.as_slice());

        if seen.contains(&probe) {
            prop_assert!(local.enforces_write_policy(&probe));
            prop_assert_eq!(local.check_write_policy(&probe), Ok(()));
        } else {
            prop_assert!(!local.enforces_write_policy(&probe));
            prop_assert!(local.check_write_policy(&probe).is_err());
        }

        for scope in [
            AtomicScope::SingleRecord,
            AtomicScope::SingleNamespace,
            AtomicScope::WholeDatabase,
        ] {
            for condition_met in [false, true] {
                prop_assert_eq!(local.declares_scope(scope, condition_met), local.check_commit(scope, condition_met).is_ok());
                prop_assert_eq!(hosted.declares_scope(scope, condition_met), hosted.check_commit(scope, condition_met).is_ok());
            }
        }
    }

    /// `StreamCursor`, `SubscriberContext`, and `default_home_store` wire types
    /// must round-trip cleanly and reject invalid cursor/tenant boundaries.
    #[test]
    fn prop_stream_subscribe_cursor_and_default_home_store_roundtrip(
        seq in 1u64..100_000u64,
        digest in any::<[u8; 32]>(),
        ns_bytes in any::<[u8; 32]>(),
        tenant in prop::collection::vec(0x21u8..=0x7eu8, 1..=32),
        op_idx in 0usize..10usize,
        id_str in "[a-z0-9_-]{1,24}",
        author in "[a-zA-Z0-9_-]{1,24}",
        text in "[ -~]{1,48}",
    ) {
        prop_assert_eq!(SUBSCRIBE_FORMAT_VERSION, 1);
        prop_assert_eq!(DEFAULT_HOME_STORE_FILE_NAME, ".default-home.redb");
        prop_assert_eq!(DEFAULT_HOME_SCHEMA_VERSION, 1);

        let genesis = StreamCursor::genesis();
        let genesis_bytes = genesis.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&genesis_bytes).unwrap(), genesis);

        let rid = ChunkRecordId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest));
        let cursor = StreamCursor::new(seq, Some(rid)).unwrap();
        prop_assert_eq!(cursor.sequence(), seq);
        prop_assert_eq!(cursor.record_id(), Some(rid));
        let bytes = cursor.canonical_bytes().unwrap();
        prop_assert_eq!(StreamCursor::decode(&bytes).unwrap(), cursor);
        prop_assert!(StreamCursor::new(seq, None).is_err());

        let ns = NamespaceId::new(ns_bytes);
        let ctx = SubscriberContext::new(tenant.clone(), ns).unwrap();
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_slice());
        prop_assert_eq!(ctx.namespace_id(), ns);
        prop_assert!(SubscriberContext::new(Vec::new(), ns).is_err());

        let err = SubscribeError::malformed(&id_str);
        prop_assert!(err.to_string().contains(&id_str));

        let (op, expected_tag) = ALL_JOURNAL_OPS[op_idx];
        prop_assert_eq!(op.tag(), expected_tag);
        let op_json = serde_json::to_string(&op).unwrap();
        prop_assert_eq!(serde_json::from_str::<JournalOp>(&op_json).unwrap(), op);

        let quote = QotdQuote {
            id: id_str.clone(),
            author: author.clone(),
            text: text.clone(),
        };
        let quote_back: QotdQuote =
            serde_json::from_str(&serde_json::to_string(&quote).unwrap()).unwrap();
        prop_assert_eq!(quote_back, quote);

        let scoped = ScopedHashRecord {
            scope_id: id_str,
            alias: author,
            content: text,
        };
        let scoped_back: ScopedHashRecord =
            serde_json::from_str(&serde_json::to_string(&scoped).unwrap()).unwrap();
        prop_assert_eq!(scoped_back, scoped);
    }
}
