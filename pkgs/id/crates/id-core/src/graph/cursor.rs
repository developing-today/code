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

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};

/// Cursor format version. Version 2 binds the authority generation
/// (#18874); version-1 bytes are refused as [`CursorError::Mismatch`].
pub const CURSOR_VERSION: u64 = 2;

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
}
