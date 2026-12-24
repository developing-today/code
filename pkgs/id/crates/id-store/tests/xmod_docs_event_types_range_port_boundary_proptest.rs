//! Cross-module property-based boundary tests for `documents`, `event_types`,
//! `range`, and `port_adapter` in `id-store` (Refs #4405).

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, StoreError, be_u64, hash_of, seq_num,
};
use id_store::port::{Port, PortError};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::range::{Id, KEY_LEN, Key};
use proptest::prelude::*;

fn valid_block_kinds() -> Vec<BlockKind> {
    (0u8..=u8::MAX).filter_map(BlockKind::from_tag).collect()
}

fn unknown_block_tag() -> Option<u8> {
    (0u8..=u8::MAX).find(|&tag| BlockKind::from_tag(tag).is_none())
}

proptest! {
    /// Property 1: `DocumentRef` creation, NFC & length bounds (`1..=128`),
    /// content hash & length verification, `blob_hash` byte parity, kind predicates,
    /// and strict JSON `deny_unknown_fields` deserialization.
    #[test]
    fn prop_document_ref_media_type_content_and_json_contract(
        media_prefix in "[a-z]{1,12}",
        media_suffix in "[a-z0-9.+-]{1,20}",
        payload in proptest::collection::vec(any::<u8>(), 0..=256),
        mutated_byte in any::<u8>(),
    ) {
        let media_type = format!("{media_prefix}/{media_suffix}");
        prop_assert!(media_type.len() <= MAX_MEDIA_TYPE_BYTES);

        let doc_ref = match DocumentRef::for_bytes(&media_type, &payload) {
            Ok(doc) => doc,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected DocumentRef error: {err}"))),
        };

        prop_assert_eq!(doc_ref.media_type.as_str(), media_type.as_str());
        prop_assert_eq!(doc_ref.size, u64::try_from(payload.len()).unwrap_or(u64::MAX));
        prop_assert!(doc_ref.check().is_ok());
        prop_assert!(doc_ref.verify_content(&payload).is_ok());

        // Blob hash byte parity with p2panda content hash.
        let hash = doc_ref.blob_hash();
        prop_assert_eq!(hash.as_bytes(), doc_ref.content.as_bytes());

        // Wrong length is rejected with DocumentError::Size.
        let mut extended = payload.clone();
        extended.push(mutated_byte);
        let size_err = doc_ref.verify_content(&extended);
        { let __pa = matches!(
            size_err,
            Err(DocumentError::Size { named, actual })
                if named == doc_ref.size && actual == doc_ref.size.saturating_add(1)
        ); prop_assert!(__pa); };

        // Same length with a flipped byte is rejected with DocumentError::Hash.
        if !payload.is_empty() {
            let mut flipped = payload;
            flipped[0] ^= 0x01;
            { let __pa = matches!(
                doc_ref.verify_content(&flipped),
                Err(DocumentError::Hash)
            ); prop_assert!(__pa); };
        }

        // Empty, overlong, and non-NFC media types are rejected.
        { let __pa = matches!(
            DocumentRef::for_bytes("", &[]),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };
        let overlong = "a".repeat(MAX_MEDIA_TYPE_BYTES + 1);
        { let __pa = matches!(
            DocumentRef::for_bytes(&overlong, &[]),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };
        // NFD "e\u{0301}" is not NFC.
        { let __pa = matches!(
            DocumentRef::for_bytes("text/cafe\u{0301}", &[]),
            Err(DocumentError::MediaType(_))
        ); prop_assert!(__pa); };

        // Document kind predicates match only exact constants.
        prop_assert!(is_document_kind(DOCUMENT_KIND));
        prop_assert!(!is_document_kind(REMOVAL_KIND));
        prop_assert!(is_removal_kind(REMOVAL_KIND));
        prop_assert!(!is_removal_kind(DOCUMENT_KIND));

        // Serde JSON round-trip and deny_unknown_fields enforcement.
        let encoded = match serde_json::to_string(&doc_ref) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json encode failed: {err}"))),
        };
        let decoded: DocumentRef = match serde_json::from_str(&encoded) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("json decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, doc_ref);

        let with_extra = format!(
            "{},\"unexpected_field\":true}}",
            encoded.trim_end_matches('}')
        );
        prop_assert!(serde_json::from_str::<DocumentRef>(&with_extra).is_err());
    }

    /// Property 2: `Chain` and `Block` binary wire round-trips, corruption
    /// rejection (bad length, unknown flags/tags, invalid UTF-8), and exclusive
    /// `Block::is_active` expiry boundary.
    #[test]
    fn prop_event_types_chain_and_block_wire_and_expiry(
        raw_seq in 0u64..=100_000u64,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        kind_idx in any::<usize>(),
        value in proptest::collection::vec(any::<u8>(), 0..=64),
        added_at_ms in any::<u64>(),
        reason in "[a-zA-Z0-9 _.:-]{0,64}",
        expires_at_ms in proptest::option::of(any::<u64>()),
        now_ms in any::<u64>(),
        bad_flag in 2u8..=u8::MAX,
    ) {
        prop_assert_eq!(FILE_NAME, "events.redb");

        let next_seq = match seq_num(raw_seq) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("seq_num failed: {err}"))),
        };
        let head = if raw_seq == 0 {
            None
        } else {
            match hash_of(&head_bytes) {
                Ok(h) => Some(h),
                Err(err) => return Err(TestCaseError::fail(format!("hash_of failed: {err}"))),
            }
        };

        let chain = Chain {
            next_seq,
            head,
            frozen,
        };
        let encoded_chain = chain.encode();
        let decoded_chain = match Chain::decode(&encoded_chain) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("Chain::decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_chain, chain);

        // Corrupt chain length and corrupt frozen flag are rejected as StoreError::Corrupt.
        { let __pa = matches!(
            Chain::decode(&encoded_chain[..40]),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };
        let mut bad_chain = encoded_chain;
        bad_chain[40] = bad_flag;
        { let __pa = matches!(
            Chain::decode(&bad_chain),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };

        // Block round-trip and expiry boundary.
        let kinds = valid_block_kinds();
        prop_assert!(!kinds.is_empty());
        let kind = kinds[kind_idx % kinds.len()];
        let block = Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        };

        // Exclusive expiry boundary: active iff permanent or expiry > now_ms.
        let expected_active = expires_at_ms.is_none_or(|exp| exp > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(exp) = expires_at_ms {
            prop_assert!(!block.is_active(exp));
            if let Some(before) = exp.checked_sub(1) {
                prop_assert!(block.is_active(before));
            }
        }

        let key = block.key();
        let val = block.encode();
        let decoded_block = match Block::decode(&key, &val) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("Block::decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_block, block);

        // Empty key, unknown tag, truncated value, bad expiry flag, and non-UTF-8 reason fail.
        { let __pa = matches!(
            Block::decode(&[], &val),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };
        if let Some(bad_tag) = unknown_block_tag() {
            { let __pa = matches!(
                Block::decode(&[bad_tag], &val),
                Err(StoreError::Corrupt(_))
            ); prop_assert!(__pa); };
        }
        { let __pa = matches!(
            Block::decode(&key, &val[..20]),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };
        let mut bad_exp_val = val.clone();
        bad_exp_val[8] = bad_flag;
        { let __pa = matches!(
            Block::decode(&key, &bad_exp_val),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };
        let mut bad_utf8 = val[..21].to_vec();
        bad_utf8[17..21].copy_from_slice(&1u32.to_be_bytes());
        bad_utf8.push(0xFF);
        { let __pa = matches!(
            Block::decode(&key, &bad_utf8),
            Err(StoreError::Corrupt(_))
        ); prop_assert!(__pa); };
    }

    /// Property 3: `Refusal`/`Ingest` reason mapping, `be_u64`/`hash_of` byte
    /// validation, and 72-byte `range::Key` lexicographic ordering invariants.
    #[test]
    fn prop_refusal_ingest_helpers_and_range_key_ordering(
        ts_a in any::<u64>(),
        ts_b in any::<u64>(),
        id_a in any::<Id>(),
        id_b in any::<Id>(),
        author_a in any::<[u8; 32]>(),
        msg in "[a-z ]{0,24}",
    ) {
        // be_u64 round-trip and wrong-length rejection.
        let ts_bytes = ts_a.to_be_bytes();
        prop_assert_eq!(be_u64(&ts_bytes).ok(), Some(ts_a));
        { let __pa = matches!(be_u64(&ts_bytes[..7]), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };

        // hash_of round-trip and wrong-length rejection.
        let hash_a = match hash_of(&id_a) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("hash_of failed: {err}"))),
        };
        prop_assert_eq!(hash_a.as_bytes(), &id_a);
        { let __pa = matches!(hash_of(&id_a[..31]), Err(StoreError::Corrupt(_))); prop_assert!(__pa); };

        // Refusal and Ingest reason classification.
        prop_assert!(Refusal::Malformed(msg.clone()).reason().is_none());
        prop_assert!(Refusal::Frozen.reason().is_some());
        prop_assert!(Refusal::WaitingFull.reason().is_some());
        { let __pa = Ingest::Accepted { id: hash_a, released: Vec::new() }.reason().is_none(); prop_assert!(__pa); };
        { let __pa = Ingest::Duplicate { id: hash_a }.reason().is_none(); prop_assert!(__pa); };
        { let __pa = Ingest::Waiting { id: hash_a }.reason().is_some(); prop_assert!(__pa); };
        { let __pa = Ingest::Voided { id: hash_a, released: Vec::new() }.reason().is_some(); prop_assert!(__pa); };
        prop_assert_eq!(
            Ingest::Refused(Refusal::Malformed(msg)).reason(),
            None
        );
        prop_assert_eq!(
            Ingest::Refused(Refusal::Frozen).reason(),
            Refusal::Frozen.reason()
        );

        // range::Key is 72 bytes (8-byte BE timestamp + 32-byte author + 32-byte Id)
        // and orders lexicographically by (ts, author, id).
        prop_assert_eq!(KEY_LEN, 72);
        let mut key_a: Key = [0u8; KEY_LEN];
        key_a[0..8].copy_from_slice(&ts_a.to_be_bytes());
        key_a[8..40].copy_from_slice(&author_a);
        key_a[40..72].copy_from_slice(&id_a);

        let mut key_b: Key = [0u8; KEY_LEN];
        key_b[0..8].copy_from_slice(&ts_b.to_be_bytes());
        key_b[8..40].copy_from_slice(&author_a);
        key_b[40..72].copy_from_slice(&id_b);

        prop_assert_eq!(key_a.cmp(&key_b), (ts_a, author_a, id_a).cmp(&(ts_b, author_a, id_b)));
    }

    /// Property 4: `port_adapter` `redb_profile()` vs `turso_profile()` scope
    /// declarations, commit checks, write-policy enforcement, and outcome resolution.
    #[test]
    fn prop_port_adapter_profiles_scope_policy_and_outcome_contracts(
        condition_met in any::<bool>(),
        policy_name in "[a-z][a-z0-9._-]{1,24}",
        other_policy in "[a-z][a-z0-9._-]{1,24}",
        readback in proptest::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        let turso = turso_profile();

        // Scope ordering and required capabilities.
        prop_assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace);
        prop_assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase);
        prop_assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
        prop_assert_eq!(
            AtomicScope::SingleNamespace.required_capability(),
            Some(TXN_MULTI_RECORD)
        );
        prop_assert_eq!(
            AtomicScope::WholeDatabase.required_capability(),
            Some(TXN_WHOLE_DATABASE)
        );

        // redb is local, whole-database atomic, definitive, retries as new operation.
        prop_assert!(redb.is_local());
        prop_assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert!(redb.descriptor().required_capabilities.contains(&TXN_MULTI_RECORD) || redb.descriptor().optional_capabilities.contains(&TXN_MULTI_RECORD));
        prop_assert!(redb.descriptor().required_capabilities.contains(&TXN_WHOLE_DATABASE) || redb.descriptor().optional_capabilities.contains(&TXN_WHOLE_DATABASE));
        for scope in [
            AtomicScope::SingleRecord,
            AtomicScope::SingleNamespace,
            AtomicScope::WholeDatabase,
        ] {
            prop_assert!(redb.declares_scope(scope, condition_met));
            prop_assert!(redb.check_commit(scope, condition_met).is_ok());
        }

        // turso is remote, single-record unconditional, single-namespace conditional,
        // whole-database unsupported, ambiguous until readback.
        prop_assert!(!turso.is_local());
        prop_assert_eq!(turso.atomic_scope(), AtomicScope::SingleRecord);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);
        prop_assert!(turso.declares_scope(AtomicScope::SingleRecord, condition_met));
        prop_assert!(turso.check_commit(AtomicScope::SingleRecord, condition_met).is_ok());

        prop_assert_eq!(
            turso.declares_scope(AtomicScope::SingleNamespace, condition_met),
            condition_met
        );
        if condition_met {
            prop_assert!(turso.check_commit(AtomicScope::SingleNamespace, true).is_ok());
        } else {
            { let __pa = matches!(
                turso.check_commit(AtomicScope::SingleNamespace, false),
                Err(PortError::Conditional { capability, .. }) if capability == TXN_MULTI_RECORD
            ); prop_assert!(__pa); };
        }
        prop_assert!(!turso.declares_scope(AtomicScope::WholeDatabase, condition_met));
        { let __pa = matches!(
            turso.check_commit(AtomicScope::WholeDatabase, condition_met),
            Err(PortError::UnsupportedCapability { capability, .. })
                if capability == TXN_WHOLE_DATABASE
        ); prop_assert!(__pa); };

        // Outcome resolution: definitive passes through; ambiguous resolves Unknown via readback.
        for outcome in [
            CommitOutcome::Committed,
            CommitOutcome::NotCommitted,
            CommitOutcome::Unknown,
        ] {
            prop_assert_eq!(redb.resolve_outcome(outcome, readback), outcome);
        }
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Committed, readback),
            CommitOutcome::Committed
        );
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::NotCommitted, readback),
            CommitOutcome::NotCommitted
        );
        let expected_turso = match readback {
            Some(true) => CommitOutcome::Committed,
            Some(false) => CommitOutcome::NotCommitted,
            None => CommitOutcome::Unknown,
        };
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Unknown, readback),
            expected_turso
        );

        // Write policy enforcement: normalized trimming, deduplication, and refusal.
        let padded = format!("  {policy_name}  ");
        let profiled = turso.with_enforced_write_policies([padded.as_str(), policy_name.as_str()]);
        prop_assert!(profiled.enforces_write_policy(&policy_name));
        prop_assert!(profiled.enforces_write_policy(&padded));
        prop_assert!(profiled.check_write_policy(&policy_name).is_ok());
        prop_assert_eq!(profiled.enforced_write_policies().len(), 1);
        if other_policy != policy_name {
            prop_assert!(!profiled.enforces_write_policy(&other_policy));
            { let __pa = matches!(
                profiled.check_write_policy(&other_policy),
                Err(PortError::UnsupportedCapability { .. })
            ); prop_assert!(__pa); };
        }
    }

    /// Property 5: End-to-end cross-module bridge combining `DocumentRef` content
    /// hashing, `Chain` advancement, `range::Key` indexing, and `StoreProfile`
    /// commit + outcome resolution across both `redb` and `turso`.
    #[test]
    fn prop_cross_module_document_chain_range_port_bridge(
        payload in proptest::collection::vec(any::<u8>(), 1..=128),
        timestamp_ms in any::<u64>(),
        author_bytes in any::<[u8; 32]>(),
        seq_raw in 1u64..=10_000u64,
    ) {
        let doc = match DocumentRef::for_bytes("application/octet-stream", &payload) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("DocumentRef failed: {err}"))),
        };
        prop_assert!(doc.verify_content(&payload).is_ok());

        let next_seq = match seq_num(seq_raw) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("seq_num failed: {err}"))),
        };
        let chain = Chain {
            next_seq,
            head: Some(doc.content),
            frozen: false,
        };
        let decoded_chain = match Chain::decode(&chain.encode()) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("Chain::decode failed: {err}"))),
        };
        prop_assert_eq!(decoded_chain.head, Some(doc.content));

        // Build range::Key from timestamp, author, and document content hash bytes.
        let mut range_key: Key = [0u8; KEY_LEN];
        range_key[0..8].copy_from_slice(&timestamp_ms.to_be_bytes());
        range_key[8..40].copy_from_slice(&author_bytes);
        range_key[40..72].copy_from_slice(doc.content.as_bytes());
        prop_assert_eq!(be_u64(&range_key[0..8]).ok(), Some(timestamp_ms));
        prop_assert_eq!(hash_of(&range_key[40..72]).ok(), Some(doc.content));

        // Verify redb allows whole-database commit while turso requires single-namespace
        // condition and readback resolution on ambiguous commits.
        let redb = redb_profile();
        let turso = turso_profile();
        prop_assert!(redb.check_commit(AtomicScope::WholeDatabase, false).is_ok());
        prop_assert!(turso.check_commit(AtomicScope::SingleNamespace, true).is_ok());
        prop_assert!(turso.check_commit(AtomicScope::SingleNamespace, false).is_err());
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Unknown, Some(true)),
            CommitOutcome::Committed
        );
    }
}
