#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Cross-module property-based tests for `id_store::event_types` and
//! `id_store::event_rows`.
//!
//! Producer batch: `id-store-xmod-event-rows-types-20261225-132736-v1` (Refs #4405).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use id_core::rejection::Reason;
use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::{
    Block, BlockKind, Chain, FILE_NAME, Ingest, Refusal, StoreError, be_u64, corrupt, hash_of,
    seq_num,
};
use p2panda_core::Hash;
use proptest::prelude::*;

const CHAIN_ROW_LEN: usize = 8 + 32 + 1;
const BLOCK_HEADER_LEN: usize = 8 + 1 + 8 + 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxOutcome {
    Pending,
    Committed,
    Aborted,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct MemStore {
    tables: BTreeMap<&'static str, BTreeMap<Vec<u8>, Vec<u8>>>,
    multi: BTreeMap<&'static str, BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
}

#[derive(Debug)]
struct MemTxn<'a> {
    store: &'a mut MemStore,
    staged_tables: BTreeMap<&'static str, BTreeMap<Vec<u8>, Vec<u8>>>,
    staged_multi: BTreeMap<&'static str, BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>,
    outcome: &'a mut TxOutcome,
    fail_commit: bool,
    fail_abort: bool,
}

impl<'a> MemTxn<'a> {
    fn new(store: &'a mut MemStore, outcome: &'a mut TxOutcome) -> Self {
        let staged_tables = store.tables.clone();
        let staged_multi = store.multi.clone();
        Self {
            store,
            staged_tables,
            staged_multi,
            outcome,
            fail_commit: false,
            fail_abort: false,
        }
    }
}

impl RowRead for MemTxn<'_> {
    fn get(&mut self, table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self
            .staged_tables
            .get(table)
            .and_then(|rows| rows.get(key))
            .cloned())
    }

    fn multi_values(
        &mut self,
        table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .staged_multi
            .get(table)
            .and_then(|rows| rows.get(key))
            .map(|vals| vals.iter().cloned().collect())
            .unwrap_or_default())
    }

    fn scan_page(
        &mut self,
        table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(rows) = self.staged_tables.get(table) else {
            return Ok(Vec::new());
        };
        let start = after_key.map_or(Bound::Unbounded, |k| Bound::Excluded(k.to_vec()));
        Ok(rows
            .range((start, Bound::Unbounded))
            .take(limit)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
}

impl RowWrite for MemTxn<'_> {
    fn put(&mut self, table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.staged_tables
            .entry(table)
            .or_default()
            .insert(key.to_vec(), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.staged_multi
            .entry(table)
            .or_default()
            .entry(key.to_vec())
            .or_default()
            .insert(value.to_vec());
        Ok(())
    }

    fn remove(&mut self, table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        if let Some(rows) = self.staged_tables.get_mut(table) {
            rows.remove(key);
        }
        Ok(())
    }

    fn multi_remove(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if let Some(rows) = self.staged_multi.get_mut(table)
            && let Some(vals) = rows.get_mut(key)
        {
            vals.remove(value);
            if vals.is_empty() {
                rows.remove(key);
            }
        }
        Ok(())
    }
}

impl EventWriteTransaction for MemTxn<'_> {
    fn commit(self) -> Result<(), StoreError> {
        if self.fail_commit {
            return Err(corrupt("simulated commit failure"));
        }
        self.store.tables = self.staged_tables;
        self.store.multi = self.staged_multi;
        *self.outcome = TxOutcome::Committed;
        Ok(())
    }

    fn abort(self) -> Result<(), StoreError> {
        if self.fail_abort {
            return Err(corrupt("simulated abort failure"));
        }
        *self.outcome = TxOutcome::Aborted;
        Ok(())
    }
}

fn arb_block_kind() -> impl Strategy<Value = BlockKind> {
    prop_oneof![
        Just(BlockKind::PeerKey),
        Just(BlockKind::Ip),
        Just(BlockKind::TopicTag),
    ]
}

fn arb_block() -> impl Strategy<Value = Block> {
    (
        arb_block_kind(),
        proptest::collection::vec(any::<u8>(), 0..=48),
        any::<u64>(),
        ".{0,64}",
        any::<Option<u64>>(),
    )
        .prop_map(|(kind, value, added_at_ms, reason, expires_at_ms)| Block {
            kind,
            value,
            added_at_ms,
            reason,
            expires_at_ms,
        })
}

proptest! {
    #[test]
    fn prop_chain_encode_decode_roundtrip_and_corruption(
        next_seq_raw in any::<u64>(),
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        bad_flag in 2u8..=u8::MAX,
        bad_len_bytes in proptest::collection::vec(any::<u8>(), 0..=80)
            .prop_filter("must not equal CHAIN_ROW_LEN", |v| v.len() != CHAIN_ROW_LEN),
    ) {
        if let Ok(next_seq) = seq_num(next_seq_raw) {
            let head = Hash::from_bytes(head_bytes);
            let chain = Chain {
                next_seq,
                head: Some(head),
                frozen,
            };
            let mut encoded = chain.encode();
            prop_assert_eq!(encoded.len(), CHAIN_ROW_LEN);

            let decoded = Chain::decode(&encoded).expect("valid encoded chain must decode");
            prop_assert_eq!(decoded.next_seq, next_seq);
            prop_assert_eq!(decoded.frozen, frozen);
            if next_seq_raw == 0 {
                prop_assert_eq!(decoded.head, None);
            } else {
                prop_assert_eq!(decoded.head, Some(head));
            }

            // Corrupt frozen flag must fail with StoreError::Corrupt.
            encoded[40] = bad_flag;
            prop_assert!(matches!(Chain::decode(&encoded), Err(StoreError::Corrupt(_))));
        }

        // Wrong-length chain row must always fail with StoreError::Corrupt.
        prop_assert!(matches!(Chain::decode(&bad_len_bytes), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn prop_block_codec_expiry_and_corruption(
        block in arb_block(),
        now_ms in any::<u64>(),
        unknown_tag in 3u8..=u8::MAX,
        bad_expiry_flag in 2u8..=u8::MAX,
        short_len in 0usize..BLOCK_HEADER_LEN,
    ) {
        let key = block.key();
        let encoded = block.encode();

        prop_assert_eq!(key.first().copied(), Some(block.kind.tag()));
        prop_assert_eq!(&key[1..], block.value.as_slice());

        let decoded = Block::decode(&key, &encoded).expect("valid encoded block must decode");
        prop_assert_eq!(&decoded, &block);

        // Expiry is exclusive: active iff permanent or expiry > now_ms.
        let expected_active = block.expires_at_ms.is_none_or(|exp| exp > now_ms);
        prop_assert_eq!(block.is_active(now_ms), expected_active);
        if let Some(exp) = block.expires_at_ms {
            prop_assert!(!block.is_active(exp));
        } else {
            prop_assert!(block.is_active(u64::MAX));
        }

        // Empty key fails.
        prop_assert!(matches!(Block::decode(&[], &encoded), Err(StoreError::Corrupt(_))));

        // Unknown kind tag fails.
        let mut bad_tag_key = key.clone();
        bad_tag_key[0] = unknown_tag;
        prop_assert!(matches!(Block::decode(&bad_tag_key, &encoded), Err(StoreError::Corrupt(_))));

        // Truncated value fails.
        prop_assert!(matches!(
            Block::decode(&key, &encoded[..short_len]),
            Err(StoreError::Corrupt(_))
        ));

        // Bad expiry flag fails.
        let mut bad_flag_val = encoded.clone();
        bad_flag_val[8] = bad_expiry_flag;
        prop_assert!(matches!(Block::decode(&key, &bad_flag_val), Err(StoreError::Corrupt(_))));

        // Trailing extra byte breaks exact reason_len check.
        let mut extra_val = encoded;
        extra_val.push(b'x');
        prop_assert!(matches!(Block::decode(&key, &extra_val), Err(StoreError::Corrupt(_))));

        // Non-UTF-8 reason bytes fail cleanly.
        let mut invalid_utf8 = Vec::with_capacity(BLOCK_HEADER_LEN + 2);
        invalid_utf8.extend_from_slice(&0u64.to_be_bytes());
        invalid_utf8.push(0);
        invalid_utf8.extend_from_slice(&0u64.to_be_bytes());
        invalid_utf8.extend_from_slice(&2u32.to_be_bytes());
        invalid_utf8.extend_from_slice(&[0xFF, 0xFE]);
        prop_assert!(matches!(Block::decode(&key, &invalid_utf8), Err(StoreError::Corrupt(_))));
    }

    #[test]
    fn prop_primitive_codecs_and_reason_mappings(
        n in any::<u64>(),
        hash_bytes in any::<[u8; 32]>(),
        bad_u64 in proptest::collection::vec(any::<u8>(), 0..=24)
            .prop_filter("must not be 8 bytes", |v| v.len() != 8),
        bad_hash in proptest::collection::vec(any::<u8>(), 0..=48)
            .prop_filter("must not be 32 bytes", |v| v.len() != 32),
        malformed_msg in ".{0,32}",
    ) {
        prop_assert_eq!(FILE_NAME, "events.redb");
        prop_assert_eq!(be_u64(&n.to_be_bytes()).expect("8-byte u64 decodes"), n);
        prop_assert!(matches!(be_u64(&bad_u64), Err(StoreError::Corrupt(_))));

        let h = hash_of(&hash_bytes).expect("32-byte hash decodes");
        prop_assert_eq!(h.as_bytes(), hash_bytes.as_slice());
        prop_assert!(matches!(hash_of(&bad_hash), Err(StoreError::Corrupt(_))));

        let malformed = Refusal::Malformed(malformed_msg);
        prop_assert_eq!(malformed.reason(), None);
        prop_assert_eq!(Refusal::Frozen.reason(), Some(Reason::Frozen));
        prop_assert_eq!(Refusal::WaitingFull.reason(), Some(Reason::Waiting));

        prop_assert_eq!(Ingest::Refused(malformed).reason(), None);
        prop_assert_eq!(Ingest::Refused(Refusal::Frozen).reason(), Some(Reason::Frozen));
        prop_assert_eq!(Ingest::Refused(Refusal::WaitingFull).reason(), Some(Reason::Waiting));
        prop_assert_eq!(Ingest::Waiting { id: h }.reason(), Some(Reason::Waiting));
        prop_assert_eq!(
            Ingest::Voided { id: h, released: vec![h] }.reason(),
            Some(Reason::Voided)
        );
        prop_assert_eq!(
            Ingest::Accepted { id: h, released: Vec::new() }.reason(),
            None
        );
        prop_assert_eq!(Ingest::Duplicate { id: h }.reason(), None);
    }

    #[test]
    fn prop_with_write_transaction_commit_abort_and_error_semantics(
        key in proptest::collection::vec(any::<u8>(), 1..=16),
        initial_val in proptest::collection::vec(any::<u8>(), 0..=16),
        updated_val in proptest::collection::vec(any::<u8>(), 0..=16),
        changed in any::<bool>(),
        fail_commit in any::<bool>(),
    ) {
        let mut store = MemStore::default();
        store
            .tables
            .entry("t")
            .or_default()
            .insert(key.clone(), initial_val.clone());

        // Case 1: Ok((result, changed)) with optional commit failure.
        let mut outcome = TxOutcome::Pending;
        let mut txn = MemTxn::new(&mut store, &mut outcome);
        txn.fail_commit = fail_commit;
        let res = with_write_transaction(txn, |rows| {
            rows.put("t", &key, &updated_val)?;
            let read_in_tx = rows.get("t", &key)?;
            Ok(((42u32, read_in_tx), changed))
        });

        if changed && fail_commit {
            prop_assert!(matches!(res, Err(StoreError::Corrupt(_))));
            prop_assert_eq!(outcome, TxOutcome::Pending);
            prop_assert_eq!(store.tables["t"].get(&key), Some(&initial_val));
        } else if changed {
            let ((tag, read_in_tx), did_change) = res.expect("commit succeeds");
            prop_assert_eq!(tag, 42u32);
            prop_assert_eq!(read_in_tx, Some(updated_val.clone()));
            prop_assert!(did_change);
            prop_assert_eq!(outcome, TxOutcome::Committed);
            prop_assert_eq!(store.tables["t"].get(&key), Some(&updated_val));
        } else {
            let ((tag, read_in_tx), did_change) = res.expect("abort succeeds");
            prop_assert_eq!(tag, 42u32);
            prop_assert_eq!(read_in_tx, Some(updated_val));
            prop_assert!(!did_change);
            prop_assert_eq!(outcome, TxOutcome::Aborted);
            prop_assert_eq!(store.tables["t"].get(&key), Some(&initial_val));
        }

        // Case 2: Operation error leaves store untouched and neither commits nor aborts.
        let snapshot = store.clone();
        let mut err_outcome = TxOutcome::Pending;
        let err_txn = MemTxn::new(&mut store, &mut err_outcome);
        let err_res: Result<((), bool), StoreError> = with_write_transaction(err_txn, |rows| {
            rows.remove("t", &key)?;
            Err(corrupt("injected op failure"))
        });
        prop_assert!(matches!(err_res, Err(StoreError::Corrupt(_))));
        prop_assert_eq!(err_outcome, TxOutcome::Pending);
        prop_assert_eq!(store, snapshot);
    }

    #[test]
    fn prop_row_read_scan_all_pagination_and_multimap(
        row_count in 0usize..=280,
        multi_vals in proptest::collection::vec(
            proptest::collection::vec(any::<u8>(), 0..=8),
            0..=16,
        ),
    ) {
        let mut store = MemStore::default();
        let mut outcome = TxOutcome::Pending;
        let txn = MemTxn::new(&mut store, &mut outcome);

        let expected: BTreeMap<Vec<u8>, Vec<u8>> = (0..row_count)
            .map(|i| {
                let idx = u64::try_from(i).expect("usize fits in u64");
                (
                    idx.to_be_bytes().to_vec(),
                    vec![u8::try_from(i % 251).expect("mod 251 fits u8")],
                )
            })
            .collect();
        let expected_multi: BTreeSet<Vec<u8>> = multi_vals.iter().cloned().collect();
        let first_multi = expected_multi.iter().next().cloned();

        let ((zero_page, scanned, got_multi, after_remove), did_change) =
            with_write_transaction(txn, |rows| {
                for (k, v) in &expected {
                    rows.put("paged", k, v)?;
                }
                for v in &multi_vals {
                    rows.multi_put("mm", b"k", v)?;
                }

                let zero_page = rows.scan_page("paged", None, 0)?;
                let scanned = rows.scan_all("paged")?;
                let got_multi = rows.multi_values("mm", b"k")?;
                let after_remove = if let Some(first) = &first_multi {
                    rows.multi_remove("mm", b"k", first)?;
                    Some(rows.multi_values("mm", b"k")?)
                } else {
                    None
                };
                Ok(((zero_page, scanned, got_multi, after_remove), true))
            })
            .expect("transaction commits");

        prop_assert!(did_change);
        prop_assert_eq!(outcome, TxOutcome::Committed);
        prop_assert!(zero_page.is_empty());

        let expected_vec: Vec<(Vec<u8>, Vec<u8>)> =
            expected.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        prop_assert_eq!(scanned, expected_vec);

        let expected_multi_vec: Vec<Vec<u8>> = expected_multi.iter().cloned().collect();
        prop_assert_eq!(got_multi, expected_multi_vec);

        if let (Some(first), Some(remaining)) = (first_multi, after_remove) {
            prop_assert_eq!(remaining.len(), expected_multi.len() - 1);
            prop_assert!(!remaining.contains(&first));
        }
    }

    #[test]
    fn prop_cross_module_chain_and_block_persistence_via_event_rows(
        author_key in any::<[u8; 32]>(),
        next_seq_raw in 1u64..=100_000,
        head_bytes in any::<[u8; 32]>(),
        frozen in any::<bool>(),
        blocks in proptest::collection::vec(arb_block(), 1..=8),
        now_ms in any::<u64>(),
    ) {
        let mut store = MemStore::default();
        let next_seq = seq_num(next_seq_raw).expect("bounded u64 fits SeqNum");
        let chain = Chain {
            next_seq,
            head: Some(Hash::from_bytes(head_bytes)),
            frozen,
        };

        // Persist Chain and Block rows in one committed write transaction.
        let mut commit_outcome = TxOutcome::Pending;
        let commit_txn = MemTxn::new(&mut store, &mut commit_outcome);
        let _ = with_write_transaction(commit_txn, |rows| {
            let encoded_chain = chain.encode();
            rows.put("chains", &author_key, &encoded_chain)?;
            for block in &blocks {
                rows.put("blocks", &block.key(), &block.encode())?;
            }
            Ok(((), true))
        })
        .expect("persistence commit succeeds");
        prop_assert_eq!(commit_outcome, TxOutcome::Committed);

        // Aborted delete transaction must leave all persisted rows intact.
        let mut abort_outcome = TxOutcome::Pending;
        let abort_txn = MemTxn::new(&mut store, &mut abort_outcome);
        let _ = with_write_transaction(abort_txn, |rows| {
            rows.remove("chains", &author_key)?;
            for block in &blocks {
                rows.remove("blocks", &block.key())?;
            }
            Ok(((), false))
        })
        .expect("abort succeeds");
        prop_assert_eq!(abort_outcome, TxOutcome::Aborted);

        // Read back through RowRead and decode every Chain and Block row.
        let mut read_outcome = TxOutcome::Pending;
        let read_txn = MemTxn::new(&mut store, &mut read_outcome);
        let ((decoded_chain, decoded_blocks), _) = with_write_transaction(read_txn, |rows| {
            let chain_bytes = rows
                .get("chains", &author_key)?
                .ok_or_else(|| corrupt("missing chain row"))?;
            let decoded_chain = Chain::decode(&chain_bytes)?;

            let scanned_blocks = rows.scan_all("blocks")?;
            let mut decoded_blocks = Vec::with_capacity(scanned_blocks.len());
            for (raw_key, raw_val) in scanned_blocks {
                let decoded_block = Block::decode(&raw_key, &raw_val)?;
                decoded_blocks.push((raw_key, decoded_block));
            }
            Ok(((decoded_chain, decoded_blocks), false))
        })
        .expect("read-only abort succeeds");

        prop_assert_eq!(read_outcome, TxOutcome::Aborted);
        prop_assert_eq!(decoded_chain, chain);

        let expected_blocks: BTreeMap<Vec<u8>, Block> =
            blocks.iter().map(|b| (b.key(), b.clone())).collect();
        prop_assert_eq!(decoded_blocks.len(), expected_blocks.len());
        for (raw_key, decoded_block) in decoded_blocks {
            let expected = expected_blocks
                .get(&raw_key)
                .expect("scanned key must match inserted block");
            prop_assert_eq!(&decoded_block, expected);
            prop_assert_eq!(
                decoded_block.is_active(now_ms),
                expected.is_active(now_ms)
            );
        }
    }
}
