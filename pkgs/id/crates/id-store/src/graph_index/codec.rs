//! Key/value codecs, digests, prefix bounds, query fingerprints, and
//! fail-closed continuation validators for [`super::GraphIndex`].

use std::ops::Bound;

use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};

use super::types::{
    AssertionKey, AuthorSeqEntry, AuthorSeqQuery, Continuation, INDEX_SCHEMA, IndexError,
    IndexedTriple, MAX_SUMMARY_BYTES, MAX_TYPE_TAG_BYTES, MAX_WILLOW_PATH_BYTES, Order, Pattern,
    RetractionEntry, RetractionFilter, RetractionQuery, ScanOptions, TypeTimeEntry, TypeTimeQuery,
    WILLOW_VALUE_BYTES, Willow3dQuery, WillowEntry, corrupt,
};

/// Domain separation for the per-assertion primary digest.
pub(super) const ROW_DIGEST_CONTEXT: &str = "id graph index row v1";
/// Domain separation for a primary scan pattern's fingerprint.
const PATTERN_CONTEXT: &str = "id graph index pattern v1";
/// Domain separation for `graph_type_time` key/value row digests.
pub(super) const TYPE_TIME_DIGEST_CONTEXT: &str = "id graph index type_time row v2";
/// Domain separation for `graph_author_seq` row digests.
pub(super) const AUTHOR_SEQ_DIGEST_CONTEXT: &str = "id graph index author_seq row v2";
/// Domain separation for `graph_willow_3d` key/value row digests.
pub(super) const WILLOW_3D_DIGEST_CONTEXT: &str = "id graph index willow_3d row v2";
/// Domain separation for `graph_retractions` row digests.
pub(super) const RETRACTION_DIGEST_CONTEXT: &str = "id graph index retraction row v2";
/// Domain separation for `TypeTimeQuery` fingerprints.
const TYPE_TIME_QUERY_CONTEXT: &str = "id graph index type_time query v2";
/// Domain separation for `AuthorSeqQuery` fingerprints.
const AUTHOR_SEQ_QUERY_CONTEXT: &str = "id graph index author_seq query v2";
/// Domain separation for `Willow3dQuery` fingerprints.
const WILLOW_3D_QUERY_CONTEXT: &str = "id graph index willow_3d query v2";
/// Domain separation for `RetractionQuery` fingerprints.
const RETRACTION_QUERY_CONTEXT: &str = "id graph index retraction query v2";

pub(super) const RAW_ORDER_TAG_OFFSET: i64 = 16;
pub(super) const TAG_TYPE_TIME: i64 = 32;
pub(super) const TAG_AUTHOR_SEQ: i64 = 33;
pub(super) const TAG_WILLOW_3D: i64 = 34;
pub(super) const TAG_RETRACTIONS: i64 = 35;

/// The three terms in `order`.
const fn permute(t: &IndexedTriple, order: Order) -> [&[u8]; 3] {
    let (s, p, o) = (
        t.subject.as_slice(),
        t.predicate.as_slice(),
        t.object.as_slice(),
    );
    match order {
        Order::Spo => [s, p, o],
        Order::Pos => [p, o, s],
        Order::Osp => [o, s, p],
    }
}

/// The table key for `t` in `order`.
#[must_use]
pub fn row_key(t: &IndexedTriple, order: Order) -> Vec<u8> {
    let [a, b, c] = permute(t, order);
    TupleEncoder::new()
        .bytes(&t.graph)
        .bytes(a)
        .bytes(b)
        .bytes(c)
        .bytes(&t.key.record)
        .int(i64::from(t.key.index))
        .build()
}

/// Decodes a primary triple table key written in `order`.
pub fn decode_row(key: &[u8], order: Order) -> Result<IndexedTriple, IndexError> {
    let table = order.name();
    let Ok(values) = decode_tuple(key) else {
        return Err(corrupt(table, "key does not decode"));
    };
    let Ok(arr) = <[TupleValue; 6]>::try_from(values) else {
        return Err(corrupt(table, "key has the wrong arity"));
    };
    let [
        TupleValue::Bytes(graph),
        TupleValue::Bytes(a),
        TupleValue::Bytes(b),
        TupleValue::Bytes(c),
        TupleValue::Bytes(record),
        TupleValue::Int(index),
    ] = arr
    else {
        return Err(corrupt(table, "key has the wrong element types"));
    };
    let Ok(graph) = <[u8; 32]>::try_from(graph) else {
        return Err(corrupt(table, "graph is not 32 bytes"));
    };
    let Ok(record) = <[u8; 32]>::try_from(record) else {
        return Err(corrupt(table, "record is not 32 bytes"));
    };
    let Ok(index) = u32::try_from(index) else {
        return Err(corrupt(table, "index is out of range"));
    };
    let (subject, predicate, object) = match order {
        Order::Spo => (a, b, c),
        Order::Pos => (c, a, b),
        Order::Osp => (b, c, a),
    };
    Ok(IndexedTriple {
        key: AssertionKey { record, index },
        graph,
        subject,
        predicate,
        object,
    })
}

/// Encodes the `graph_type_time` table key for `entry`.
#[must_use]
pub fn type_time_key(entry: &TypeTimeEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&entry.graph)
        .bytes(&entry.type_tag)
        .bytes(&entry.created_or_seq.to_be_bytes())
        .bytes(&entry.subject_id)
        .bytes(&entry.key.record)
        .int(i64::from(entry.key.index))
        .build()
}

struct TypeTimeKeyParts {
    graph: [u8; 32],
    type_tag: Vec<u8>,
    created_or_seq: u64,
    subject_id: Vec<u8>,
    key: AssertionKey,
}

fn decode_type_time_key(key: &[u8]) -> Result<TypeTimeKeyParts, IndexError> {
    let Ok(values) = decode_tuple(key) else {
        return Err(corrupt("type_time", "key does not decode"));
    };
    let Ok(arr) = <[TupleValue; 6]>::try_from(values) else {
        return Err(corrupt("type_time", "key has the wrong arity"));
    };
    let [
        TupleValue::Bytes(graph),
        TupleValue::Bytes(type_tag),
        TupleValue::Bytes(ts_bytes),
        TupleValue::Bytes(subject_id),
        TupleValue::Bytes(record),
        TupleValue::Int(index),
    ] = arr
    else {
        return Err(corrupt("type_time", "key has the wrong element types"));
    };
    let Ok(graph) = <[u8; 32]>::try_from(graph) else {
        return Err(corrupt("type_time", "graph is not 32 bytes"));
    };
    if type_tag.len() > MAX_TYPE_TAG_BYTES {
        return Err(corrupt("type_time", "type_tag exceeds cap"));
    }
    let Ok(ts_arr) = <[u8; 8]>::try_from(ts_bytes) else {
        return Err(corrupt("type_time", "timestamp is not 8 bytes"));
    };
    if subject_id.len() > MAX_SUMMARY_BYTES {
        return Err(corrupt("type_time", "subject_id exceeds cap"));
    }
    let Ok(record) = <[u8; 32]>::try_from(record) else {
        return Err(corrupt("type_time", "record is not 32 bytes"));
    };
    let Ok(index) = u32::try_from(index) else {
        return Err(corrupt("type_time", "index is out of range"));
    };
    Ok(TypeTimeKeyParts {
        graph,
        type_tag,
        created_or_seq: u64::from_be_bytes(ts_arr),
        subject_id,
        key: AssertionKey { record, index },
    })
}

/// Decodes a `graph_type_time` key/value pair.
pub fn decode_type_time(key: &[u8], value: &[u8]) -> Result<TypeTimeEntry, IndexError> {
    let parts = decode_type_time_key(key)?;
    if value.len() > MAX_SUMMARY_BYTES {
        return Err(corrupt("type_time", "summary exceeds cap"));
    }
    Ok(TypeTimeEntry {
        graph: parts.graph,
        type_tag: parts.type_tag,
        created_or_seq: parts.created_or_seq,
        subject_id: parts.subject_id,
        key: parts.key,
        summary_bytes: value.to_vec(),
    })
}

/// Encodes the `graph_author_seq` table key for `entry`.
#[must_use]
pub fn author_seq_key(entry: &AuthorSeqEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&entry.graph)
        .bytes(&entry.author_pk)
        .bytes(&entry.seq.to_be_bytes())
        .bytes(&entry.key.record)
        .int(i64::from(entry.key.index))
        .build()
}

/// Decodes a `graph_author_seq` table key.
pub fn decode_author_seq(key: &[u8]) -> Result<AuthorSeqEntry, IndexError> {
    let Ok(values) = decode_tuple(key) else {
        return Err(corrupt("author_seq", "key does not decode"));
    };
    let Ok(arr) = <[TupleValue; 5]>::try_from(values) else {
        return Err(corrupt("author_seq", "key has the wrong arity"));
    };
    let [
        TupleValue::Bytes(graph),
        TupleValue::Bytes(author_pk),
        TupleValue::Bytes(seq_bytes),
        TupleValue::Bytes(record),
        TupleValue::Int(index),
    ] = arr
    else {
        return Err(corrupt("author_seq", "key has the wrong element types"));
    };
    let Ok(graph) = <[u8; 32]>::try_from(graph) else {
        return Err(corrupt("author_seq", "graph is not 32 bytes"));
    };
    let Ok(author_pk) = <[u8; 32]>::try_from(author_pk) else {
        return Err(corrupt("author_seq", "author_pk is not 32 bytes"));
    };
    let Ok(seq_arr) = <[u8; 8]>::try_from(seq_bytes) else {
        return Err(corrupt("author_seq", "seq is not 8 bytes"));
    };
    let Ok(record) = <[u8; 32]>::try_from(record) else {
        return Err(corrupt("author_seq", "record is not 32 bytes"));
    };
    let Ok(index) = u32::try_from(index) else {
        return Err(corrupt("author_seq", "index is out of range"));
    };
    Ok(AuthorSeqEntry {
        graph,
        author_pk,
        seq: u64::from_be_bytes(seq_arr),
        key: AssertionKey { record, index },
    })
}

/// Encodes the `graph_willow_3d` table key for `entry`.
#[must_use]
pub fn willow_3d_key(entry: &WillowEntry) -> Vec<u8> {
    TupleEncoder::new()
        .bytes(&entry.namespace_id)
        .bytes(&entry.subspace_id)
        .bytes(&entry.path)
        .bytes(&entry.timestamp.to_be_bytes())
        .bytes(&entry.record)
        .build()
}

/// Encodes the fixed 72-byte `graph_willow_3d` value for `entry`.
#[must_use]
pub fn willow_3d_value(entry: &WillowEntry) -> [u8; WILLOW_VALUE_BYTES] {
    let mut out = [0_u8; WILLOW_VALUE_BYTES];
    out[..32].copy_from_slice(&entry.payload_digest);
    out[32..40].copy_from_slice(&entry.payload_len.to_be_bytes());
    out[40..72].copy_from_slice(&entry.auth_ref);
    out
}

struct WillowKeyParts {
    namespace_id: [u8; 32],
    subspace_id: [u8; 32],
    path: Vec<u8>,
    timestamp: u64,
    record: [u8; 32],
}

fn decode_willow_3d_key(key: &[u8]) -> Result<WillowKeyParts, IndexError> {
    let Ok(values) = decode_tuple(key) else {
        return Err(corrupt("willow_3d", "key does not decode"));
    };
    let Ok(arr) = <[TupleValue; 5]>::try_from(values) else {
        return Err(corrupt("willow_3d", "key has the wrong arity"));
    };
    let [
        TupleValue::Bytes(namespace_id),
        TupleValue::Bytes(subspace_id),
        TupleValue::Bytes(path),
        TupleValue::Bytes(ts_bytes),
        TupleValue::Bytes(record),
    ] = arr
    else {
        return Err(corrupt("willow_3d", "key has the wrong element types"));
    };
    let Ok(namespace_id) = <[u8; 32]>::try_from(namespace_id) else {
        return Err(corrupt("willow_3d", "namespace_id is not 32 bytes"));
    };
    let Ok(subspace_id) = <[u8; 32]>::try_from(subspace_id) else {
        return Err(corrupt("willow_3d", "subspace_id is not 32 bytes"));
    };
    if path.len() > MAX_WILLOW_PATH_BYTES {
        return Err(corrupt("willow_3d", "path exceeds cap"));
    }
    let Ok(ts_arr) = <[u8; 8]>::try_from(ts_bytes) else {
        return Err(corrupt("willow_3d", "timestamp is not 8 bytes"));
    };
    let Ok(record) = <[u8; 32]>::try_from(record) else {
        return Err(corrupt("willow_3d", "record is not 32 bytes"));
    };
    Ok(WillowKeyParts {
        namespace_id,
        subspace_id,
        path,
        timestamp: u64::from_be_bytes(ts_arr),
        record,
    })
}

/// Decodes a `graph_willow_3d` key/value pair.
pub fn decode_willow_3d(key: &[u8], value: &[u8]) -> Result<WillowEntry, IndexError> {
    let parts = decode_willow_3d_key(key)?;
    let Ok(val) = <[u8; WILLOW_VALUE_BYTES]>::try_from(value) else {
        return Err(corrupt("willow_3d", "value is not 72 bytes"));
    };
    let mut payload_digest = [0_u8; 32];
    payload_digest.copy_from_slice(&val[..32]);
    let mut len_bytes = [0_u8; 8];
    len_bytes.copy_from_slice(&val[32..40]);
    let mut auth_ref = [0_u8; 32];
    auth_ref.copy_from_slice(&val[40..72]);
    Ok(WillowEntry {
        namespace_id: parts.namespace_id,
        subspace_id: parts.subspace_id,
        path: parts.path,
        timestamp: parts.timestamp,
        record: parts.record,
        payload_digest,
        payload_len: u64::from_be_bytes(len_bytes),
        auth_ref,
    })
}

/// Encodes the `graph_retractions` table key for `entry`.
#[must_use]
pub fn retraction_key(entry: &RetractionEntry) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&entry.graph).bytes(&entry.target_record);
    match entry.target_index {
        Some(idx) => {
            enc.int(i64::from(idx));
        }
        None => {
            enc.null();
        }
    }
    enc.bytes(&entry.retraction_record).build()
}

/// Decodes a `graph_retractions` table key.
pub fn decode_retraction(key: &[u8]) -> Result<RetractionEntry, IndexError> {
    let Ok(values) = decode_tuple(key) else {
        return Err(corrupt("retractions", "key does not decode"));
    };
    let Ok(arr) = <[TupleValue; 4]>::try_from(values) else {
        return Err(corrupt("retractions", "key has the wrong arity"));
    };
    let [
        TupleValue::Bytes(graph),
        TupleValue::Bytes(target_record),
        target_slot,
        TupleValue::Bytes(retraction_record),
    ] = arr
    else {
        return Err(corrupt("retractions", "key has the wrong element types"));
    };
    let Ok(graph) = <[u8; 32]>::try_from(graph) else {
        return Err(corrupt("retractions", "graph is not 32 bytes"));
    };
    let Ok(target_record) = <[u8; 32]>::try_from(target_record) else {
        return Err(corrupt("retractions", "target_record is not 32 bytes"));
    };
    let target_index = match target_slot {
        TupleValue::Null => None,
        TupleValue::Int(idx) => {
            let Ok(idx) = u32::try_from(idx) else {
                return Err(corrupt("retractions", "target_index is out of range"));
            };
            Some(idx)
        }
        _ => return Err(corrupt("retractions", "key has the wrong element types")),
    };
    let Ok(retraction_record) = <[u8; 32]>::try_from(retraction_record) else {
        return Err(corrupt("retractions", "retraction_record is not 32 bytes"));
    };
    Ok(RetractionEntry {
        graph,
        target_record,
        target_index,
        retraction_record,
    })
}

/// A hash of one primary assertion, the same whichever table it was read from.
pub(super) fn row_digest(t: &IndexedTriple) -> [u8; 32] {
    blake3::derive_key(ROW_DIGEST_CONTEXT, &row_key(t, Order::Spo))
}

/// Length-prefixed keyed BLAKE3 digest over `(key, val)` for value-carrying tables.
pub(super) fn kv_digest(context: &str, key: &[u8], val: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(context);
    hasher.update(&(key.len() as u64).to_be_bytes());
    hasher.update(key);
    hasher.update(&(val.len() as u64).to_be_bytes());
    hasher.update(val);
    *hasher.finalize().as_bytes()
}

pub(super) fn xor_into(acc: &mut [u8; 32], digest: &[u8; 32]) {
    for (a, d) in acc.iter_mut().zip(digest) {
        *a ^= d;
    }
}

/// Exact exclusive upper bound for all keys starting with `prefix`.
pub(super) fn prefix_upper_bound(prefix: &[u8]) -> Bound<Vec<u8>> {
    let mut upper = prefix.to_vec();
    while let Some(last) = upper.pop() {
        if last < u8::MAX {
            upper.push(last + 1);
            return Bound::Excluded(upper);
        }
    }
    Bound::Unbounded
}

pub(super) const fn bound_as_ref(bound: &Bound<Vec<u8>>) -> Bound<&[u8]> {
    match bound {
        Bound::Included(v) => Bound::Included(v.as_slice()),
        Bound::Excluded(v) => Bound::Excluded(v.as_slice()),
        Bound::Unbounded => Bound::Unbounded,
    }
}

/// Returns `true` when `(lower, upper)` is guaranteed empty or inverted so
/// `redb::Table::range` is never called with inverted/degenerate bounds.
pub(super) fn bounds_are_empty(lower: Bound<&[u8]>, upper: Bound<&[u8]>) -> bool {
    match (lower, upper) {
        (Bound::Included(a), Bound::Excluded(b))
        | (Bound::Excluded(a), Bound::Excluded(b) | Bound::Included(b)) => a >= b,
        (Bound::Included(a), Bound::Included(b)) => a > b,
        _ => false,
    }
}

pub(super) fn path_matches(path: &[u8], path_prefix: &[u8], exact_path: bool) -> bool {
    if exact_path {
        path == path_prefix
    } else {
        path.starts_with(path_prefix)
    }
}

pub(super) fn willow_seek_prefix(
    namespace_id: &[u8; 32],
    subspace_id: Option<&[u8; 32]>,
    path_prefix: &[u8],
    exact_path: bool,
) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(namespace_id);
    if let Some(sub) = subspace_id {
        enc.bytes(sub);
        if exact_path {
            enc.bytes(path_prefix);
        } else {
            enc.bytes_prefix(path_prefix);
        }
    }
    enc.build()
}

pub(super) fn retraction_prefix(query: &RetractionQuery) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph);
    match query.filter {
        RetractionFilter::All => {}
        RetractionFilter::Record(rec) => {
            enc.bytes(&rec);
        }
        RetractionFilter::WholeRecord(rec) => {
            enc.bytes(&rec).null();
        }
        RetractionFilter::Assertion(key) => {
            enc.bytes(&key.record).int(i64::from(key.index));
        }
    }
    enc.build()
}

/// The table and key prefix that answer `pattern`, every fixed term leading.
#[must_use]
pub fn plan(pattern: &Pattern) -> (Order, Vec<u8>) {
    let (s, p, o) = (
        pattern.subject.as_deref(),
        pattern.predicate.as_deref(),
        pattern.object.as_deref(),
    );
    let (order, lead): (Order, Vec<&[u8]>) = match (s, p, o) {
        (Some(s), Some(p), Some(o)) => (Order::Spo, vec![s, p, o]),
        (Some(s), Some(p), None) => (Order::Spo, vec![s, p]),
        (Some(s), None, None) => (Order::Spo, vec![s]),
        (None, Some(p), Some(o)) => (Order::Pos, vec![p, o]),
        (None, Some(p), None) => (Order::Pos, vec![p]),
        (Some(s), None, Some(o)) => (Order::Osp, vec![o, s]),
        (None, None, Some(o)) => (Order::Osp, vec![o]),
        (None, None, None) => (Order::Spo, vec![]),
    };
    let mut encoder = TupleEncoder::new();
    encoder.bytes(&pattern.graph);
    for term in lead {
        encoder.bytes(term);
    }
    (order, encoder.build())
}

pub(super) fn fingerprint(pattern: &Pattern) -> Vec<u8> {
    let mut encoder = TupleEncoder::new();
    encoder.bytes(&pattern.graph);
    for term in [&pattern.subject, &pattern.predicate, &pattern.object] {
        match term {
            Some(bytes) => encoder.bytes(bytes),
            None => encoder.null(),
        };
    }
    blake3::derive_key(PATTERN_CONTEXT, &encoder.build()).to_vec()
}

fn encode_opt_u64(enc: &mut TupleEncoder, val: Option<u64>) {
    match val {
        Some(v) => {
            enc.bytes(&v.to_be_bytes());
        }
        None => {
            enc.null();
        }
    }
}

pub(super) fn type_time_fingerprint(query: &TypeTimeQuery) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph).bytes(&query.type_tag);
    encode_opt_u64(&mut enc, query.time_start);
    encode_opt_u64(&mut enc, query.time_end);
    enc.int(query.direction.tag()).bool(query.include_retracted);
    blake3::derive_key(TYPE_TIME_QUERY_CONTEXT, &enc.build()).to_vec()
}

pub(super) fn author_seq_fingerprint(query: &AuthorSeqQuery) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph).bytes(&query.author_pk);
    encode_opt_u64(&mut enc, query.seq_start);
    encode_opt_u64(&mut enc, query.seq_end);
    enc.int(query.direction.tag()).bool(query.include_retracted);
    blake3::derive_key(AUTHOR_SEQ_QUERY_CONTEXT, &enc.build()).to_vec()
}

pub(super) fn willow_3d_fingerprint(query: &Willow3dQuery) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.namespace_id);
    match query.subspace_id {
        Some(sub) => {
            enc.bytes(&sub);
        }
        None => {
            enc.null();
        }
    }
    enc.bytes(&query.path_prefix).bool(query.exact_path);
    encode_opt_u64(&mut enc, query.time_start);
    encode_opt_u64(&mut enc, query.time_end);
    enc.bool(query.include_retracted);
    blake3::derive_key(WILLOW_3D_QUERY_CONTEXT, &enc.build()).to_vec()
}

pub(super) fn retraction_fingerprint(query: &RetractionQuery) -> Vec<u8> {
    let mut enc = TupleEncoder::new();
    enc.bytes(&query.graph);
    match query.filter {
        RetractionFilter::All => {
            enc.int(0);
        }
        RetractionFilter::Record(rec) => {
            enc.int(1).bytes(&rec);
        }
        RetractionFilter::WholeRecord(rec) => {
            enc.int(2).bytes(&rec);
        }
        RetractionFilter::Assertion(key) => {
            enc.int(3).bytes(&key.record).int(i64::from(key.index));
        }
    }
    blake3::derive_key(RETRACTION_QUERY_CONTEXT, &enc.build()).to_vec()
}

pub(super) fn encode_continuation(tag: i64, fp: &[u8], last: &[u8]) -> Continuation {
    Continuation(
        TupleEncoder::new()
            .int(i64::try_from(INDEX_SCHEMA).unwrap_or(i64::MAX))
            .int(tag)
            .bytes(fp)
            .bytes(last)
            .build(),
    )
}

fn decode_continuation(
    cont: &Continuation,
    expected_tag: i64,
    expected_fp: &[u8],
    expected_prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let Ok(values) = decode_tuple(&cont.0) else {
        return Err(IndexError::CursorMismatch);
    };
    let Ok(arr) = <[TupleValue; 4]>::try_from(values) else {
        return Err(IndexError::CursorMismatch);
    };
    let [
        TupleValue::Int(schema),
        TupleValue::Int(tag),
        TupleValue::Bytes(print),
        TupleValue::Bytes(last),
    ] = arr
    else {
        return Err(IndexError::CursorMismatch);
    };
    if u64::try_from(schema).ok() != Some(INDEX_SCHEMA)
        || tag != expected_tag
        || print.as_slice() != expected_fp
        || !last.starts_with(expected_prefix)
    {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

pub(super) fn resume_primary(
    cont: &Continuation,
    order: Order,
    pattern: &Pattern,
    prefix: &[u8],
    options: ScanOptions,
) -> Result<Vec<u8>, IndexError> {
    let tag = if options.include_retracted {
        order.tag() + RAW_ORDER_TAG_OFFSET
    } else {
        order.tag()
    };
    let last = decode_continuation(cont, tag, &fingerprint(pattern), prefix)?;
    let Ok(row) = decode_row(&last, order) else {
        return Err(IndexError::CursorMismatch);
    };
    if row_key(&row, order) != last {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

pub(super) fn resume_type_time(
    cont: &Continuation,
    query: &TypeTimeQuery,
    prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let last = decode_continuation(cont, TAG_TYPE_TIME, &type_time_fingerprint(query), prefix)?;
    let Ok(parts) = decode_type_time_key(&last) else {
        return Err(IndexError::CursorMismatch);
    };
    let canonical = TupleEncoder::new()
        .bytes(&parts.graph)
        .bytes(&parts.type_tag)
        .bytes(&parts.created_or_seq.to_be_bytes())
        .bytes(&parts.subject_id)
        .bytes(&parts.key.record)
        .int(i64::from(parts.key.index))
        .build();
    if canonical != last
        || parts.graph != query.graph
        || parts.type_tag != query.type_tag
        || query.time_start.is_some_and(|s| parts.created_or_seq < s)
        || query.time_end.is_some_and(|e| parts.created_or_seq >= e)
    {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

pub(super) fn resume_author_seq(
    cont: &Continuation,
    query: &AuthorSeqQuery,
    prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let last = decode_continuation(cont, TAG_AUTHOR_SEQ, &author_seq_fingerprint(query), prefix)?;
    let Ok(row) = decode_author_seq(&last) else {
        return Err(IndexError::CursorMismatch);
    };
    if author_seq_key(&row) != last
        || row.graph != query.graph
        || row.author_pk != query.author_pk
        || query.seq_start.is_some_and(|s| row.seq < s)
        || query.seq_end.is_some_and(|e| row.seq >= e)
    {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

pub(super) fn resume_willow_3d(
    cont: &Continuation,
    query: &Willow3dQuery,
    seek_prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let last = decode_continuation(
        cont,
        TAG_WILLOW_3D,
        &willow_3d_fingerprint(query),
        seek_prefix,
    )?;
    let Ok(parts) = decode_willow_3d_key(&last) else {
        return Err(IndexError::CursorMismatch);
    };
    let canonical = TupleEncoder::new()
        .bytes(&parts.namespace_id)
        .bytes(&parts.subspace_id)
        .bytes(&parts.path)
        .bytes(&parts.timestamp.to_be_bytes())
        .bytes(&parts.record)
        .build();
    if canonical != last
        || parts.namespace_id != query.namespace_id
        || query.subspace_id.is_some_and(|s| parts.subspace_id != s)
        || !path_matches(&parts.path, &query.path_prefix, query.exact_path)
        || query.time_start.is_some_and(|s| parts.timestamp < s)
        || query.time_end.is_some_and(|e| parts.timestamp >= e)
    {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}

pub(super) fn resume_retractions(
    cont: &Continuation,
    query: &RetractionQuery,
    prefix: &[u8],
) -> Result<Vec<u8>, IndexError> {
    let last = decode_continuation(
        cont,
        TAG_RETRACTIONS,
        &retraction_fingerprint(query),
        prefix,
    )?;
    let Ok(row) = decode_retraction(&last) else {
        return Err(IndexError::CursorMismatch);
    };
    let matches_filter = match query.filter {
        RetractionFilter::All => true,
        RetractionFilter::Record(rec) => row.target_record == rec,
        RetractionFilter::WholeRecord(rec) => {
            row.target_record == rec && row.target_index.is_none()
        }
        RetractionFilter::Assertion(key) => {
            row.target_record == key.record && row.target_index == Some(key.index)
        }
    };
    if retraction_key(&row) != last || row.graph != query.graph || !matches_filter {
        return Err(IndexError::CursorMismatch);
    }
    Ok(last)
}
