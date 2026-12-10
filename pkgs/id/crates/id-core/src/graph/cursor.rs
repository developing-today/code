//! Snapshot query cursors (slice A-GRAPH-9126-01, #10221; design part A
//! §5.1, statements S5.8, S5.10, S5.11).
//!
//! A cursor is opaque to callers. Inside, it is the canonical CBOR array
//! `[2, frontier: bstr(32), query: bstr(32), generation: uint,
//! after: uint]`: the snapshot frontier the first page was read at, a
//! digest of the query it continues, the authority generation the first
//! page was read under (#18874, cursor format v2), and how many rows of
//! the stable total order were already returned. A cursor is honoured
//! only at the same frontier and under the same authority generation
//! ([`CursorError::Expired`] otherwise) and for the same query
//! ([`CursorError::Mismatch`] otherwise, including any bytes that are
//! not a cursor — format-v1 bytes included: cursors are single-frontier
//! page tokens, so an older format is refused, never upgraded). Because
//! the order is total and the snapshot is fixed, consecutive pages
//! concatenate without omission or duplication.
//!
//! ## Keyset cursors (format v3, #21519)
//!
//! [`super::query::run`] issues keyset cursors instead: the canonical
//! CBOR array `[3, frontier: bstr(32), query: bstr(32), generation:
//! uint, scope: bstr(32), last: [[graph: bstr(32), tag: uint, digest:
//! bstr(32), index: uint], ...]]`. Besides the query digest, snapshot
//! anchor and authority generation an offset cursor binds, it binds a
//! hash of the capability scope the page was read under (the readable
//! graph set) and the identity of every assertion the last returned
//! row matched. Resuming seeks just past that row instead of
//! re-walking every earlier row, so a later page costs about what the
//! first page did. A keyset cursor is checked in the same order as an
//! offset cursor (query, then frontier, then generation), then the
//! scope; a format-v2 cursor that passes those checks is refused as
//! [`CursorError::Mismatch`], so a stale v2 token still reports
//! [`CursorError::Expired`] exactly as before.

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};

/// Offset cursor format version. Version 2 binds the authority
/// generation (#18874); version-1 bytes are refused as
/// [`CursorError::Mismatch`].
pub const CURSOR_VERSION: u64 = 2;

/// Keyset cursor format version (#21519), issued by
/// [`super::query::run`].
pub const KEYSET_CURSOR_VERSION: u64 = 3;

/// Most row identities one keyset cursor may carry (one per pattern).
pub const MAX_KEYSET_ENTRIES: usize = 8;

/// The identity of one assertion in a keyset cursor.
///
/// It is the assertion's logical graph and its assertion id (record
/// content-id profile tag and digest, and its position in that record).
/// Term bytes are not carried: the identity alone fixes the assertion's
/// place in the stable order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssertionRef {
    /// The logical graph.
    pub graph: [u8; 32],
    /// The record's content-id profile tag.
    pub tag: u8,
    /// The record's content-id digest.
    pub digest: [u8; 32],
    /// The assertion's position in its record.
    pub index: u32,
}

impl AssertionRef {
    fn to_value(self) -> Value {
        Value::Array(vec![
            Value::Bytes(self.graph.to_vec()),
            Value::UInt(u64::from(self.tag)),
            Value::Bytes(self.digest.to_vec()),
            Value::UInt(u64::from(self.index)),
        ])
    }

    fn from_value(value: &Value) -> Option<Self> {
        let Value::Array(items) = value else {
            return None;
        };
        let [
            Value::Bytes(graph),
            Value::UInt(tag),
            Value::Bytes(digest),
            Value::UInt(index),
        ] = items.as_slice()
        else {
            return None;
        };
        Some(Self {
            graph: graph.as_slice().try_into().ok()?,
            tag: u8::try_from(*tag).ok()?,
            digest: digest.as_slice().try_into().ok()?,
            index: u32::try_from(*index).ok()?,
        })
    }
}

/// Identity of a fixed snapshot of assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Frontier(pub [u8; 32]);

/// An opaque continuation token for the next page of one query.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cursor(Vec<u8>);

/// Why a cursor was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorError {
    /// The cursor belongs to another snapshot frontier, or the
    /// authority generation it was issued under has passed.
    Expired,
    /// The cursor belongs to another query, or is not a cursor.
    Mismatch,
}

impl Cursor {
    /// A cursor resuming `query` at `frontier` after `after` rows,
    /// issued under authority `generation`.
    #[must_use]
    pub fn new(frontier: Frontier, query: [u8; 32], generation: u64, after: u64) -> Self {
        let value = Value::Array(vec![
            Value::UInt(CURSOR_VERSION),
            Value::Bytes(frontier.0.to_vec()),
            Value::Bytes(query.to_vec()),
            Value::UInt(generation),
            Value::UInt(after),
        ]);
        Self(encode_canonical(&value).unwrap_or_default())
    }

    /// Wraps cursor bytes received from a caller.
    #[must_use]
    pub const fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The opaque bytes to hand to a caller.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The row offset this cursor resumes after, if it continues `query`
    /// at `frontier` under authority `generation`.
    ///
    /// A cursor carries position and the authority generation it was
    /// issued under — never authority itself (#18874). Possession of a
    /// cursor never grants a read: the caller must present a fresh read
    /// policy at resume time, that resume-time policy is the authority
    /// of record for the resumed page, and a cursor whose generation no
    /// longer matches the policy's is refused as [`CursorError::Expired`]
    /// instead of silently serving a page under stale authority.
    ///
    /// # Errors
    ///
    /// [`CursorError`] when the cursor is malformed, for another query,
    /// or for another frontier or authority generation.
    pub fn resume(
        &self,
        frontier: Frontier,
        query: [u8; 32],
        generation: u64,
    ) -> Result<u64, CursorError> {
        let Ok(Value::Array(items)) = decode_canonical(&self.0) else {
            return Err(CursorError::Mismatch);
        };
        let [
            Value::UInt(CURSOR_VERSION),
            Value::Bytes(at),
            Value::Bytes(for_query),
            Value::UInt(issued_under),
            Value::UInt(after),
        ] = items.as_slice()
        else {
            return Err(CursorError::Mismatch);
        };
        if for_query.as_slice() != query.as_slice() {
            return Err(CursorError::Mismatch);
        }
        if at.as_slice() != frontier.0.as_slice() {
            return Err(CursorError::Expired);
        }
        if *issued_under != generation {
            return Err(CursorError::Expired);
        }
        Ok(*after)
    }

    /// A keyset cursor (format v3) resuming `query` at `frontier` just
    /// after the row whose matched assertions are `last`, issued under
    /// authority `generation` and capability `scope`.
    #[must_use]
    pub fn keyset(
        frontier: Frontier,
        query: [u8; 32],
        generation: u64,
        scope: [u8; 32],
        last: &[AssertionRef],
    ) -> Self {
        let value = Value::Array(vec![
            Value::UInt(KEYSET_CURSOR_VERSION),
            Value::Bytes(frontier.0.to_vec()),
            Value::Bytes(query.to_vec()),
            Value::UInt(generation),
            Value::Bytes(scope.to_vec()),
            Value::Array(last.iter().map(|at| at.to_value()).collect()),
        ]);
        Self(encode_canonical(&value).unwrap_or_default())
    }

    /// The last row's assertion identities, if this keyset cursor
    /// continues `query` at `frontier` under authority `generation` and
    /// capability `scope`.
    ///
    /// Like [`Self::resume`], a keyset cursor carries position and the
    /// authority it was issued under, never authority itself: the
    /// resume-time policy stays the authority of record.
    ///
    /// # Errors
    ///
    /// [`CursorError::Mismatch`] when the bytes are not a cursor, are
    /// for another query, or are a well-formed offset (v2) cursor that
    /// is otherwise current; [`CursorError::Expired`] when the cursor is
    /// for another frontier, authority generation or capability scope.
    pub fn resume_keyset(
        &self,
        frontier: Frontier,
        query: [u8; 32],
        generation: u64,
        scope: [u8; 32],
    ) -> Result<Vec<AssertionRef>, CursorError> {
        let Ok(Value::Array(items)) = decode_canonical(&self.0) else {
            return Err(CursorError::Mismatch);
        };
        let (at, for_query, issued_under, keyset) = match items.as_slice() {
            [
                Value::UInt(CURSOR_VERSION),
                Value::Bytes(at),
                Value::Bytes(for_query),
                Value::UInt(issued_under),
                Value::UInt(_),
            ] => (at, for_query, issued_under, None),
            [
                Value::UInt(KEYSET_CURSOR_VERSION),
                Value::Bytes(at),
                Value::Bytes(for_query),
                Value::UInt(issued_under),
                Value::Bytes(for_scope),
                Value::Array(last),
            ] => {
                let last: Option<Vec<AssertionRef>> =
                    last.iter().map(AssertionRef::from_value).collect();
                match last {
                    Some(last) if !last.is_empty() && last.len() <= MAX_KEYSET_ENTRIES => {
                        (at, for_query, issued_under, Some((for_scope, last)))
                    }
                    _ => return Err(CursorError::Mismatch),
                }
            }
            _ => return Err(CursorError::Mismatch),
        };
        if for_query.as_slice() != query.as_slice() {
            return Err(CursorError::Mismatch);
        }
        if at.as_slice() != frontier.0.as_slice() || *issued_under != generation {
            return Err(CursorError::Expired);
        }
        let Some((for_scope, last)) = keyset else {
            return Err(CursorError::Mismatch);
        };
        if for_scope.as_slice() != scope.as_slice() {
            return Err(CursorError::Expired);
        }
        Ok(last)
    }
}
