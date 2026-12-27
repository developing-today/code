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

// ---------------------------------------------------------------------------
// KeysetCursorV2 (#21519): an authority-bound keyset cursor.
//
// The v1 `Cursor` above is an opaque offset into a snapshot scan. The
// #21519 design replaces offset paging with a *keyset* cursor that is
// bound to the authority it was minted under: the digest of the query
// it pages through, the snapshot anchor it reads from, the policy
// epoch, and the hash of the capability scope the reader holds. A
// cursor replayed against a different query, a newer snapshot, a
// later policy epoch, or a narrower/wider capability scope is rejected
// instead of silently paging the wrong result set — the failure mode
// of a bare offset. The encoding is self-checksummed (BLAKE3 over the
// payload) so a corrupted or hand-edited cursor fails closed.
//
// This is the pure type only; the indexed evaluator that mints and
// consumes these cursors is later work on #21519.

/// Errors from decoding a [`KeysetCursorV2`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysetCursorV2Error {
    /// The byte string is too short (or its length field disagrees
    /// with its actual length).
    BadLength,
    /// The version tag is not `KC2`.
    BadTag,
    /// The trailing BLAKE3 checksum does not match the payload.
    ChecksumMismatch,
}

/// An authority-bound keyset cursor for graph query paging (#21519).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysetCursorV2 {
    /// BLAKE3 digest of the canonical query this cursor pages.
    pub query_digest: [u8; 32],
    /// Anchor of the snapshot the query reads from.
    pub snapshot_anchor: [u8; 32],
    /// Policy epoch the query was authorised under.
    pub policy_epoch: u64,
    /// BLAKE3 hash of the capability scope the reader holds.
    pub cap_scope_hash: [u8; 32],
    /// Sort/assertion key of the last row returned; the next page
    /// resumes strictly after it. Empty means "from the beginning".
    pub last_key: Vec<u8>,
}

impl KeysetCursorV2 {
    /// The wire tag identifying a v2 keyset cursor.
    const TAG: [u8; 3] = *b"KC2";
    /// Bytes before the trailing checksum: tag + digests + epoch +
    /// length prefix.
    const PAYLOAD_FIXED: usize = 3 + 32 + 32 + 8 + 32 + 4;

    /// A cursor at the very beginning of a result set (no last key).
    #[must_use]
    pub const fn beginning(
        query_digest: [u8; 32],
        snapshot_anchor: [u8; 32],
        policy_epoch: u64,
        cap_scope_hash: [u8; 32],
    ) -> Self {
        Self {
            query_digest,
            snapshot_anchor,
            policy_epoch,
            cap_scope_hash,
            last_key: Vec::new(),
        }
    }

    /// Whether this cursor's authority binding matches the context a
    /// query is being evaluated in. Any mismatch — different query,
    /// snapshot, policy epoch or capability scope — means the cursor
    /// must not be honoured.
    #[must_use]
    pub fn binds_to(
        &self,
        query_digest: &[u8; 32],
        snapshot_anchor: &[u8; 32],
        policy_epoch: u64,
        cap_scope_hash: &[u8; 32],
    ) -> bool {
        &self.query_digest == query_digest
            && &self.snapshot_anchor == snapshot_anchor
            && self.policy_epoch == policy_epoch
            && &self.cap_scope_hash == cap_scope_hash
    }

    /// Encode to the checksummed wire form.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::PAYLOAD_FIXED + self.last_key.len() + 32);
        out.extend_from_slice(&Self::TAG);
        out.extend_from_slice(&self.query_digest);
        out.extend_from_slice(&self.snapshot_anchor);
        out.extend_from_slice(&self.policy_epoch.to_be_bytes());
        out.extend_from_slice(&self.cap_scope_hash);
        out.extend_from_slice(
            &u32::try_from(self.last_key.len())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
        out.extend_from_slice(&self.last_key);
        let checksum = blake3::hash(&out);
        out.extend_from_slice(checksum.as_bytes());
        out
    }

    /// Decode the wire form, rejecting anything malformed or altered.
    ///
    /// # Errors
    /// [`KeysetCursorV2Error`] when the length, tag or checksum is off.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn decode(bytes: &[u8]) -> Result<Self, KeysetCursorV2Error> {
        if bytes.len() < Self::PAYLOAD_FIXED + 32 {
            return Err(KeysetCursorV2Error::BadLength);
        }
        if bytes[..3] != Self::TAG {
            return Err(KeysetCursorV2Error::BadTag);
        }
        let (payload, checksum) = bytes.split_at(bytes.len() - 32);
        if blake3::hash(payload).as_bytes() != checksum {
            return Err(KeysetCursorV2Error::ChecksumMismatch);
        }
        let key_len = u32::from_be_bytes(
            payload[Self::PAYLOAD_FIXED - 4..Self::PAYLOAD_FIXED]
                .try_into()
                .map_err(|_| KeysetCursorV2Error::BadLength)?,
        ) as usize;
        if payload.len() != Self::PAYLOAD_FIXED + key_len {
            return Err(KeysetCursorV2Error::BadLength);
        }
        let mut query_digest = [0u8; 32];
        query_digest.copy_from_slice(&payload[3..35]);
        let mut snapshot_anchor = [0u8; 32];
        snapshot_anchor.copy_from_slice(&payload[35..67]);
        let policy_epoch = u64::from_be_bytes(
            payload[67..75]
                .try_into()
                .map_err(|_| KeysetCursorV2Error::BadLength)?,
        );
        let mut cap_scope_hash = [0u8; 32];
        cap_scope_hash.copy_from_slice(&payload[75..107]);
        let last_key = payload[Self::PAYLOAD_FIXED..].to_vec();
        Ok(Self {
            query_digest,
            snapshot_anchor,
            policy_epoch,
            cap_scope_hash,
            last_key,
        })
    }
}

#[cfg(test)]
mod keyset_cursor_v2_tests {
    use super::{KeysetCursorV2, KeysetCursorV2Error};

    fn sample() -> KeysetCursorV2 {
        KeysetCursorV2 {
            query_digest: [1; 32],
            snapshot_anchor: [2; 32],
            policy_epoch: 7,
            cap_scope_hash: [3; 32],
            last_key: b"assertion-key-0042".to_vec(),
        }
    }

    /// Oracle: the #21519 `KeysetCursorV2` binding — the cursor is valid
    /// only for the (query, snapshot, policy epoch, cap scope) tuple
    /// it was minted under, and its wire form is tamper-evident.
    #[test]
    fn round_trip_preserves_every_field() {
        let cursor = sample();
        assert_eq!(KeysetCursorV2::decode(&cursor.encode()), Ok(cursor));
        let start = KeysetCursorV2::beginning([9; 32], [8; 32], 1, [7; 32]);
        assert_eq!(KeysetCursorV2::decode(&start.encode()), Ok(start));
    }

    #[test]
    fn binding_rejects_any_authority_change() {
        let cursor = sample();
        assert!(cursor.binds_to(&[1; 32], &[2; 32], 7, &[3; 32]));
        assert!(!cursor.binds_to(&[9; 32], &[2; 32], 7, &[3; 32])); // other query
        assert!(!cursor.binds_to(&[1; 32], &[9; 32], 7, &[3; 32])); // newer snapshot
        assert!(!cursor.binds_to(&[1; 32], &[2; 32], 8, &[3; 32])); // later epoch
        assert!(!cursor.binds_to(&[1; 32], &[2; 32], 7, &[9; 32])); // other scope
    }

    #[test]
    fn tampered_or_truncated_wire_forms_fail_closed() {
        let bytes = sample().encode();
        let mut flipped = bytes.clone();
        flipped[10] ^= 0xFF;
        assert_eq!(
            KeysetCursorV2::decode(&flipped),
            Err(KeysetCursorV2Error::ChecksumMismatch)
        );
        let mut retagged = bytes.clone();
        retagged[0] = b'X';
        // Retagging breaks the checksum too, but the tag check fires
        // first when the tag itself is wrong *and* re-checksummed;
        // either error is a rejection.
        assert!(KeysetCursorV2::decode(&retagged).is_err());
        assert_eq!(
            KeysetCursorV2::decode(&bytes[..20]),
            Err(KeysetCursorV2Error::BadLength)
        );
        assert_eq!(
            KeysetCursorV2::decode(&[]),
            Err(KeysetCursorV2Error::BadLength)
        );
    }
}
