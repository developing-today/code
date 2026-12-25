//! FlatBuffers verifier-before-root lint (#25581).
//!
//! Oracle: the issue's acceptance criteria — untrusted
//! network / IPC / disk buffers must go through the
//! FlatBuffers verifier (with bounded depth and table
//! limits) before any `root_as_*` access; the
//! `root_as_*_unchecked` accessors skip verification and
//! are unsafe on untrusted bytes. Raw-byte hashing of a
//! FlatBuffer payload is not a content identity unless
//! the payload is canonical, and `.fbs` struct layouts
//! are wire-fixed: removing or reordering fields of an
//! existing struct breaks the format (appending is the
//! only safe struct evolution, and even that is
//! constrained).
//!
//! The lint is pure: it consumes snapshots and emits
//! findings. It performs no I/O.

/// One FlatBuffer root-access snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatBufferUseSnapshot {
    pub path: String,
    /// True when the buffer comes from the network,
    /// IPC, disk, or another untrusted source.
    pub source_untrusted: bool,
    /// Root accessor used, e.g. `"root_as_message"` or
    /// `"root_as_message_unchecked"`.
    pub root_accessor: String,
    /// True when the verifier ran before root access.
    pub verifier_run: bool,
    /// Verifier maximum depth, when configured.
    pub verifier_max_depth: Option<usize>,
    /// Verifier maximum tables, when configured.
    pub verifier_max_tables: Option<usize>,
    /// True when the raw payload bytes are hashed as a
    /// content identity.
    pub hashes_raw_bytes: bool,
    /// True when the payload is in canonical form, so
    /// raw-byte hashing is a stable identity.
    pub payload_canonical: bool,
}

/// One `.fbs` struct-evolution snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FbsStructSnapshot {
    pub name: String,
    /// A field of an existing struct was removed.
    pub removed_field: bool,
    /// Fields of an existing struct were reordered.
    pub reordered_fields: bool,
    /// A field was appended to an existing struct.
    pub appended_field: bool,
}

/// The lint rules that can fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatBuffersRule {
    /// `root_as_*_unchecked` (or no verifier) on an
    /// untrusted buffer.
    UncheckedRootOnUntrusted,
    /// Verifier ran on an untrusted buffer without
    /// bounded depth / table limits.
    UnboundedVerifierLimits,
    /// Raw-byte hashing of a non-canonical payload.
    RawHashOfNonCanonicalPayload,
    /// Breaking layout mutation of an existing
    /// `.fbs` struct.
    BreakingStructLayoutChange,
}

/// One lint finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatBuffersFinding {
    pub rule: FlatBuffersRule,
    pub subject: String,
    pub detail: String,
}

/// Whether a root accessor is an unchecked variant.
pub fn is_unchecked_accessor(accessor: &str) -> bool {
    accessor.trim().ends_with("_unchecked")
}

/// Run the lint over root-access snapshots. Findings
/// follow input order, so output is stable for
/// scheduled diffs.
pub fn lint(uses: &[FlatBufferUseSnapshot]) -> Vec<FlatBuffersFinding> {
    let mut findings = Vec::new();
    for u in uses {
        if u.source_untrusted && (is_unchecked_accessor(&u.root_accessor) || !u.verifier_run) {
            findings.push(FlatBuffersFinding {
                rule: FlatBuffersRule::UncheckedRootOnUntrusted,
                subject: u.path.clone(),
                detail: format!(
                    "{} accesses an untrusted FlatBuffer via {} with \
                     verifier_run={}: unchecked root access on untrusted \
                     bytes is memory-unsafe; run the verifier first",
                    u.path, u.root_accessor, u.verifier_run
                ),
            });
        }
        if u.source_untrusted
            && u.verifier_run
            && (u.verifier_max_depth.is_none() || u.verifier_max_tables.is_none())
        {
            findings.push(FlatBuffersFinding {
                rule: FlatBuffersRule::UnboundedVerifierLimits,
                subject: u.path.clone(),
                detail: format!(
                    "{} verifies an untrusted FlatBuffer without bounded \
                     limits (max_depth: {:?}, max_tables: {:?}): set explicit \
                     depth and table limits so a hostile buffer cannot \
                     exhaust the verifier",
                    u.path, u.verifier_max_depth, u.verifier_max_tables
                ),
            });
        }
        if u.hashes_raw_bytes && !u.payload_canonical {
            findings.push(FlatBuffersFinding {
                rule: FlatBuffersRule::RawHashOfNonCanonicalPayload,
                subject: u.path.clone(),
                detail: format!(
                    "{} hashes raw FlatBuffer bytes as a content identity, \
                     but the payload is not canonical: distinct encodings \
                     of the same message hash differently",
                    u.path
                ),
            });
        }
    }
    findings
}

/// Run the lint over `.fbs` struct-evolution
/// snapshots.
pub fn lint_structs(structs: &[FbsStructSnapshot]) -> Vec<FlatBuffersFinding> {
    let mut findings = Vec::new();
    for s in structs {
        if s.removed_field || s.reordered_fields {
            findings.push(FlatBuffersFinding {
                rule: FlatBuffersRule::BreakingStructLayoutChange,
                subject: s.name.clone(),
                detail: format!(
                    "struct {} changed layout (removed_field: {}, \
                     reordered_fields: {}): FlatBuffers struct fields are \
                     wire-fixed by offset; remove/reorder breaks existing \
                     buffers — append-only evolution is required",
                    s.name, s.removed_field, s.reordered_fields
                ),
            });
        }
    }
    findings
}
