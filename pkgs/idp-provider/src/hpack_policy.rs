//! HPACK header-field representation policy (RFC 7541) — #25089.
//!
//! Pure audit/policy core for HTTP/2 header encoders:
//!
//! * Sensitive fields — `authorization`, `cookie`, and
//!   `proxy-authorization` — MUST be emitted as Literal Header Field
//!   Never Indexed representations (first byte `0001xxxx`, RFC 7541
//!   §6.2.3). Indexing a credential-bearing field, in either the
//!   incremental-indexing (`01xxxxxx`, §6.2.1) or without-indexing
//!   (`0000xxxx`, §6.2.2) form, is a policy violation: the value can
//!   be probed out of the dynamic table by a peer that shares the
//!   connection's compression context.
//! * Dynamic-table accounting follows RFC 7541 §4.1: an entry's size
//!   is the sum of its name length, its value length, and a fixed
//!   32-octet per-entry overhead. Insertion evicts from the oldest
//!   end until the entry fits (§4.4); an entry larger than the
//!   table's maximum size empties the table and is not added (§4.4);
//!   reducing the maximum evicts the same way (§4.3).
//!
//! Oracle: RFC 7541 (HPACK), as named in #25089.

use std::collections::VecDeque;
use std::fmt;

/// Fixed per-entry overhead in octets (RFC 7541 §4.1).
pub const ENTRY_OVERHEAD_OCTETS: usize = 32;

/// Field names that must never be indexed (compared ASCII
/// case-insensitively, per RFC 9110 field-name semantics).
pub const NEVER_INDEX_FIELDS: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

/// The representation form of a header field, classified from the
/// first byte of its encoded form (RFC 7541 §6).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiteralForm {
    /// `1xxxxxxx` — Indexed Header Field (§6.1).
    Indexed,
    /// `01xxxxxx` — Literal, Incremental Indexing (§6.2.1).
    LiteralIncrementalIndexing,
    /// `0000xxxx` — Literal, Without Indexing (§6.2.2).
    LiteralWithoutIndexing,
    /// `0001xxxx` — Literal, Never Indexed (§6.2.3).
    LiteralNeverIndexed,
    /// `001xxxxx` — Dynamic Table Size Update (§6.3).
    DynamicTableSizeUpdate,
}

/// Classify the first byte of an encoded header-field
/// representation. The patterns are mutually exclusive when tested
/// in this order: `1xxxxxxx`, `01xxxxxx`, `001xxxxx`, `0001xxxx`,
/// then the remaining `0000xxxx`.
pub fn classify_first_byte(first: u8) -> LiteralForm {
    if first & 0x80 != 0 {
        LiteralForm::Indexed
    } else if first & 0xC0 == 0x40 {
        LiteralForm::LiteralIncrementalIndexing
    } else if first & 0xE0 == 0x20 {
        LiteralForm::DynamicTableSizeUpdate
    } else if first & 0xF0 == 0x10 {
        LiteralForm::LiteralNeverIndexed
    } else {
        LiteralForm::LiteralWithoutIndexing
    }
}

/// Whether `name` is a sensitive field that must be emitted in the
/// Never Indexed form.
pub fn must_never_index(name: &str) -> bool {
    NEVER_INDEX_FIELDS
        .iter()
        .any(|f| f.eq_ignore_ascii_case(name))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PolicyError {
    /// A sensitive field was emitted in a form other than Never
    /// Indexed.
    SensitiveFieldIndexed { name: String, form: LiteralForm },
    /// A Dynamic Table Size Update appeared where a header field
    /// representation was required (it is only legal at the start of
    /// a header block, RFC 7541 §6.3).
    SizeUpdateAsField,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PolicyError::SensitiveFieldIndexed { name, form } => write!(
                f,
                "sensitive field {name:?} emitted as {form:?}; RFC 7541 §6.2.3 Never Indexed required"
            ),
            PolicyError::SizeUpdateAsField => write!(
                f,
                "dynamic table size update in header-field position (RFC 7541 §6.3)"
            ),
        }
    }
}

impl std::error::Error for PolicyError {}

/// Validate one emitted header field: `name` plus the first byte of
/// its encoded representation. Sensitive fields pass only as
/// `LiteralNeverIndexed`; any other field passes in any literal or
/// indexed form.
pub fn validate_field(name: &str, first_byte: u8) -> Result<(), PolicyError> {
    let form = classify_first_byte(first_byte);
    if form == LiteralForm::DynamicTableSizeUpdate {
        return Err(PolicyError::SizeUpdateAsField);
    }
    if must_never_index(name) && form != LiteralForm::LiteralNeverIndexed {
        return Err(PolicyError::SensitiveFieldIndexed {
            name: name.to_string(),
            form,
        });
    }
    Ok(())
}

/// Audit a whole emitted header block: returns every violation, in
/// block order (empty = conformant).
pub fn audit_header_block(fields: &[(&str, u8)]) -> Vec<PolicyError> {
    fields
        .iter()
        .filter_map(|(name, first)| validate_field(name, *first).err())
        .collect()
}

/// Size of one dynamic-table entry in octets (RFC 7541 §4.1):
/// name length + value length + 32.
pub fn entry_size(name: &str, value: &str) -> usize {
    name.len() + value.len() + ENTRY_OVERHEAD_OCTETS
}

/// A dynamic table with RFC 7541 §4 accounting. Entries are stored
/// newest-first, matching the index order of §4 (index 1 = newest
/// dynamic entry).
#[derive(Clone, Debug)]
pub struct DynamicTable {
    max_size: usize,
    entries: VecDeque<(String, String)>,
    size: usize,
}

impl DynamicTable {
    pub fn new(max_size: usize) -> Self {
        DynamicTable {
            max_size,
            entries: VecDeque::new(),
            size: 0,
        }
    }

    pub fn max_size(&self) -> usize {
        self.max_size
    }

    /// Current table size in octets (sum of entry sizes, §4.1).
    pub fn size(&self) -> usize {
        self.size
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn evict_oldest(&mut self) {
        if let Some((name, value)) = self.entries.pop_back() {
            self.size -= entry_size(&name, &value);
        }
    }

    /// Insert an entry (§4.4): evict oldest entries until the new
    /// entry fits, then add it as the newest. An entry larger than
    /// the maximum table size empties the table and is NOT added;
    /// returns false in that case, true when the entry was added.
    pub fn insert(&mut self, name: &str, value: &str) -> bool {
        let needed = entry_size(name, value);
        if needed > self.max_size {
            self.entries.clear();
            self.size = 0;
            return false;
        }
        while self.size + needed > self.max_size {
            self.evict_oldest();
        }
        self.entries
            .push_front((name.to_string(), value.to_string()));
        self.size += needed;
        true
    }

    /// Change the maximum size (§4.3): evict oldest entries until
    /// the table fits the new bound.
    pub fn set_max_size(&mut self, new_max: usize) {
        self.max_size = new_max;
        while self.size > self.max_size {
            self.evict_oldest();
        }
    }

    /// Entry by HPACK dynamic index (1 = newest), for audits.
    pub fn get(&self, index: usize) -> Option<(&str, &str)> {
        if index == 0 {
            return None;
        }
        self.entries
            .get(index - 1)
            .map(|(n, v)| (n.as_str(), v.as_str()))
    }
}
