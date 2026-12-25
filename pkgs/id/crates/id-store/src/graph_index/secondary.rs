//! Secondary covering index writes, incremental retractions, Willow 3D
//! zig-zag scans and prefix pruning, and full 9-data-table (+ meta) `verify_all`.

use std::collections::BTreeMap;
use std::ops::Bound;

use id_core::tuple::TupleEncoder;
use redb::{
    ReadOnlyTable, ReadableDatabase, ReadableTable, ReadableTableMetadata, WriteTransaction,
};

use super::codec::{
    AUTHOR_SEQ_DIGEST_CONTEXT, RETRACTION_DIGEST_CONTEXT, TAG_AUTHOR_SEQ, TAG_RETRACTIONS,
    TAG_TYPE_TIME, TAG_WILLOW_3D, TYPE_TIME_DIGEST_CONTEXT, WILLOW_3D_DIGEST_CONTEXT,
    author_seq_fingerprint, author_seq_key, bound_as_ref, bounds_are_empty, decode_author_seq,
    decode_retraction, decode_row, decode_type_time, decode_willow_3d, encode_continuation,
    kv_digest, path_matches, prefix_upper_bound, resume_author_seq, resume_retractions,
    resume_type_time, resume_willow_3d, retraction_fingerprint, retraction_key, retraction_prefix,
    row_digest, row_key, type_time_fingerprint, type_time_key, willow_3d_fingerprint,
    willow_3d_key, willow_3d_value, willow_seek_prefix, xor_into,
};
use super::types::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, FullIndexState, IndexBatch,
    IndexCommitResult, IndexDurability, IndexError, IndexState, IndexedTriple, Order,
    RetractionEntry, RetractionQuery, ScanCost, ScanDirection, SecondaryScanPage, TypeTimeEntry,
    TypeTimeQuery, Willow3dQuery, WillowEntry, check_limit, check_range, corrupt, storage,
    validate_type_time, validate_willow,
};
use super::{
    AUTHOR_SEQ, FrontierDelta, GRAPH_ASSERTIONS, GRAPH_FRONTIERS, GraphIndex, META,
    META_AUTHOR_SEQ_COUNT, META_AUTHOR_SEQ_DIGEST, META_RETRACTIONS_COUNT, META_RETRACTIONS_DIGEST,
    META_TYPE_TIME_COUNT, META_TYPE_TIME_DIGEST, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST,
    RETRACTIONS, TYPE_TIME, WILLOW_3D, assertion_id_key, assertion_record_prefix,
    decode_assertion_id_key, decode_assertion_terms,
};

enum ExistingValue {
    Absent,
    Same,
    Different,
}

impl GraphIndex {
    /// Atomically replaces all nine data tables and metadata (12 rows incl. `epoch`) from `batch`.
    pub fn rebuild_all(&self, batch: IndexBatch) -> Result<FullIndexState, IndexError> {
        for entry in &batch.type_time {
            validate_type_time(entry)?;
        }
        for entry in &batch.willow_3d {
            validate_willow(entry)?;
        }
        let txn = self.db.begin_write().map_err(storage)?;
        for order in Order::ALL {
            txn.delete_table(order.table()).map_err(storage)?;
        }
        txn.delete_table(TYPE_TIME).map_err(storage)?;
        txn.delete_table(AUTHOR_SEQ).map_err(storage)?;
        txn.delete_table(WILLOW_3D).map_err(storage)?;
        txn.delete_table(RETRACTIONS).map_err(storage)?;
        txn.delete_table(GRAPH_ASSERTIONS).map_err(storage)?;
        txn.delete_table(GRAPH_FRONTIERS).map_err(storage)?;
        txn.delete_table(META).map_err(storage)?;
        let _ = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
        let _ = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;

        let mut state = FullIndexState::default();
        Self::write_primary_rows_sorted(&txn, batch.triples, &mut state.triples)?;
        Self::write_type_time_rows_sorted(&txn, batch.type_time, &mut state.type_time)?;
        Self::write_author_seq_rows_sorted(&txn, batch.author_seq, &mut state.author_seq)?;
        Self::write_willow_3d_rows_sorted(&txn, batch.willow_3d, &mut state.willow_3d)?;
        Self::write_retraction_rows(&txn, batch.retractions, &mut state.retractions)?;
        Self::write_all_meta(&txn, &state)?;
        Self::write_epoch(&txn, 1)?;
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Atomically appends a multi-table batch to an available index.
    pub fn append_batch(&self, batch: IndexBatch) -> Result<FullIndexState, IndexError> {
        self.commit_batch(batch, IndexDurability::Immediate)
            .map(|r| r.state)
    }

    /// Atomically commits retractions (applied first so retracted assertions are never
    /// resurrected), primary assertions, and secondary entries under `durability`.
    ///
    /// # Errors
    ///
    /// [`IndexError`] on validation, value conflict, unavailable/corrupt index, or storage error.
    pub fn commit_batch(
        &self,
        batch: IndexBatch,
        durability: IndexDurability,
    ) -> Result<IndexCommitResult, IndexError> {
        for entry in &batch.type_time {
            validate_type_time(entry)?;
        }
        for entry in &batch.willow_3d {
            validate_willow(entry)?;
        }
        let mut txn = self.db.begin_write().map_err(storage)?;
        txn.set_durability(durability.as_redb()).map_err(storage)?;
        let (mut state, prev_epoch) = Self::full_meta_write(&txn)?;
        let retracted =
            Self::write_retraction_rows(&txn, batch.retractions, &mut state.retractions)?;
        let applied = Self::write_primary_rows(&txn, batch.triples, &mut state.triples)?;
        Self::write_type_time_rows(&txn, batch.type_time, &mut state.type_time)?;
        Self::write_author_seq_rows(&txn, batch.author_seq, &mut state.author_seq)?;
        Self::write_willow_3d_rows(&txn, batch.willow_3d, &mut state.willow_3d)?;
        Self::write_all_meta(&txn, &state)?;
        let new_epoch = prev_epoch + 1;
        Self::write_epoch(&txn, new_epoch)?;
        txn.commit().map_err(storage)?;
        Ok(IndexCommitResult {
            prev_epoch,
            new_epoch,
            state,
            applied,
            retracted,
        })
    }

    /// Atomically appends entries to `graph_type_time`.
    pub fn append_type_time(
        &self,
        entries: impl IntoIterator<Item = TypeTimeEntry>,
    ) -> Result<IndexState, IndexError> {
        let entries: Vec<TypeTimeEntry> = entries.into_iter().collect();
        for entry in &entries {
            validate_type_time(entry)?;
        }
        let txn = self.db.begin_write().map_err(storage)?;
        let (full, epoch) = Self::full_meta_write(&txn)?;
        let mut state = full.type_time;
        Self::write_type_time_rows(&txn, entries, &mut state)?;
        Self::write_meta_pair(&txn, META_TYPE_TIME_COUNT, META_TYPE_TIME_DIGEST, &state)?;
        Self::write_epoch(&txn, epoch + 1)?;
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Atomically appends entries to `graph_author_seq`.
    pub fn append_author_seq(
        &self,
        entries: impl IntoIterator<Item = AuthorSeqEntry>,
    ) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_write().map_err(storage)?;
        let (full, epoch) = Self::full_meta_write(&txn)?;
        let mut state = full.author_seq;
        Self::write_author_seq_rows(&txn, entries, &mut state)?;
        Self::write_meta_pair(&txn, META_AUTHOR_SEQ_COUNT, META_AUTHOR_SEQ_DIGEST, &state)?;
        Self::write_epoch(&txn, epoch + 1)?;
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Atomically appends entries to `graph_willow_3d`.
    pub fn append_willow_3d(
        &self,
        entries: impl IntoIterator<Item = WillowEntry>,
    ) -> Result<IndexState, IndexError> {
        let entries: Vec<WillowEntry> = entries.into_iter().collect();
        for entry in &entries {
            validate_willow(entry)?;
        }
        let txn = self.db.begin_write().map_err(storage)?;
        let (full, epoch) = Self::full_meta_write(&txn)?;
        let mut state = full.willow_3d;
        Self::write_willow_3d_rows(&txn, entries, &mut state)?;
        Self::write_meta_pair(&txn, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST, &state)?;
        Self::write_epoch(&txn, epoch + 1)?;
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Atomically records one incremental retraction tombstone in `graph_retractions`.
    pub fn retract(&self, entry: RetractionEntry) -> Result<IndexState, IndexError> {
        self.retract_batch(std::iter::once(entry))
    }

    /// Atomically records a batch of incremental retractions in `graph_retractions`.
    pub fn retract_batch(
        &self,
        entries: impl IntoIterator<Item = RetractionEntry>,
    ) -> Result<IndexState, IndexError> {
        let txn = self.db.begin_write().map_err(storage)?;
        let (full, epoch) = Self::full_meta_write(&txn)?;
        let mut state = full.retractions;
        let prev_count = state.count;
        let retracted = Self::write_retraction_rows(&txn, entries, &mut state)?;
        Self::write_meta_pair(
            &txn,
            META_RETRACTIONS_COUNT,
            META_RETRACTIONS_DIGEST,
            &state,
        )?;
        if !retracted.is_empty() || state.count != prev_count {
            Self::write_epoch(&txn, epoch + 1)?;
        }
        txn.commit().map_err(storage)?;
        Ok(state)
    }

    /// Atomically prunes `graph_willow_3d` entries matching
    /// `(namespace_id, subspace_id, path_prefix, exact_path)` with
    /// `timestamp < before_timestamp`, updating `graph_index_meta` in the same
    /// transaction. Returns the number of pruned entries.
    pub fn prune_willow_prefix(
        &self,
        namespace_id: [u8; 32],
        subspace_id: Option<[u8; 32]>,
        path_prefix: &[u8],
        exact_path: bool,
        before_timestamp: u64,
    ) -> Result<u64, IndexError> {
        let txn = self.db.begin_write().map_err(storage)?;
        let (full, _) = Self::full_meta_write(&txn)?;
        if before_timestamp == 0 {
            return Ok(0);
        }
        let seek_prefix =
            willow_seek_prefix(&namespace_id, subspace_id.as_ref(), path_prefix, exact_path);
        let upper = if let Some(sub) = subspace_id
            && exact_path
        {
            Bound::Excluded(
                TupleEncoder::new()
                    .bytes(&namespace_id)
                    .bytes(&sub)
                    .bytes(path_prefix)
                    .bytes(&before_timestamp.to_be_bytes())
                    .build(),
            )
        } else {
            prefix_upper_bound(&seek_prefix)
        };
        let mut state = full.willow_3d;

        let mut to_remove: Vec<(Vec<u8>, [u8; 32])> = Vec::new();
        {
            let table = txn.open_table(WILLOW_3D).map_err(storage)?;
            let mut current_lower = Bound::Included(seek_prefix.clone());
            'seek: loop {
                let lower_ref = bound_as_ref(&current_lower);
                let upper_ref = bound_as_ref(&upper);
                if bounds_are_empty(lower_ref, upper_ref) {
                    break;
                }
                for entry in table.range((lower_ref, upper_ref)).map_err(storage)? {
                    let (key_guard, val_guard) = entry.map_err(storage)?;
                    let key_bytes = key_guard.value();
                    if !key_bytes.starts_with(&seek_prefix) {
                        break 'seek;
                    }
                    let val_bytes = val_guard.value();
                    let row = decode_willow_3d(key_bytes, val_bytes)?;

                    if let Some(jump) = willow_skip_jump(
                        &row,
                        key_bytes,
                        subspace_id,
                        path_prefix,
                        exact_path,
                        None,
                        Some(before_timestamp),
                    )? {
                        match jump {
                            WillowJump::Stop => break 'seek,
                            WillowJump::Seek(next_key) => {
                                current_lower = Bound::Included(next_key);
                                continue 'seek;
                            }
                        }
                    }

                    let digest = kv_digest(WILLOW_3D_DIGEST_CONTEXT, key_bytes, val_bytes);
                    to_remove.push((key_bytes.to_vec(), digest));
                }
                break;
            }
        }

        let mut pruned = 0_u64;
        if !to_remove.is_empty() {
            let mut table = txn.open_table(WILLOW_3D).map_err(storage)?;
            for (key, digest) in to_remove {
                if table.remove(key.as_slice()).map_err(storage)?.is_some() {
                    state.count = state
                        .count
                        .checked_sub(1)
                        .ok_or_else(|| corrupt("willow_3d", "row count underflow during prune"))?;
                    xor_into(&mut state.digest, &digest);
                    pruned += 1;
                }
            }
            drop(table);
            Self::write_meta_pair(&txn, META_WILLOW_3D_COUNT, META_WILLOW_3D_DIGEST, &state)?;
            let ep = {
                let meta = txn.open_table(META).map_err(storage)?;
                Self::epoch_from(&meta)?
            };
            Self::write_epoch(&txn, ep + 1)?;
        }
        txn.commit().map_err(storage)?;
        Ok(pruned)
    }

    fn write_type_time_rows(
        txn: &WriteTransaction,
        entries: impl IntoIterator<Item = TypeTimeEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut table = txn.open_table(TYPE_TIME).map_err(storage)?;
        for entry in entries {
            let key = type_time_key(&entry);
            let val = entry.summary_bytes.as_slice();
            let existing = match table.get(key.as_slice()).map_err(storage)? {
                None => ExistingValue::Absent,
                Some(guard) if guard.value() == val => ExistingValue::Same,
                Some(_) => ExistingValue::Different,
            };
            match existing {
                ExistingValue::Same => continue,
                ExistingValue::Different => {
                    return Err(IndexError::Conflict {
                        table: "type_time",
                        problem: "conflicting summary bytes for existing key",
                    });
                }
                ExistingValue::Absent => {}
            }
            table.insert(key.as_slice(), val).map_err(storage)?;
            state.count += 1;
            xor_into(
                &mut state.digest,
                &kv_digest(TYPE_TIME_DIGEST_CONTEXT, &key, val),
            );
        }
        Ok(())
    }

    fn write_author_seq_rows(
        txn: &WriteTransaction,
        entries: impl IntoIterator<Item = AuthorSeqEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut table = txn.open_table(AUTHOR_SEQ).map_err(storage)?;
        for entry in entries {
            let key = author_seq_key(&entry);
            let fresh = table.insert(key.as_slice(), ()).map_err(storage)?.is_none();
            if !fresh {
                continue;
            }
            state.count += 1;
            xor_into(
                &mut state.digest,
                &blake3::derive_key(AUTHOR_SEQ_DIGEST_CONTEXT, &key),
            );
        }
        Ok(())
    }

    fn write_willow_3d_rows(
        txn: &WriteTransaction,
        entries: impl IntoIterator<Item = WillowEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut table = txn.open_table(WILLOW_3D).map_err(storage)?;
        for entry in entries {
            let key = willow_3d_key(&entry);
            let val = willow_3d_value(&entry);
            let existing = match table.get(key.as_slice()).map_err(storage)? {
                None => ExistingValue::Absent,
                Some(guard) if guard.value() == val.as_slice() => ExistingValue::Same,
                Some(_) => ExistingValue::Different,
            };
            match existing {
                ExistingValue::Same => continue,
                ExistingValue::Different => {
                    return Err(IndexError::Conflict {
                        table: "willow_3d",
                        problem: "conflicting payload metadata for existing key",
                    });
                }
                ExistingValue::Absent => {}
            }
            table
                .insert(key.as_slice(), val.as_slice())
                .map_err(storage)?;
            state.count += 1;
            xor_into(
                &mut state.digest,
                &kv_digest(WILLOW_3D_DIGEST_CONTEXT, &key, &val),
            );
        }
        Ok(())
    }

    fn write_type_time_rows_sorted(
        txn: &WriteTransaction,
        entries: Vec<TypeTimeEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut keyed: Vec<(Vec<u8>, Vec<u8>)> = entries
            .into_iter()
            .map(|e| (type_time_key(&e), e.summary_bytes))
            .collect();
        keyed.sort_by(|(a, _), (b, _)| a.cmp(b));
        let mut table = txn.open_table(TYPE_TIME).map_err(storage)?;
        let mut prev: Option<(Vec<u8>, Vec<u8>)> = None;
        for (key, val) in keyed {
            if let Some((pk, pv)) = &prev
                && *pk == key
            {
                if *pv == val {
                    continue;
                }
                return Err(IndexError::Conflict {
                    table: "type_time",
                    problem: "conflicting summary bytes for existing key",
                });
            }
            table
                .insert(key.as_slice(), val.as_slice())
                .map_err(storage)?;
            state.count += 1;
            xor_into(
                &mut state.digest,
                &kv_digest(TYPE_TIME_DIGEST_CONTEXT, &key, &val),
            );
            prev = Some((key, val));
        }
        Ok(())
    }

    fn write_author_seq_rows_sorted(
        txn: &WriteTransaction,
        entries: Vec<AuthorSeqEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut keys: Vec<Vec<u8>> = entries.iter().map(author_seq_key).collect();
        keys.sort();
        keys.dedup();
        let mut table = txn.open_table(AUTHOR_SEQ).map_err(storage)?;
        for key in &keys {
            table.insert(key.as_slice(), ()).map_err(storage)?;
            state.count += 1;
            xor_into(
                &mut state.digest,
                &blake3::derive_key(AUTHOR_SEQ_DIGEST_CONTEXT, key),
            );
        }
        Ok(())
    }

    fn write_willow_3d_rows_sorted(
        txn: &WriteTransaction,
        entries: Vec<WillowEntry>,
        state: &mut IndexState,
    ) -> Result<(), IndexError> {
        let mut keyed: Vec<(Vec<u8>, [u8; 72])> = entries
            .iter()
            .map(|e| (willow_3d_key(e), willow_3d_value(e)))
            .collect();
        keyed.sort_by(|(a, _), (b, _)| a.cmp(b));
        let mut table = txn.open_table(WILLOW_3D).map_err(storage)?;
        let mut prev: Option<(Vec<u8>, [u8; 72])> = None;
        for (key, val) in keyed {
            if let Some((pk, pv)) = &prev
                && *pk == key
            {
                if *pv == val {
                    continue;
                }
                return Err(IndexError::Conflict {
                    table: "willow_3d",
                    problem: "conflicting payload metadata for existing key",
                });
            }
            table
                .insert(key.as_slice(), val.as_slice())
                .map_err(storage)?;
            state.count += 1;
            xor_into(
                &mut state.digest,
                &kv_digest(WILLOW_3D_DIGEST_CONTEXT, &key, &val),
            );
            prev = Some((key, val));
        }
        Ok(())
    }

    fn write_retraction_rows(
        txn: &WriteTransaction,
        entries: impl IntoIterator<Item = RetractionEntry>,
        state: &mut IndexState,
    ) -> Result<Vec<IndexedTriple>, IndexError> {
        let mut table = txn.open_table(RETRACTIONS).map_err(storage)?;
        let aids = txn.open_table(GRAPH_ASSERTIONS).map_err(storage)?;
        let mut frontiers = txn.open_table(GRAPH_FRONTIERS).map_err(storage)?;
        let mut deltas: BTreeMap<[u8; 32], FrontierDelta> = BTreeMap::new();
        let mut retracted = Vec::new();
        for entry in entries {
            let mut newly_hidden = Vec::new();
            match entry.target_index {
                Some(idx) => {
                    let ak = AssertionKey {
                        record: entry.target_record,
                        index: idx,
                    };
                    if !Self::is_assertion_retracted_write(&table, entry.graph, ak)? {
                        let pfx = assertion_id_key(&entry.graph, ak);
                        for item in aids
                            .range((Bound::Included(pfx.as_slice()), Bound::Unbounded))
                            .map_err(storage)?
                        {
                            let (k, v) = item.map_err(storage)?;
                            if !k.value().starts_with(&pfx) {
                                break;
                            }
                            let (s, p, o) = decode_assertion_terms(v.value())?;
                            newly_hidden.push(IndexedTriple {
                                key: ak,
                                graph: entry.graph,
                                subject: s,
                                predicate: p,
                                object: o,
                            });
                        }
                    }
                }
                None => {
                    let pfx = assertion_record_prefix(&entry.graph, &entry.target_record);
                    for item in aids
                        .range((Bound::Included(pfx.as_slice()), Bound::Unbounded))
                        .map_err(storage)?
                    {
                        let (k, v) = item.map_err(storage)?;
                        if !k.value().starts_with(&pfx) {
                            break;
                        }
                        let (g, ak, _) = decode_assertion_id_key(k.value())?;
                        if !Self::is_assertion_retracted_write(&table, g, ak)? {
                            let (s, p, o) = decode_assertion_terms(v.value())?;
                            newly_hidden.push(IndexedTriple {
                                key: ak,
                                graph: g,
                                subject: s,
                                predicate: p,
                                object: o,
                            });
                        }
                    }
                }
            }
            let key = retraction_key(&entry);
            let fresh = table.insert(key.as_slice(), ()).map_err(storage)?.is_none();
            if !fresh {
                continue;
            }
            state.count += 1;
            xor_into(
                &mut state.digest,
                &blake3::derive_key(RETRACTION_DIGEST_CONTEXT, &key),
            );
            for triple in newly_hidden {
                let d = row_digest(&triple);
                let delta = deltas.entry(triple.graph).or_default();
                delta.count += 1;
                delta.ops += 1;
                xor_into(&mut delta.digest, &d);
                retracted.push(triple);
            }
        }
        Self::apply_frontier_deltas(&mut frontiers, &deltas, false)?;
        Ok(retracted)
    }

    /// Returns whether assertion `(graph, key)` is retracted (either via a
    /// whole-record tombstone or a per-assertion tombstone).
    pub fn is_retracted(&self, graph: [u8; 32], key: AssertionKey) -> Result<bool, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        if retractions.is_empty().map_err(storage)? {
            return Ok(false);
        }
        Self::is_assertion_retracted_in_txn(&retractions, graph, key)
    }

    /// Returns whether `record` in `graph` has a whole-record tombstone.
    pub fn is_record_retracted(
        &self,
        graph: [u8; 32],
        record: [u8; 32],
    ) -> Result<bool, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        if retractions.is_empty().map_err(storage)? {
            return Ok(false);
        }
        Self::is_record_retracted_in_txn(&retractions, graph, record)
    }

    /// Reads one bounded page of `graph_type_time` matching `query`.
    pub fn scan_type_time(
        &self,
        query: &TypeTimeQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<TypeTimeEntry>, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_bytes(&txn, TYPE_TIME, "type_time")?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        scan_type_time_tables(&table, &retractions, query, after, limit)
    }

    /// Reads one bounded page of `graph_author_seq` matching `query`.
    pub fn scan_author_seq(
        &self,
        query: &AuthorSeqQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<AuthorSeqEntry>, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_unit(&txn, AUTHOR_SEQ, "author_seq")?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        scan_author_seq_tables(&table, &retractions, query, after, limit)
    }

    /// Reads one bounded page of `graph_willow_3d` matching the 3D Area `query`,
    /// using O(log N) zig-zag B-tree seeks to skip out-of-range paths and
    /// timestamps.
    pub fn scan_willow_3d(
        &self,
        query: &Willow3dQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<WillowEntry>, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_bytes(&txn, WILLOW_3D, "willow_3d")?;
        let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
        scan_willow_3d_tables(&table, &retractions, query, after, limit)
    }

    /// Reads one bounded page of `graph_retractions` matching `query`.
    pub fn scan_retractions(
        &self,
        query: &RetractionQuery,
        after: Option<&Continuation>,
        limit: usize,
    ) -> Result<SecondaryScanPage<RetractionEntry>, IndexError> {
        check_limit(limit)?;
        let prefix = retraction_prefix(query);
        let last = after
            .map(|c| resume_retractions(c, query, &prefix))
            .transpose()?;

        let txn = self.db.begin_read().map_err(storage)?;
        Self::full_meta(&txn)?;
        let table = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;

        let lower = last
            .as_deref()
            .map_or(Bound::Included(prefix.as_slice()), Bound::Excluded);
        let upper_owned = prefix_upper_bound(&prefix);
        let upper = bound_as_ref(&upper_owned);

        let mut rows = Vec::new();
        let mut cost = ScanCost::default();
        let mut last_key = None;
        let mut more = false;
        if !bounds_are_empty(lower, upper) {
            for entry in table.range((lower, upper)).map_err(storage)? {
                let (key_guard, _) = entry.map_err(storage)?;
                let key = key_guard.value();
                if !key.starts_with(&prefix) {
                    break;
                }
                cost.scanned_rows += 1;
                cost.scanned_bytes += key.len() as u64;
                let row = decode_retraction(key)?;
                if rows.len() == limit {
                    more = true;
                    break;
                }
                rows.push(row);
                last_key = Some(key.to_vec());
            }
        }
        let next = match (more, last_key) {
            (true, Some(last)) => Some(encode_continuation(
                TAG_RETRACTIONS,
                &retraction_fingerprint(query),
                &last,
            )),
            _ => None,
        };
        Ok(SecondaryScanPage { rows, next, cost })
    }

    /// Checks that every one of the nine data tables holds exactly its
    /// recorded count, per-graph frontier (for `graph_frontiers`), and
    /// order-independent digest, and that every stored key and value is
    /// well-formed and canonical.
    pub fn verify_all(&self) -> Result<FullIndexState, IndexError> {
        let txn = self.db.begin_read().map_err(storage)?;
        let state = Self::full_meta(&txn)?;

        for order in Order::ALL {
            let table = Self::open_read_unit(&txn, order.table(), order.name())?;
            let mut found = IndexState::default();
            for entry in table.iter().map_err(storage)? {
                let (key, _) = entry.map_err(storage)?;
                let row = decode_row(key.value(), order)?;
                if row_key(&row, order) != key.value() {
                    return Err(corrupt(order.name(), "key is not in canonical form"));
                }
                found.count += 1;
                xor_into(&mut found.digest, &row_digest(&row));
            }
            check_table_state(order.name(), found, state.triples)?;
        }

        {
            let table = Self::open_read_bytes(&txn, TYPE_TIME, "type_time")?;
            let mut found = IndexState::default();
            for entry in table.iter().map_err(storage)? {
                let (key, val) = entry.map_err(storage)?;
                let row = decode_type_time(key.value(), val.value())?;
                if type_time_key(&row) != key.value() {
                    return Err(corrupt("type_time", "key is not in canonical form"));
                }
                found.count += 1;
                xor_into(
                    &mut found.digest,
                    &kv_digest(TYPE_TIME_DIGEST_CONTEXT, key.value(), val.value()),
                );
            }
            check_table_state("type_time", found, state.type_time)?;
        }

        {
            let table = Self::open_read_unit(&txn, AUTHOR_SEQ, "author_seq")?;
            let mut found = IndexState::default();
            for entry in table.iter().map_err(storage)? {
                let (key, _) = entry.map_err(storage)?;
                let row = decode_author_seq(key.value())?;
                if author_seq_key(&row) != key.value() {
                    return Err(corrupt("author_seq", "key is not in canonical form"));
                }
                found.count += 1;
                xor_into(
                    &mut found.digest,
                    &blake3::derive_key(AUTHOR_SEQ_DIGEST_CONTEXT, key.value()),
                );
            }
            check_table_state("author_seq", found, state.author_seq)?;
        }

        {
            let table = Self::open_read_bytes(&txn, WILLOW_3D, "willow_3d")?;
            let mut found = IndexState::default();
            for entry in table.iter().map_err(storage)? {
                let (key, val) = entry.map_err(storage)?;
                let row = decode_willow_3d(key.value(), val.value())?;
                if willow_3d_key(&row) != key.value() {
                    return Err(corrupt("willow_3d", "key is not in canonical form"));
                }
                if willow_3d_value(&row) != val.value() {
                    return Err(corrupt("willow_3d", "value is not in canonical form"));
                }
                found.count += 1;
                xor_into(
                    &mut found.digest,
                    &kv_digest(WILLOW_3D_DIGEST_CONTEXT, key.value(), val.value()),
                );
            }
            check_table_state("willow_3d", found, state.willow_3d)?;
        }

        {
            let table = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
            let mut found = IndexState::default();
            for entry in table.iter().map_err(storage)? {
                let (key, _) = entry.map_err(storage)?;
                let row = decode_retraction(key.value())?;
                if retraction_key(&row) != key.value() {
                    return Err(corrupt("retractions", "key is not in canonical form"));
                }
                found.count += 1;
                xor_into(
                    &mut found.digest,
                    &blake3::derive_key(RETRACTION_DIGEST_CONTEXT, key.value()),
                );
            }
            check_table_state("retractions", found, state.retractions)?;
        }

        {
            let assertions = Self::open_read_bytes(&txn, GRAPH_ASSERTIONS, "graph_assertions")?;
            let frontiers = Self::open_read_bytes(&txn, GRAPH_FRONTIERS, "graph_frontiers")?;
            let retractions = Self::open_read_unit(&txn, RETRACTIONS, "retractions")?;
            let mut total_a = IndexState::default();
            let mut expected_frontiers: BTreeMap<[u8; 32], IndexState> = BTreeMap::new();
            let mut graph_has_ret: BTreeMap<[u8; 32], bool> = BTreeMap::new();
            for entry in assertions.iter().map_err(storage)? {
                let (k, v) = entry.map_err(storage)?;
                let (graph, key, key_digest) = decode_assertion_id_key(k.value())?;
                let (subject, predicate, object) = decode_assertion_terms(v.value())?;
                let t = IndexedTriple {
                    key,
                    graph,
                    subject,
                    predicate,
                    object,
                };
                let d = row_digest(&t);
                if d != key_digest {
                    return Err(corrupt("graph_assertions", "key digest differs from row"));
                }
                total_a.count += 1;
                xor_into(&mut total_a.digest, &d);
                let has_ret = match graph_has_ret.get(&graph) {
                    Some(&cached) => cached,
                    None => {
                        let probed = Self::graph_has_retractions_in_txn(&retractions, &graph)?;
                        graph_has_ret.insert(graph, probed);
                        probed
                    }
                };
                if !(has_ret && Self::is_assertion_retracted_in_txn(&retractions, graph, key)?) {
                    let gf = expected_frontiers.entry(graph).or_default();
                    gf.count += 1;
                    xor_into(&mut gf.digest, &d);
                }
            }
            check_table_state("graph_assertions", total_a, state.triples)?;
            for entry in frontiers.iter().map_err(storage)? {
                let (k, v) = entry.map_err(storage)?;
                let graph = <[u8; 32]>::try_from(k.value())
                    .map_err(|_| corrupt("graph_frontiers", "bad graph key"))?;
                let gf = super::decode_frontier(v.value())?;
                let expected = expected_frontiers.remove(&graph).unwrap_or_default();
                if gf.count != expected.count || gf.digest != expected.digest {
                    return Err(corrupt(
                        "graph_frontiers",
                        "live frontier differs from active assertions",
                    ));
                }
            }
            if !expected_frontiers.is_empty() {
                return Err(corrupt(
                    "graph_frontiers",
                    "missing live frontier for active assertions",
                ));
            }
        }

        Ok(state)
    }
}

fn check_table_state(
    table: &'static str,
    found: IndexState,
    expected: IndexState,
) -> Result<(), IndexError> {
    if found.count != expected.count {
        return Err(corrupt(table, "row count differs from meta"));
    }
    if found.digest != expected.digest {
        return Err(corrupt(table, "row set differs from meta"));
    }
    Ok(())
}

enum WillowJump {
    Stop,
    Seek(Vec<u8>),
}

/// Computes the next O(log N) B-tree seek target when `row` falls outside the
/// active Willow 3D path or timestamp filter, enforcing strict `jump > key_bytes`.
fn willow_skip_jump(
    row: &WillowEntry,
    key_bytes: &[u8],
    subspace_id: Option<[u8; 32]>,
    path_prefix: &[u8],
    exact_path: bool,
    time_start: Option<u64>,
    time_end: Option<u64>,
) -> Result<Option<WillowJump>, IndexError> {
    if subspace_id.is_none() && !path_matches(&row.path, path_prefix, exact_path) {
        let jump = if row.path.as_slice() < path_prefix {
            willow_seek_prefix(
                &row.namespace_id,
                Some(&row.subspace_id),
                path_prefix,
                exact_path,
            )
        } else {
            let mut next_sub = TupleEncoder::new()
                .bytes(&row.namespace_id)
                .bytes(&row.subspace_id)
                .build();
            next_sub.push(0x02);
            next_sub
        };
        if jump.as_slice() <= key_bytes {
            return Err(corrupt("willow_3d", "non-monotonic key order"));
        }
        return Ok(Some(WillowJump::Seek(jump)));
    }

    if let Some(start) = time_start
        && row.timestamp < start
    {
        let jump = TupleEncoder::new()
            .bytes(&row.namespace_id)
            .bytes(&row.subspace_id)
            .bytes(&row.path)
            .bytes(&start.to_be_bytes())
            .build();
        if jump.as_slice() <= key_bytes {
            return Err(corrupt("willow_3d", "non-monotonic key order"));
        }
        return Ok(Some(WillowJump::Seek(jump)));
    }

    if let Some(end) = time_end
        && row.timestamp >= end
    {
        if subspace_id.is_some() && exact_path {
            return Ok(Some(WillowJump::Stop));
        }
        let mut jump = TupleEncoder::new()
            .bytes(&row.namespace_id)
            .bytes(&row.subspace_id)
            .bytes(&row.path)
            .build();
        jump.push(0x02);
        if jump.as_slice() <= key_bytes {
            return Err(corrupt("willow_3d", "non-monotonic key order"));
        }
        return Ok(Some(WillowJump::Seek(jump)));
    }

    Ok(None)
}

pub(super) fn scan_type_time_tables(
    table: &ReadOnlyTable<&'static [u8], &'static [u8]>,
    retractions: &ReadOnlyTable<&'static [u8], ()>,
    query: &TypeTimeQuery,
    after: Option<&Continuation>,
    limit: usize,
) -> Result<SecondaryScanPage<TypeTimeEntry>, IndexError> {
    check_limit(limit)?;
    check_range(query.time_start, query.time_end)?;
    let prefix = TupleEncoder::new()
        .bytes(&query.graph)
        .bytes(&query.type_tag)
        .build();
    let last = after
        .map(|c| resume_type_time(c, query, &prefix))
        .transpose()?;
    let check_retractions = !query.include_retracted
        && GraphIndex::graph_has_retractions_in_txn(retractions, &query.graph)?;

    let range_lower = match query.time_start {
        Some(start) => Bound::Included(
            TupleEncoder::new()
                .bytes(&query.graph)
                .bytes(&query.type_tag)
                .bytes(&start.to_be_bytes())
                .build(),
        ),
        None => Bound::Included(prefix.clone()),
    };
    let range_upper = match query.time_end {
        Some(end) => Bound::Excluded(
            TupleEncoder::new()
                .bytes(&query.graph)
                .bytes(&query.type_tag)
                .bytes(&end.to_be_bytes())
                .build(),
        ),
        None => prefix_upper_bound(&prefix),
    };
    let (lower, upper) = match query.direction {
        ScanDirection::Asc => (
            last.as_deref()
                .map_or_else(|| bound_as_ref(&range_lower), Bound::Excluded),
            bound_as_ref(&range_upper),
        ),
        ScanDirection::Desc => (
            bound_as_ref(&range_lower),
            last.as_deref()
                .map_or_else(|| bound_as_ref(&range_upper), Bound::Excluded),
        ),
    };

    let mut rows = Vec::new();
    let mut cost = ScanCost::default();
    let mut last_key = None;
    let mut more = false;
    if !bounds_are_empty(lower, upper) {
        let range = table.range((lower, upper)).map_err(storage)?;
        let mut visit = |key: &[u8], val: &[u8]| -> Result<bool, IndexError> {
            cost.scanned_rows += 1;
            cost.scanned_bytes += (key.len() + val.len()) as u64;
            let row = decode_type_time(key, val)?;
            if check_retractions
                && GraphIndex::is_assertion_retracted_in_txn(retractions, row.graph, row.key)?
            {
                return Ok(true);
            }
            if rows.len() == limit {
                more = true;
                return Ok(false);
            }
            rows.push(row);
            last_key = Some(key.to_vec());
            Ok(true)
        };
        match query.direction {
            ScanDirection::Asc => {
                for entry in range {
                    let (k, v) = entry.map_err(storage)?;
                    if !visit(k.value(), v.value())? {
                        break;
                    }
                }
            }
            ScanDirection::Desc => {
                for entry in range.rev() {
                    let (k, v) = entry.map_err(storage)?;
                    if !visit(k.value(), v.value())? {
                        break;
                    }
                }
            }
        }
    }
    let next = match (more, last_key) {
        (true, Some(last)) => Some(encode_continuation(
            TAG_TYPE_TIME,
            &type_time_fingerprint(query),
            &last,
        )),
        _ => None,
    };
    Ok(SecondaryScanPage { rows, next, cost })
}

pub(super) fn scan_author_seq_tables(
    table: &ReadOnlyTable<&'static [u8], ()>,
    retractions: &ReadOnlyTable<&'static [u8], ()>,
    query: &AuthorSeqQuery,
    after: Option<&Continuation>,
    limit: usize,
) -> Result<SecondaryScanPage<AuthorSeqEntry>, IndexError> {
    check_limit(limit)?;
    check_range(query.seq_start, query.seq_end)?;
    let prefix = TupleEncoder::new()
        .bytes(&query.graph)
        .bytes(&query.author_pk)
        .build();
    let last = after
        .map(|c| resume_author_seq(c, query, &prefix))
        .transpose()?;
    let check_retractions = !query.include_retracted
        && GraphIndex::graph_has_retractions_in_txn(retractions, &query.graph)?;

    let range_lower = match query.seq_start {
        Some(start) => Bound::Included(
            TupleEncoder::new()
                .bytes(&query.graph)
                .bytes(&query.author_pk)
                .bytes(&start.to_be_bytes())
                .build(),
        ),
        None => Bound::Included(prefix.clone()),
    };
    let range_upper = match query.seq_end {
        Some(end) => Bound::Excluded(
            TupleEncoder::new()
                .bytes(&query.graph)
                .bytes(&query.author_pk)
                .bytes(&end.to_be_bytes())
                .build(),
        ),
        None => prefix_upper_bound(&prefix),
    };
    let (lower, upper) = match query.direction {
        ScanDirection::Asc => (
            last.as_deref()
                .map_or_else(|| bound_as_ref(&range_lower), Bound::Excluded),
            bound_as_ref(&range_upper),
        ),
        ScanDirection::Desc => (
            bound_as_ref(&range_lower),
            last.as_deref()
                .map_or_else(|| bound_as_ref(&range_upper), Bound::Excluded),
        ),
    };

    let mut rows = Vec::new();
    let mut cost = ScanCost::default();
    let mut last_key = None;
    let mut more = false;
    if !bounds_are_empty(lower, upper) {
        let range = table.range((lower, upper)).map_err(storage)?;
        let mut visit = |key: &[u8]| -> Result<bool, IndexError> {
            cost.scanned_rows += 1;
            cost.scanned_bytes += key.len() as u64;
            let row = decode_author_seq(key)?;
            if check_retractions
                && GraphIndex::is_assertion_retracted_in_txn(retractions, row.graph, row.key)?
            {
                return Ok(true);
            }
            if rows.len() == limit {
                more = true;
                return Ok(false);
            }
            rows.push(row);
            last_key = Some(key.to_vec());
            Ok(true)
        };
        match query.direction {
            ScanDirection::Asc => {
                for entry in range {
                    let (k, _) = entry.map_err(storage)?;
                    if !visit(k.value())? {
                        break;
                    }
                }
            }
            ScanDirection::Desc => {
                for entry in range.rev() {
                    let (k, _) = entry.map_err(storage)?;
                    if !visit(k.value())? {
                        break;
                    }
                }
            }
        }
    }
    let next = match (more, last_key) {
        (true, Some(last)) => Some(encode_continuation(
            TAG_AUTHOR_SEQ,
            &author_seq_fingerprint(query),
            &last,
        )),
        _ => None,
    };
    Ok(SecondaryScanPage { rows, next, cost })
}

pub(super) fn scan_willow_3d_tables(
    table: &ReadOnlyTable<&'static [u8], &'static [u8]>,
    retractions: &ReadOnlyTable<&'static [u8], ()>,
    query: &Willow3dQuery,
    after: Option<&Continuation>,
    limit: usize,
) -> Result<SecondaryScanPage<WillowEntry>, IndexError> {
    check_limit(limit)?;
    check_range(query.time_start, query.time_end)?;
    let seek_prefix = willow_seek_prefix(
        &query.namespace_id,
        query.subspace_id.as_ref(),
        &query.path_prefix,
        query.exact_path,
    );
    let last = after
        .map(|c| resume_willow_3d(c, query, &seek_prefix))
        .transpose()?;
    if matches!((query.time_start, query.time_end), (Some(s), Some(e)) if s == e) {
        return Ok(SecondaryScanPage {
            rows: Vec::new(),
            next: None,
            cost: ScanCost::default(),
        });
    }
    let check_retractions = !query.include_retracted
        && GraphIndex::graph_has_retractions_in_txn(retractions, &query.namespace_id)?;

    let mut current_lower = if let Some(last_key_bytes) = last {
        Bound::Excluded(last_key_bytes)
    } else if let Some(sub) = query.subspace_id
        && query.exact_path
        && let Some(start) = query.time_start
    {
        Bound::Included(
            TupleEncoder::new()
                .bytes(&query.namespace_id)
                .bytes(&sub)
                .bytes(&query.path_prefix)
                .bytes(&start.to_be_bytes())
                .build(),
        )
    } else {
        Bound::Included(seek_prefix.clone())
    };
    let upper = if let Some(sub) = query.subspace_id
        && query.exact_path
        && let Some(end) = query.time_end
    {
        Bound::Excluded(
            TupleEncoder::new()
                .bytes(&query.namespace_id)
                .bytes(&sub)
                .bytes(&query.path_prefix)
                .bytes(&end.to_be_bytes())
                .build(),
        )
    } else {
        prefix_upper_bound(&seek_prefix)
    };

    let mut rows = Vec::new();
    let mut cost = ScanCost::default();
    let mut last_key = None;
    let mut more = false;
    'seek: loop {
        let lower_ref = bound_as_ref(&current_lower);
        let upper_ref = bound_as_ref(&upper);
        if bounds_are_empty(lower_ref, upper_ref) {
            break;
        }
        for entry in table.range((lower_ref, upper_ref)).map_err(storage)? {
            let (key_guard, val_guard) = entry.map_err(storage)?;
            let key_bytes = key_guard.value();
            if !key_bytes.starts_with(&seek_prefix) {
                break 'seek;
            }
            let val_bytes = val_guard.value();
            cost.scanned_rows += 1;
            cost.scanned_bytes += (key_bytes.len() + val_bytes.len()) as u64;
            let row = decode_willow_3d(key_bytes, val_bytes)?;

            if let Some(jump) = willow_skip_jump(
                &row,
                key_bytes,
                query.subspace_id,
                &query.path_prefix,
                query.exact_path,
                query.time_start,
                query.time_end,
            )? {
                match jump {
                    WillowJump::Stop => break 'seek,
                    WillowJump::Seek(next_key) => {
                        current_lower = Bound::Included(next_key);
                        continue 'seek;
                    }
                }
            }

            if check_retractions
                && GraphIndex::is_record_retracted_in_txn(
                    retractions,
                    row.namespace_id,
                    row.record,
                )?
            {
                continue;
            }

            if rows.len() == limit {
                more = true;
                break 'seek;
            }
            rows.push(row);
            last_key = Some(key_bytes.to_vec());
        }
        break;
    }
    let next = match (more, last_key) {
        (true, Some(last)) => Some(encode_continuation(
            TAG_WILLOW_3D,
            &willow_3d_fingerprint(query),
            &last,
        )),
        _ => None,
    };
    Ok(SecondaryScanPage { rows, next, cost })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use redb::{Database, ReadableTable};

    use super::super::codec::xor_into;
    use super::super::{
        AssertionKey, GRAPH_FRONTIERS, GraphFrontier, GraphIndex, IndexError, IndexedTriple,
        decode_frontier, encode_frontier,
    };

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    /// Regression test (Wave 1 Challenger 1 FAIL-6): verify_all must reject
    /// cross-graph GRAPH_FRONTIERS tampering even when global sum(count)/xor(digest) match.
    #[test]
    fn verify_all_rejects_cross_graph_frontier_tampering() {
        let (g1, g2) = ([1u8; 32], [2u8; 32]);
        let path = std::env::temp_dir().join(format!(
            "id-graph-frontier-tamper-{}-{}.redb",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([
                IndexedTriple {
                    key: AssertionKey {
                        record: [1; 32],
                        index: 0,
                    },
                    graph: g1,
                    subject: b"a".to_vec(),
                    predicate: b"p".to_vec(),
                    object: b"1".to_vec(),
                },
                IndexedTriple {
                    key: AssertionKey {
                        record: [2; 32],
                        index: 0,
                    },
                    graph: g2,
                    subject: b"b".to_vec(),
                    predicate: b"p".to_vec(),
                    object: b"2".to_vec(),
                },
            ])
            .unwrap();
        assert!(index.verify_all().is_ok());
        drop(index);

        let db = Database::open(&path).unwrap();
        let wtxn = db.begin_write().unwrap();
        {
            let mut ft = wtxn.open_table(GRAPH_FRONTIERS).unwrap();
            let f1 = decode_frontier(ft.get(g1.as_slice()).unwrap().unwrap().value()).unwrap();
            let f2 = decode_frontier(ft.get(g2.as_slice()).unwrap().unwrap().value()).unwrap();
            let mut combined = f1.digest;
            xor_into(&mut combined, &f2.digest);
            let merged = GraphFrontier {
                count: f1.count + f2.count,
                digest: combined,
                graph_epoch: f1.graph_epoch,
            };
            ft.insert(g1.as_slice(), encode_frontier(&merged).as_slice())
                .unwrap();
            ft.remove(g2.as_slice()).unwrap();
        }
        wtxn.commit().unwrap();
        drop(db);

        let index = GraphIndex::open(&path).unwrap();
        assert!(matches!(
            index.verify_all(),
            Err(IndexError::Corrupt {
                table: "graph_frontiers",
                ..
            })
        ));
        drop(index);
        let _ = std::fs::remove_file(path);
    }
}
