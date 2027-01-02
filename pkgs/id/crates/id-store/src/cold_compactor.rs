//! Cold-history compaction planning (#21512, IDEA-0563, first slice).
//!
//! Hot stores (redb/SQLite/JetStream) hold recent signed graph events;
//! history that has gone cold should be sealed into large, immutable
//! columnar files — 64–256 MiB each — so object storage never drowns
//! in small-file PUT costs and cold analytics can range-read a handful
//! of big objects instead of millions of small ones. Writing those
//! files is a later slice (Parquet/Iceberg encoding and the S3/R2
//! adapters); this module is the **planner** every writer will share,
//! because the plan is where the format's promises are made:
//!
//! - **Sort order.** Events enter a segment sorted by
//!   `(tenant, graph, predicate, subject, seq)` — the order the issue
//!   names for the Parquet layout — so a segment's rows are one
//!   contiguous run of that key space and its first/last keys bound
//!   every lookup.
//! - **Segment discipline.** A segment never crosses a tenant or graph
//!   boundary (a tenant's cold history is never interleaved with
//!   another's in one object), seals once it reaches the target size,
//!   and never exceeds the maximum — except a single event larger than
//!   the maximum, which forms its own segment flagged
//!   [`SegmentPlan::oversize`] rather than being split mid-event.
//! - **Conflicts are refused, not merged.** Two events with the same
//!   sort key but different content hashes are a fork in the signed
//!   history; the planner reports them as [`PlanConflict`]s and plans
//!   neither, instead of silently picking a winner. Byte-identical
//!   duplicates are deduplicated and counted.
//! - **A verifiable manifest.** Each segment carries a digest chained
//!   over its events' content hashes in sort order, and the plan
//!   chains the segment digests into one manifest digest, so a signed
//!   snapshot manifest (the landed #18490 pattern) can commit to the
//!   whole compaction with a single hash.
//! - **Subject Bloom filter.** Each segment carries a dynamically sized
//!   Bloom filter over its distinct subjects (1% target false-positive
//!   rate, clamped to bounded word and probe counts, with backward-compatible
//!   decoding of legacy 1024-bit v1 filters), so a cold lookup can skip a
//!   segment without opening it. Bloom filters never give false negatives:
//!   a subject the filter rejects is certainly not in the segment.
//!
//! The planner is pure: it takes event descriptors (sort keys, encoded
//! sizes, content hashes) and returns a plan. Reading hot stores,
//! encoding Parquet, and uploading objects remain on #21512.

use std::collections::BTreeSet;

/// The smallest segment the planner will seal on size grounds
/// (64 MiB), from the issue's 64–256 MiB band.
pub const MIN_SEGMENT_BYTES: u64 = 64 * 1024 * 1024;

/// The largest segment the planner will ever produce from more than
/// one event (256 MiB), from the issue's 64–256 MiB band.
pub const MAX_SEGMENT_BYTES: u64 = 256 * 1024 * 1024;

/// Target false-positive rate for dynamically sized [`SubjectBloom`] filters (1%).
pub const DEFAULT_BLOOM_FP_RATE: f64 = 0.01;

/// Minimum Bloom filter size in 64-bit words (16 words = 1024 bits, matching
/// the legacy fixed-size floor).
pub const MIN_BLOOM_WORDS: usize = 16;

/// Maximum Bloom filter size in 64-bit words (262,144 words = 2 MiB =
/// 16,777,216 bits, ~1.75M distinct subjects at 1% FP). Caps allocation on
/// untrusted inputs.
pub const MAX_BLOOM_WORDS: usize = 262_144;

/// Minimum number of hash probes per subject.
pub const MIN_BLOOM_HASHES: u8 = 1;

/// Maximum number of hash probes per subject.
pub const MAX_BLOOM_HASHES: u8 = 16;

/// Fixed word count of legacy (v1) fixed-size Bloom filters.
const LEGACY_BLOOM_WORDS: usize = 16;

/// Fixed byte length of legacy (v1) raw `[u64; 16]` encodings (128 bytes).
pub const LEGACY_BLOOM_BYTES: usize = LEGACY_BLOOM_WORDS * 8;

/// Number of hash probes used by legacy (v1) fixed-size Bloom filters.
const LEGACY_BLOOM_HASHES: u8 = 3;

/// Magic bytes identifying the dynamic (v2) serialized Bloom filter format.
const BLOOM_V2_MAGIC: [u8; 4] = *b"SBF2";

/// Format version byte for the dynamic (v2) serialized Bloom filter format.
const BLOOM_V2_VERSION: u8 = 2;

/// Fixed header length in bytes for dynamic (v2) encoding:
/// 4 (magic) + 1 (version) + 1 (hash_count) + 2 (reserved flags) + 4 (word_count).
const BLOOM_V2_HEADER_LEN: usize = 12;

/// One cold event's descriptor: everything the planner needs, and
/// nothing it does not (no payloads cross this boundary).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ColdEvent {
    /// Owning tenant.
    pub tenant: String,
    /// Graph the event belongs to.
    pub graph: String,
    /// Predicate (triple/edge kind) of the event.
    pub predicate: String,
    /// Subject the event is about.
    pub subject: String,
    /// Sequence number within `(tenant, graph, predicate, subject)`.
    pub seq: u64,
    /// Encoded size of the event in bytes, as it will occupy the file.
    pub encoded_bytes: u64,
    /// Content hash of the signed event.
    pub hash: [u8; 32],
}

impl ColdEvent {
    /// The sort key the segment layout orders by.
    fn sort_key(&self) -> (&str, &str, &str, &str, u64) {
        (
            &self.tenant,
            &self.graph,
            &self.predicate,
            &self.subject,
            self.seq,
        )
    }
}

/// Planner sizing: seal a segment when it reaches `target_bytes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactionConfig {
    /// Do not seal a segment below this size on size grounds alone
    /// (tenant/graph boundaries and end-of-input still seal).
    pub min_bytes: u64,
    /// Seal as soon as a segment reaches this size.
    pub target_bytes: u64,
    /// Never add an event that would push a segment past this size.
    pub max_bytes: u64,
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self {
            min_bytes: MIN_SEGMENT_BYTES,
            target_bytes: 128 * 1024 * 1024,
            max_bytes: MAX_SEGMENT_BYTES,
        }
    }
}

impl CompactionConfig {
    /// Whether this configuration is coherent: positive and ordered
    /// `min <= target <= max`. An incoherent configuration plans
    /// nothing rather than planning badly.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.min_bytes > 0
            && self.min_bytes <= self.target_bytes
            && self.target_bytes <= self.max_bytes
    }
}

/// Probe derivation scheme used by a [`SubjectBloom`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeScheme {
    /// Legacy fixed 1024-bit format: three 16-bit probes from BLAKE3 bytes 0..6.
    LegacyU16,
    /// Dynamic v2 format: Dillinger–Manolios enhanced double hashing over BLAKE3.
    DoubleHash,
}

/// Error returned when decoding a serialized [`SubjectBloom`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubjectBloomDecodeError {
    /// Byte slice does not match the legacy 128-byte layout or a valid v2 header.
    #[error("invalid subject bloom encoding: length {len}")]
    InvalidFormat {
        /// Actual byte length encountered.
        len: usize,
    },
    /// Unsupported v2 format version byte.
    #[error("unsupported subject bloom version: {version}")]
    UnsupportedVersion {
        /// Version byte read from the header.
        version: u8,
    },
    /// Reserved header flags were non-zero.
    #[error("non-zero reserved flags in subject bloom header: {flags:#06x}")]
    InvalidFlags {
        /// Flags value read from the header.
        flags: u16,
    },
    /// Hash count outside `[MIN_BLOOM_HASHES, MAX_BLOOM_HASHES]`.
    #[error("subject bloom hash count {hash_count} out of range [{min}, {max}]")]
    InvalidHashCount {
        /// Hash count read from the header.
        hash_count: u8,
        /// Minimum allowed hash count.
        min: u8,
        /// Maximum allowed hash count.
        max: u8,
    },
    /// Word count outside `[MIN_BLOOM_WORDS, MAX_BLOOM_WORDS]`.
    #[error("subject bloom word count {word_count} out of range [{min}, {max}]")]
    WordCountOutOfBounds {
        /// Word count read from the header.
        word_count: usize,
        /// Minimum allowed word count.
        min: usize,
        /// Maximum allowed word count.
        max: usize,
    },
    /// Declared word count does not match the remaining payload byte length.
    #[error("subject bloom payload length mismatch: expected {expected} bytes, got {actual}")]
    LengthMismatch {
        /// Expected total encoded byte length.
        expected: usize,
        /// Actual byte slice length.
        actual: usize,
    },
}

/// A dynamically sized Bloom filter over one segment's subjects.
///
/// Sized for [`DEFAULT_BLOOM_FP_RATE`] (1%) using
/// `m = ceil(-n * ln(p) / (ln 2)^2)` rounded up to 64-bit words and
/// `k = max(1, round((m / n) * ln 2))`, clamped to
/// `[MIN_BLOOM_WORDS, MAX_BLOOM_WORDS]` and `[MIN_BLOOM_HASHES, MAX_BLOOM_HASHES]`.
///
/// Preserves backward-compatible decoding of legacy fixed 1024-bit (128-byte)
/// raw `[u64; 16]` filters using their original three `u16` BLAKE3 probes.
/// The guarantee that matters is one-directional — no false negatives, ever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectBloom {
    bits: Vec<u64>,
    hash_count: u8,
    scheme: ProbeScheme,
}

impl Default for SubjectBloom {
    fn default() -> Self {
        Self::new()
    }
}

impl SubjectBloom {
    /// Construct an empty dynamic Bloom filter sized at the minimum floor
    /// (`MIN_BLOOM_WORDS` = 16 words = 1024 bits).
    #[must_use]
    pub fn new() -> Self {
        Self::with_expected_items(0)
    }

    /// Construct an empty dynamic Bloom filter sized for `expected_items`
    /// distinct subjects at [`DEFAULT_BLOOM_FP_RATE`] (1%).
    #[must_use]
    pub fn with_expected_items(expected_items: usize) -> Self {
        Self::with_expected_items_and_fp_rate(expected_items, DEFAULT_BLOOM_FP_RATE)
    }

    /// Construct an empty dynamic Bloom filter sized for `expected_items`
    /// distinct subjects at `fp_rate`. Invalid rates (non-finite or outside
    /// `(0.0, 1.0)`) fall back to [`DEFAULT_BLOOM_FP_RATE`].
    #[must_use]
    pub fn with_expected_items_and_fp_rate(expected_items: usize, fp_rate: f64) -> Self {
        let (word_count, hash_count) = Self::size_for(expected_items, fp_rate);
        Self {
            bits: vec![0u64; word_count],
            hash_count,
            scheme: ProbeScheme::DoubleHash,
        }
    }

    /// Build a dynamically sized Bloom filter over `subjects`, sizing `m` and
    /// `k` from `subjects.len()`. Callers should pass distinct subjects for
    /// exact sizing.
    #[must_use]
    pub fn from_subjects<'a>(subjects: impl ExactSizeIterator<Item = &'a str>) -> Self {
        let mut bloom = Self::with_expected_items(subjects.len());
        for subject in subjects {
            bloom.insert(subject);
        }
        bloom
    }

    /// Compute `(word_count, hash_count)` for `expected_items` at `fp_rate`:
    ///
    /// - `m = ceil(-n * ln(p) / (ln 2)^2)` rounded up to 64-bit words,
    ///   clamped to `[MIN_BLOOM_WORDS, MAX_BLOOM_WORDS]`.
    /// - `k = max(1, round((m / n) * ln 2))`,
    ///   clamped to `[MIN_BLOOM_HASHES, MAX_BLOOM_HASHES]`.
    ///
    /// For `expected_items == 0`, returns `(MIN_BLOOM_WORDS, LEGACY_BLOOM_HASHES)`
    /// so empty filters occupy the minimum size with all bits zeroed.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn size_for(expected_items: usize, fp_rate: f64) -> (usize, u8) {
        if expected_items == 0 {
            return (MIN_BLOOM_WORDS, LEGACY_BLOOM_HASHES);
        }
        let p = if fp_rate.is_finite() && fp_rate > 0.0 && fp_rate < 1.0 {
            fp_rate
        } else {
            DEFAULT_BLOOM_FP_RATE
        };
        let n = expected_items as f64;
        let ln2 = std::f64::consts::LN_2;
        let raw_bits = (-n * p.ln() / (ln2 * ln2)).ceil();
        let word_count = if !raw_bits.is_finite() || raw_bits <= 0.0 {
            MIN_BLOOM_WORDS
        } else {
            let raw_words = (raw_bits / 64.0).ceil();
            if raw_words >= MAX_BLOOM_WORDS as f64 {
                MAX_BLOOM_WORDS
            } else {
                (raw_words as usize).clamp(MIN_BLOOM_WORDS, MAX_BLOOM_WORDS)
            }
        };
        let m_bits = (word_count as f64) * 64.0;
        let raw_k = ((m_bits / n) * ln2).round();
        let hash_count = if !raw_k.is_finite() || raw_k <= f64::from(MIN_BLOOM_HASHES) {
            MIN_BLOOM_HASHES
        } else if raw_k >= f64::from(MAX_BLOOM_HASHES) {
            MAX_BLOOM_HASHES
        } else {
            raw_k as u8
        };
        (word_count, hash_count)
    }

    fn probe_list(
        subject: &str,
        bit_len: usize,
        hash_count: u8,
        scheme: ProbeScheme,
    ) -> ([usize; MAX_BLOOM_HASHES as usize], usize) {
        let digest = blake3::hash(subject.as_bytes());
        let bytes = digest.as_bytes();
        let mut out = [0usize; MAX_BLOOM_HASHES as usize];
        let mut count = 0usize;
        match scheme {
            ProbeScheme::LegacyU16 => {
                for index in 0..usize::from(LEGACY_BLOOM_HASHES) {
                    let word =
                        usize::from(u16::from_le_bytes([bytes[index * 2], bytes[index * 2 + 1]]));
                    out[count] = word % bit_len;
                    count += 1;
                }
            }
            ProbeScheme::DoubleHash => {
                let h1 = u64::from_le_bytes([
                    bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
                ]);
                let h2 = u64::from_le_bytes([
                    bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                    bytes[15],
                ]);
                let m = bit_len as u64;
                let k = usize::from(hash_count).min(MAX_BLOOM_HASHES as usize);
                // Enhanced double hashing (Dillinger & Manolios): avoids
                // degenerate probe cycles when h2 shares factors with m.
                let mut a = h1;
                let mut b = h2;
                for (i, slot) in out.iter_mut().take(k).enumerate() {
                    #[allow(clippy::cast_possible_truncation)]
                    {
                        *slot = (a % m) as usize;
                    }
                    a = a.wrapping_add(b);
                    b = b.wrapping_add(i as u64);
                }
                count = k;
            }
        }
        (out, count)
    }

    /// Record `subject` in this Bloom filter.
    pub fn insert(&mut self, subject: &str) {
        let bit_len = self.bits.len() * 64;
        if bit_len == 0 {
            return;
        }
        let (probes, count) = Self::probe_list(subject, bit_len, self.hash_count, self.scheme);
        for &probe in probes.iter().take(count) {
            if let Some(word) = self.bits.get_mut(probe / 64) {
                *word |= 1u64 << (probe % 64);
            }
        }
    }

    /// Whether `subject` may be in the segment. `false` is certain
    /// (the subject is not there); `true` is a maybe.
    #[must_use]
    pub fn may_contain(&self, subject: &str) -> bool {
        let bit_len = self.bits.len() * 64;
        if bit_len == 0 {
            return false;
        }
        let (probes, count) = Self::probe_list(subject, bit_len, self.hash_count, self.scheme);
        probes.iter().take(count).all(|&probe| {
            self.bits
                .get(probe / 64)
                .is_some_and(|word| word & (1u64 << (probe % 64)) != 0)
        })
    }

    /// Whether no subjects have been inserted into this Bloom filter.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bits.iter().all(|&word| word == 0)
    }

    /// Number of 64-bit words backing this filter.
    #[must_use]
    pub fn word_len(&self) -> usize {
        self.bits.len()
    }

    /// Total number of bits backing this filter (`word_len() * 64`).
    #[must_use]
    pub fn bit_len(&self) -> usize {
        self.bits.len() * 64
    }

    /// Number of hash probes performed per subject.
    #[must_use]
    pub const fn hash_count(&self) -> u8 {
        self.hash_count
    }

    /// Serialize this filter.
    ///
    /// Dynamic filters use the self-describing v2 layout:
    /// `b"SBF2" | version(u8=2) | hash_count(u8) | flags(u16=0 LE) | word_count(u32 LE) | words(LE u64[])`.
    /// Decoded legacy 1024-bit filters re-encode to their exact 128-byte raw
    /// `[u64; 16]` little-endian representation.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        if self.scheme == ProbeScheme::LegacyU16 && self.bits.len() == LEGACY_BLOOM_WORDS {
            let mut out = Vec::with_capacity(LEGACY_BLOOM_BYTES);
            for &word in &self.bits {
                out.extend_from_slice(&word.to_le_bytes());
            }
            return out;
        }
        let word_count = u32::try_from(self.bits.len()).unwrap_or(0);
        let total = BLOOM_V2_HEADER_LEN + self.bits.len() * 8;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&BLOOM_V2_MAGIC);
        out.push(BLOOM_V2_VERSION);
        out.push(self.hash_count);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&word_count.to_le_bytes());
        for &word in &self.bits {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out
    }

    /// Deserialize a [`SubjectBloom`] from either the dynamic v2 format or the
    /// legacy fixed 128-byte (`[u64; 16]`) format.
    ///
    /// Header bounds (`MIN_BLOOM_WORDS..=MAX_BLOOM_WORDS`,
    /// `MIN_BLOOM_HASHES..=MAX_BLOOM_HASHES`, exact payload length) are
    /// validated before allocating any backing storage.
    pub fn decode(bytes: &[u8]) -> Result<Self, SubjectBloomDecodeError> {
        if bytes.len() == LEGACY_BLOOM_BYTES {
            let mut bits = Vec::with_capacity(LEGACY_BLOOM_WORDS);
            for chunk in bytes.chunks_exact(8) {
                let word = u64::from_le_bytes([
                    chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
                ]);
                bits.push(word);
            }
            return Ok(Self {
                bits,
                hash_count: LEGACY_BLOOM_HASHES,
                scheme: ProbeScheme::LegacyU16,
            });
        }

        if bytes.len() < BLOOM_V2_HEADER_LEN || !bytes.starts_with(&BLOOM_V2_MAGIC) {
            return Err(SubjectBloomDecodeError::InvalidFormat { len: bytes.len() });
        }

        let version = bytes[4];
        if version != BLOOM_V2_VERSION {
            return Err(SubjectBloomDecodeError::UnsupportedVersion { version });
        }

        let hash_count = bytes[5];
        if !(MIN_BLOOM_HASHES..=MAX_BLOOM_HASHES).contains(&hash_count) {
            return Err(SubjectBloomDecodeError::InvalidHashCount {
                hash_count,
                min: MIN_BLOOM_HASHES,
                max: MAX_BLOOM_HASHES,
            });
        }

        let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
        if flags != 0 {
            return Err(SubjectBloomDecodeError::InvalidFlags { flags });
        }

        let word_count_u32 = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let word_count = usize::try_from(word_count_u32).map_err(|_| {
            SubjectBloomDecodeError::WordCountOutOfBounds {
                word_count: usize::MAX,
                min: MIN_BLOOM_WORDS,
                max: MAX_BLOOM_WORDS,
            }
        })?;
        if !(MIN_BLOOM_WORDS..=MAX_BLOOM_WORDS).contains(&word_count) {
            return Err(SubjectBloomDecodeError::WordCountOutOfBounds {
                word_count,
                min: MIN_BLOOM_WORDS,
                max: MAX_BLOOM_WORDS,
            });
        }

        let expected = word_count
            .checked_mul(8)
            .and_then(|n| n.checked_add(BLOOM_V2_HEADER_LEN));
        if expected != Some(bytes.len()) {
            return Err(SubjectBloomDecodeError::LengthMismatch {
                expected: expected.unwrap_or(usize::MAX),
                actual: bytes.len(),
            });
        }

        let mut bits = Vec::with_capacity(word_count);
        for chunk in bytes[BLOOM_V2_HEADER_LEN..].chunks_exact(8) {
            let word = u64::from_le_bytes([
                chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
            ]);
            bits.push(word);
        }

        Ok(Self {
            bits,
            hash_count,
            scheme: ProbeScheme::DoubleHash,
        })
    }
}

/// One planned segment: a contiguous, sorted run of events for one
/// tenant and one graph, ready for a writer to encode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentPlan {
    /// Position of this segment in the plan (0-based, in sort order).
    pub index: usize,
    /// The tenant every event in this segment belongs to.
    pub tenant: String,
    /// The graph every event in this segment belongs to.
    pub graph: String,
    /// Sort key of the first event, as `(predicate, subject, seq)`.
    pub first_key: (String, String, u64),
    /// Sort key of the last event, as `(predicate, subject, seq)`.
    pub last_key: (String, String, u64),
    /// Events in the segment.
    pub event_count: u64,
    /// Total encoded bytes of the segment's events.
    pub total_bytes: u64,
    /// True only for a segment holding one event larger than the
    /// configured maximum: kept whole, and flagged so operators can
    /// see the exception instead of discovering it in object storage.
    pub oversize: bool,
    /// Bloom filter over the segment's subjects.
    pub subjects: SubjectBloom,
    /// Digest chained over the events' content hashes in sort order.
    pub digest: [u8; 32],
}

/// Two events share a sort key but not a content hash: a fork in the
/// signed history that a human (or a fork-resolution slice) must
/// settle. Neither event is planned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanConflict {
    /// The shared sort key, as `(tenant, graph, predicate, subject, seq)`.
    pub key: (String, String, String, String, u64),
    /// The competing content hashes, sorted.
    pub hashes: Vec<[u8; 32]>,
}

/// A finished compaction plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionPlan {
    /// The segments to write, in sort order.
    pub segments: Vec<SegmentPlan>,
    /// Sort-key conflicts refused by the planner (see [`PlanConflict`]).
    pub conflicts: Vec<PlanConflict>,
    /// Byte-identical duplicate events dropped before planning.
    pub duplicates_dropped: u64,
}

impl CompactionPlan {
    /// One digest committing to the whole plan: the segment digests
    /// chained in plan order. Empty plans digest the empty chain.
    #[must_use]
    pub fn manifest_digest(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id/cold-compaction/manifest/v1\0");
        for segment in &self.segments {
            hasher.update(&segment.digest);
        }
        *hasher.finalize().as_bytes()
    }

    /// Total planned events across all segments.
    #[must_use]
    pub fn total_events(&self) -> u64 {
        self.segments
            .iter()
            .fold(0u64, |acc, seg| acc.saturating_add(seg.event_count))
    }

    /// Total encoded bytes across all planned segments.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.segments
            .iter()
            .fold(0u64, |acc, seg| acc.saturating_add(seg.total_bytes))
    }

    /// Number of single-event oversize segments in this plan.
    #[must_use]
    pub fn oversize_count(&self) -> usize {
        self.segments.iter().filter(|seg| seg.oversize).count()
    }

    /// Whether any sort-key conflicts were detected and refused.
    #[must_use]
    pub fn has_conflicts(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// Plan a compaction over `events` under `config`. The input order
/// does not matter: planning sorts, deduplicates, and detects
/// conflicts first, so the same event set always yields the same plan
/// (and the same manifest digest) however it was enumerated.
///
/// An invalid configuration yields an empty plan with no conflicts —
/// planning nothing is the only safe answer to incoherent sizing.
#[must_use]
pub fn plan(events: &[ColdEvent], config: &CompactionConfig) -> CompactionPlan {
    let mut outcome = CompactionPlan {
        segments: Vec::new(),
        conflicts: Vec::new(),
        duplicates_dropped: 0,
    };
    if !config.is_valid() || events.is_empty() {
        return outcome;
    }

    // Sort references once in a single contiguous buffer instead of allocating
    // per-key BTreeMap nodes and Vecs for every event.
    let mut sorted: Vec<&ColdEvent> = events.iter().collect();
    sorted.sort_unstable_by_key(|event| (event.sort_key(), event.hash, event.encoded_bytes));

    let mut clean: Vec<&ColdEvent> = Vec::with_capacity(sorted.len());
    let mut idx = 0usize;
    while idx < sorted.len() {
        let first = sorted[idx];
        let key = first.sort_key();
        let mut end = idx + 1;
        let mut conflict = false;
        while end < sorted.len() && sorted[end].sort_key() == key {
            if sorted[end].hash != first.hash {
                conflict = true;
            }
            end += 1;
        }
        if conflict {
            let mut hashes: Vec<[u8; 32]> =
                sorted[idx..end].iter().map(|event| event.hash).collect();
            hashes.sort_unstable();
            hashes.dedup();
            outcome.conflicts.push(PlanConflict {
                key: (
                    key.0.to_string(),
                    key.1.to_string(),
                    key.2.to_string(),
                    key.3.to_string(),
                    key.4,
                ),
                hashes,
            });
        } else {
            let dups = u64::try_from(end - idx - 1).unwrap_or(u64::MAX);
            outcome.duplicates_dropped = outcome.duplicates_dropped.saturating_add(dups);
            clean.push(first);
        }
        idx = end;
    }
    debug_assert!(
        clean
            .windows(2)
            .all(|pair| pair[0].sort_key() <= pair[1].sort_key())
    );

    let mut current: Option<SegmentBuilder<'_>> = None;
    for event in clean {
        let boundary = current.as_ref().is_some_and(|segment| {
            segment.first_event.tenant != event.tenant || segment.first_event.graph != event.graph
        });
        if boundary {
            if let Some(segment) = current.take() {
                outcome
                    .segments
                    .push(segment.finish(outcome.segments.len()));
            }
        }
        let mut segment = current
            .take()
            .unwrap_or_else(|| SegmentBuilder::new(event, config));
        if !segment.fits(event, config) {
            outcome
                .segments
                .push(segment.finish(outcome.segments.len()));
            segment = SegmentBuilder::new(event, config);
        }
        segment.add(event);
        if segment.total_bytes >= config.target_bytes {
            outcome
                .segments
                .push(segment.finish(outcome.segments.len()));
        } else {
            current = Some(segment);
        }
    }
    if let Some(segment) = current.take() {
        outcome
            .segments
            .push(segment.finish(outcome.segments.len()));
    }
    outcome
}

/// Accumulates one segment during planning without per-event key clones.
struct SegmentBuilder<'a> {
    first_event: &'a ColdEvent,
    last_event: &'a ColdEvent,
    event_count: u64,
    total_bytes: u64,
    oversize: bool,
    max_bytes: u64,
    subjects: BTreeSet<&'a str>,
    hasher: blake3::Hasher,
}

impl<'a> SegmentBuilder<'a> {
    fn new(first: &'a ColdEvent, config: &CompactionConfig) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id/cold-compaction/segment/v1\0");
        Self {
            first_event: first,
            last_event: first,
            event_count: 0,
            total_bytes: 0,
            oversize: false,
            max_bytes: config.max_bytes,
            subjects: BTreeSet::new(),
            hasher,
        }
    }

    /// Whether `event` may join this segment without breaking the
    /// maximum. An empty segment always accepts its first event (the
    /// oversize-single case); a non-empty one refuses what would push
    /// it past the maximum.
    fn fits(&self, event: &ColdEvent, config: &CompactionConfig) -> bool {
        self.event_count == 0
            || self.total_bytes.saturating_add(event.encoded_bytes) <= config.max_bytes
    }

    fn add(&mut self, event: &'a ColdEvent) {
        if self.event_count == 0 && event.encoded_bytes > 0 {
            self.oversize = event.encoded_bytes > self.max_bytes;
        }
        self.last_event = event;
        self.event_count += 1;
        self.total_bytes = self.total_bytes.saturating_add(event.encoded_bytes);
        self.subjects.insert(event.subject.as_str());
        self.hasher.update(&event.hash);
    }

    fn finish(self, index: usize) -> SegmentPlan {
        let subjects = SubjectBloom::from_subjects(self.subjects.into_iter());
        SegmentPlan {
            index,
            tenant: self.first_event.tenant.clone(),
            graph: self.first_event.graph.clone(),
            first_key: (
                self.first_event.predicate.clone(),
                self.first_event.subject.clone(),
                self.first_event.seq,
            ),
            last_key: (
                self.last_event.predicate.clone(),
                self.last_event.subject.clone(),
                self.last_event.seq,
            ),
            event_count: self.event_count,
            total_bytes: self.total_bytes,
            oversize: self.oversize,
            subjects,
            digest: *self.hasher.finalize().as_bytes(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn config() -> CompactionConfig {
        CompactionConfig {
            min_bytes: 64 * MIB,
            target_bytes: 128 * MIB,
            max_bytes: 256 * MIB,
        }
    }

    fn event(tenant: &str, graph: &str, subject: &str, seq: u64, mib: u64, tag: u8) -> ColdEvent {
        let mut hash = [0u8; 32];
        hash[0] = tag;
        hash[1] = u8::try_from(seq % 251).unwrap_or(0);
        ColdEvent {
            tenant: tenant.to_string(),
            graph: graph.to_string(),
            predicate: "edge".to_string(),
            subject: subject.to_string(),
            seq,
            encoded_bytes: mib * MIB,
            hash,
        }
    }

    // The oracle is the issue's layout contract: sorted by
    // (tenant, graph, predicate, subject, seq), sealed into the
    // 64-256 MiB band, never across tenant/graph boundaries.
    #[test]
    fn segments_seal_at_target_and_stay_sorted() {
        let events = vec![
            event("t1", "g1", "s-b", 1, 40, 1),
            event("t1", "g1", "s-a", 2, 40, 2),
            event("t1", "g1", "s-a", 1, 40, 3),
            event("t1", "g1", "s-c", 1, 40, 4),
            event("t1", "g1", "s-d", 1, 40, 5),
        ];
        let planned = plan(&events, &config());
        assert!(planned.conflicts.is_empty());
        assert_eq!(planned.segments.len(), 2);
        let first = &planned.segments[0];
        assert_eq!(first.event_count, 4);
        assert_eq!(first.total_bytes, 160 * MIB);
        assert_eq!(first.first_key, ("edge".into(), "s-a".into(), 1));
        assert_eq!(first.last_key, ("edge".into(), "s-c".into(), 1));
        assert_eq!(planned.segments[1].event_count, 1);
    }

    #[test]
    fn tenant_and_graph_boundaries_always_seal() {
        let events = vec![
            event("t1", "g1", "s", 1, 10, 1),
            event("t1", "g2", "s", 1, 10, 2),
            event("t2", "g2", "s", 1, 10, 3),
        ];
        let planned = plan(&events, &config());
        assert_eq!(planned.segments.len(), 3);
        assert_eq!(planned.segments[0].graph, "g1");
        assert_eq!(planned.segments[1].tenant, "t1");
        assert_eq!(planned.segments[2].tenant, "t2");
    }

    #[test]
    fn maximum_is_never_exceeded_by_grouping() {
        // 100 MiB events: two fit (200 <= 256), a third would not.
        let events: Vec<ColdEvent> = (0..5)
            .map(|i| event("t", "g", "s", i, 100, u8::try_from(i).unwrap()))
            .collect();
        let planned = plan(&events, &config());
        for segment in &planned.segments {
            assert!(
                segment.total_bytes <= 256 * MIB,
                "segment {} is {} bytes",
                segment.index,
                segment.total_bytes
            );
            assert!(!segment.oversize);
        }
        assert_eq!(
            planned.segments.iter().map(|s| s.event_count).sum::<u64>(),
            5
        );
    }

    #[test]
    fn a_single_oversize_event_forms_its_own_flagged_segment() {
        let events = vec![
            event("t", "g", "s", 1, 10, 1),
            event("t", "g", "s", 2, 300, 2),
            event("t", "g", "s", 3, 10, 3),
        ];
        let planned = plan(&events, &config());
        let oversize: Vec<&SegmentPlan> = planned.segments.iter().filter(|s| s.oversize).collect();
        assert_eq!(oversize.len(), 1);
        assert_eq!(oversize[0].event_count, 1);
        assert_eq!(oversize[0].total_bytes, 300 * MIB);
    }

    #[test]
    fn conflicts_are_refused_and_duplicates_dropped() {
        let original = event("t", "g", "s", 1, 10, 1);
        let mut fork = original.clone();
        fork.hash = [9u8; 32];
        let planned = plan(&[original.clone(), original, fork], &config());
        assert_eq!(planned.conflicts.len(), 1);
        assert_eq!(planned.conflicts[0].hashes.len(), 2);
        assert!(
            planned.segments.is_empty(),
            "a forked key must not be planned"
        );
        assert_eq!(planned.duplicates_dropped, 0);

        let dup = event("t", "g", "s", 1, 10, 1);
        let planned = plan(&[dup.clone(), dup], &config());
        assert_eq!(planned.duplicates_dropped, 1);
        assert_eq!(planned.segments[0].event_count, 1);
    }

    #[test]
    fn bloom_filter_has_no_false_negatives() {
        let events: Vec<ColdEvent> = (0..40)
            .map(|i| {
                event(
                    "t",
                    "g",
                    &format!("subject-{i}"),
                    1,
                    2,
                    u8::try_from(i).unwrap(),
                )
            })
            .collect();
        let planned = plan(&events, &config());
        assert_eq!(planned.segments.len(), 1);
        let bloom = &planned.segments[0].subjects;
        for i in 0..40 {
            assert!(
                bloom.may_contain(&format!("subject-{i}")),
                "subject-{i} must not be a false negative"
            );
        }
    }

    #[test]
    fn planning_is_deterministic_under_shuffle() {
        let events: Vec<ColdEvent> = (0..20)
            .map(|i| {
                event(
                    "t",
                    "g",
                    &format!("s-{i:02}"),
                    1,
                    10,
                    u8::try_from(i).unwrap(),
                )
            })
            .collect();
        let mut shuffled = events.clone();
        shuffled.reverse();
        let a = plan(&events, &config());
        let b = plan(&shuffled, &config());
        assert_eq!(a, b);
        assert_ne!(a.manifest_digest(), [0u8; 32]);
    }

    #[test]
    fn invalid_config_plans_nothing() {
        let bad = CompactionConfig {
            min_bytes: 10,
            target_bytes: 5,
            max_bytes: 1,
        };
        let planned = plan(&[event("t", "g", "s", 1, 10, 1)], &bad);
        assert!(planned.segments.is_empty());
        assert!(CompactionConfig::default().is_valid());
    }

    #[test]
    fn plan_summary_helpers_and_bloom_empty_check() {
        let empty = plan(&[], &config());
        assert_eq!(empty.total_events(), 0);
        assert_eq!(empty.total_bytes(), 0);
        assert_eq!(empty.oversize_count(), 0);
        assert!(!empty.has_conflicts());
        assert!(SubjectBloom::new().is_empty());

        let events = vec![
            event("t", "g", "s-1", 1, 10, 1),
            event("t", "g", "s-2", 2, 300, 2),
        ];
        let planned = plan(&events, &config());
        assert_eq!(planned.total_events(), 2);
        assert_eq!(planned.total_bytes(), 310 * MIB);
        assert_eq!(planned.oversize_count(), 1);
        assert!(!planned.has_conflicts());
        assert!(!planned.segments[0].subjects.is_empty());
    }

    /// Deterministic SplitMix64 PRNG so randomized subject sets are reproducible.
    fn next_u64(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Reference implementation of the legacy (v1) fixed 1024-bit, 3-probe filter
    /// used as the compatibility oracle for `SubjectBloom::decode`.
    struct LegacyBloomOracle {
        bits: [u64; LEGACY_BLOOM_WORDS],
    }

    impl LegacyBloomOracle {
        fn new() -> Self {
            Self {
                bits: [0u64; LEGACY_BLOOM_WORDS],
            }
        }

        fn probes(subject: &str) -> [usize; 3] {
            let digest = blake3::hash(subject.as_bytes());
            let bytes = digest.as_bytes();
            let mut out = [0usize; 3];
            for (index, slot) in out.iter_mut().enumerate() {
                let word =
                    usize::from(u16::from_le_bytes([bytes[index * 2], bytes[index * 2 + 1]]));
                *slot = word % (LEGACY_BLOOM_WORDS * 64);
            }
            out
        }

        fn insert(&mut self, subject: &str) {
            for probe in Self::probes(subject) {
                self.bits[probe / 64] |= 1u64 << (probe % 64);
            }
        }

        fn may_contain(&self, subject: &str) -> bool {
            Self::probes(subject)
                .iter()
                .all(|&probe| self.bits[probe / 64] & (1u64 << (probe % 64)) != 0)
        }

        fn encode(&self) -> Vec<u8> {
            let mut out = Vec::with_capacity(LEGACY_BLOOM_BYTES);
            for word in self.bits {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out
        }
    }

    // Oracle: exact set membership (BTreeSet) for zero false negatives, and the
    // 1% target Bloom sizing bound (asserting observed FP <= 3% across all tested n,
    // and 0% for n = 0).
    #[test]
    fn dynamic_bloom_zero_fn_and_fp_rate_across_scales() {
        const NEGATIVE_PROBES: usize = 20_000;
        let scales = [0usize, 1, 50, 500, 1_000, 10_000];
        let mut rng = 0x5eed_cafe_u64;

        for n in scales {
            let mut inserted = BTreeSet::new();
            let mut inserted_vec = Vec::with_capacity(n);
            while inserted.len() < n {
                let s = format!("subj-{:016x}", next_u64(&mut rng));
                if inserted.insert(s.clone()) {
                    inserted_vec.push(s);
                }
            }

            let bloom = SubjectBloom::from_subjects(inserted_vec.iter().map(String::as_str));
            assert!(bloom.word_len() >= MIN_BLOOM_WORDS);
            assert!(bloom.word_len() <= MAX_BLOOM_WORDS);
            assert!(bloom.hash_count() >= MIN_BLOOM_HASHES);
            assert!(bloom.hash_count() <= MAX_BLOOM_HASHES);
            assert_eq!(bloom.is_empty(), n == 0);

            for subject in &inserted_vec {
                assert!(
                    bloom.may_contain(subject),
                    "n={n}: false negative for inserted subject {subject}"
                );
            }

            let mut false_positives = 0usize;
            let mut checked = 0usize;
            while checked < NEGATIVE_PROBES {
                let probe = format!("miss-{:016x}", next_u64(&mut rng));
                if inserted.contains(&probe) {
                    continue;
                }
                if bloom.may_contain(&probe) {
                    false_positives += 1;
                }
                checked += 1;
            }
            #[allow(clippy::cast_precision_loss)]
            let fp_rate = (false_positives as f64) / (NEGATIVE_PROBES as f64);
            println!(
                "SubjectBloom n={n:>5}: words={:>4} ({:>6} bits), k={:>2}, fp={false_positives}/{NEGATIVE_PROBES} ({:.3}%)",
                bloom.word_len(),
                bloom.bit_len(),
                bloom.hash_count(),
                fp_rate * 100.0
            );
            if n == 0 {
                assert_eq!(false_positives, 0, "empty bloom must reject all probes");
            } else {
                assert!(
                    fp_rate <= 0.03,
                    "n={n}: observed FP rate {:.3}% exceeded 3.0% ceiling",
                    fp_rate * 100.0
                );
            }
        }
    }

    // Oracle: exact set membership (BTreeSet) and 3% FP ceiling on the end-to-end
    // `plan()` pipeline for a single segment carrying 10,000 distinct subjects.
    #[test]
    fn plan_end_to_end_10k_distinct_subjects_preserves_pruning() {
        const N: usize = 10_000;
        const NEGATIVE_PROBES: usize = 10_000;
        let events: Vec<ColdEvent> = (0..N)
            .map(|i| ColdEvent {
                tenant: "t".to_string(),
                graph: "g".to_string(),
                predicate: "edge".to_string(),
                subject: format!("entity-{i:06}"),
                seq: 1,
                encoded_bytes: 1024,
                hash: [u8::try_from(i % 251).unwrap_or(0); 32],
            })
            .collect();
        let planned = plan(&events, &config());
        assert_eq!(planned.segments.len(), 1);
        let bloom = &planned.segments[0].subjects;
        assert_eq!(bloom.word_len(), 1_498);
        assert_eq!(bloom.hash_count(), 7);

        for ev in &events {
            assert!(
                bloom.may_contain(&ev.subject),
                "false negative in planned segment for {}",
                ev.subject
            );
        }

        let mut false_positives = 0usize;
        for i in 0..NEGATIVE_PROBES {
            if bloom.may_contain(&format!("absent-{i:06}")) {
                false_positives += 1;
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let fp_rate = (false_positives as f64) / (NEGATIVE_PROBES as f64);
        assert!(
            fp_rate <= 0.03,
            "planned 10k segment FP rate {:.3}% exceeded 3.0%",
            fp_rate * 100.0
        );
    }

    // Oracle: closed-form Bloom sizing formula `m = ceil(-n * ln(p) / (ln 2)^2)`
    // rounded up to 64-bit words and `k = clamp(round((m/n) * ln 2), 1, 16)`.
    #[test]
    fn sizing_formula_and_bounds_clamping() {
        let empty = SubjectBloom::with_expected_items(0);
        assert_eq!(empty.word_len(), MIN_BLOOM_WORDS);
        assert_eq!(empty.bit_len(), MIN_BLOOM_WORDS * 64);
        assert_eq!(empty.hash_count(), LEGACY_BLOOM_HASHES);
        assert!(empty.is_empty());

        let one = SubjectBloom::with_expected_items(1);
        assert_eq!(one.word_len(), MIN_BLOOM_WORDS);
        assert_eq!(one.hash_count(), MAX_BLOOM_HASHES);

        let fifty = SubjectBloom::with_expected_items(50);
        assert_eq!(fifty.word_len(), MIN_BLOOM_WORDS);
        assert_eq!(fifty.hash_count(), 14);

        let ten_k = SubjectBloom::with_expected_items(10_000);
        assert_eq!(ten_k.word_len(), 1_498);
        assert_eq!(ten_k.hash_count(), 7);

        let hundred_k = SubjectBloom::with_expected_items(100_000);
        assert_eq!(hundred_k.word_len(), 14_977);
        assert_eq!(hundred_k.hash_count(), 7);

        // Extreme counts clamp cleanly without overflow or unbounded allocation.
        let huge = SubjectBloom::size_for(100_000_000, DEFAULT_BLOOM_FP_RATE);
        assert_eq!(huge, (MAX_BLOOM_WORDS, MIN_BLOOM_HASHES));
        let max_usize = SubjectBloom::size_for(usize::MAX, DEFAULT_BLOOM_FP_RATE);
        assert_eq!(max_usize, (MAX_BLOOM_WORDS, MIN_BLOOM_HASHES));

        // Invalid FP rates fall back to DEFAULT_BLOOM_FP_RATE.
        let expected = SubjectBloom::size_for(10_000, DEFAULT_BLOOM_FP_RATE);
        for bad_fp in [
            0.0,
            -0.5,
            1.0,
            2.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(SubjectBloom::size_for(10_000, bad_fp), expected);
        }
    }

    // Oracle: byte-for-byte encoding round-trip equality and preserved membership
    // answers for dynamic v2 filters.
    #[test]
    fn v2_serialization_round_trip() {
        let mut bloom = SubjectBloom::with_expected_items(1_000);
        for i in 0..1_000 {
            bloom.insert(&format!("v2-subj-{i}"));
        }
        let encoded = bloom.encode();
        assert_eq!(encoded.len(), BLOOM_V2_HEADER_LEN + bloom.word_len() * 8);
        assert_eq!(&encoded[0..4], &BLOOM_V2_MAGIC);
        assert_eq!(encoded[4], BLOOM_V2_VERSION);

        let decoded = SubjectBloom::decode(&encoded).expect("valid v2 encoding must decode");
        assert_eq!(decoded, bloom);
        assert_eq!(decoded.encode(), encoded);
        for i in 0..1_000 {
            assert!(decoded.may_contain(&format!("v2-subj-{i}")));
        }

        // Empty v2 filter also round-trips cleanly.
        let empty = SubjectBloom::new();
        let empty_bytes = empty.encode();
        assert_eq!(empty_bytes.len(), BLOOM_V2_HEADER_LEN + MIN_BLOOM_WORDS * 8);
        let decoded_empty = SubjectBloom::decode(&empty_bytes).expect("empty v2 must decode");
        assert_eq!(decoded_empty, empty);
        assert!(decoded_empty.is_empty());
    }

    // Oracle: `LegacyBloomOracle` (exact original 1024-bit, 3-probe u16 implementation).
    #[test]
    fn legacy_v1_decoding_preserves_exact_compatibility() {
        let mut legacy = LegacyBloomOracle::new();
        for i in 0..50 {
            legacy.insert(&format!("legacy-{i}"));
        }
        let raw = legacy.encode();
        assert_eq!(raw.len(), LEGACY_BLOOM_BYTES);

        let decoded = SubjectBloom::decode(&raw).expect("legacy 128-byte filter must decode");
        assert_eq!(decoded.word_len(), LEGACY_BLOOM_WORDS);
        assert_eq!(decoded.bit_len(), LEGACY_BLOOM_WORDS * 64);
        assert_eq!(decoded.hash_count(), LEGACY_BLOOM_HASHES);
        assert_eq!(decoded.encode(), raw, "legacy re-encode must be byte-exact");

        for i in 0..50 {
            let s = format!("legacy-{i}");
            assert!(decoded.may_contain(&s), "legacy false negative for {s}");
            assert_eq!(decoded.may_contain(&s), legacy.may_contain(&s));
        }
        for i in 0..500 {
            let s = format!("probe-other-{i}");
            assert_eq!(
                decoded.may_contain(&s),
                legacy.may_contain(&s),
                "legacy membership diverged from oracle for {s}"
            );
        }
    }

    // Oracle: wire-format specification rejecting invalid magic, version, flags,
    // hash_count, word_count (including oversized values before allocation), and
    // payload length mismatches.
    #[test]
    fn decode_rejects_malformed_and_oversized_inputs() {
        // Short / invalid lengths.
        for bad_len in [0usize, 1, 11, 12, 127, 129, 139] {
            let buf = vec![0u8; bad_len];
            assert_eq!(
                SubjectBloom::decode(&buf),
                Err(SubjectBloomDecodeError::InvalidFormat { len: bad_len })
            );
        }

        // Wrong magic at valid length.
        let mut bad_magic = SubjectBloom::new().encode();
        bad_magic[0..4].copy_from_slice(b"SBF1");
        assert_eq!(
            SubjectBloom::decode(&bad_magic),
            Err(SubjectBloomDecodeError::InvalidFormat {
                len: bad_magic.len()
            })
        );

        // Unsupported version.
        for bad_version in [0u8, 1, 3, 255] {
            let mut buf = SubjectBloom::new().encode();
            buf[4] = bad_version;
            assert_eq!(
                SubjectBloom::decode(&buf),
                Err(SubjectBloomDecodeError::UnsupportedVersion {
                    version: bad_version
                })
            );
        }

        // Out-of-bounds hash count.
        for bad_k in [0u8, MAX_BLOOM_HASHES + 1, 255] {
            let mut buf = SubjectBloom::new().encode();
            buf[5] = bad_k;
            assert_eq!(
                SubjectBloom::decode(&buf),
                Err(SubjectBloomDecodeError::InvalidHashCount {
                    hash_count: bad_k,
                    min: MIN_BLOOM_HASHES,
                    max: MAX_BLOOM_HASHES,
                })
            );
        }

        // Non-zero reserved flags.
        let mut bad_flags = SubjectBloom::new().encode();
        bad_flags[6..8].copy_from_slice(&0x0001u16.to_le_bytes());
        assert_eq!(
            SubjectBloom::decode(&bad_flags),
            Err(SubjectBloomDecodeError::InvalidFlags { flags: 1 })
        );

        // Out-of-bounds word counts (must reject before allocating).
        for bad_words in [
            0u32,
            u32::try_from(MIN_BLOOM_WORDS - 1).unwrap(),
            u32::try_from(MAX_BLOOM_WORDS + 1).unwrap(),
            u32::MAX,
        ] {
            let mut buf = SubjectBloom::new().encode();
            buf[8..12].copy_from_slice(&bad_words.to_le_bytes());
            assert_eq!(
                SubjectBloom::decode(&buf),
                Err(SubjectBloomDecodeError::WordCountOutOfBounds {
                    word_count: usize::try_from(bad_words).unwrap(),
                    min: MIN_BLOOM_WORDS,
                    max: MAX_BLOOM_WORDS,
                })
            );
        }

        // Payload length mismatch (truncated and trailing byte).
        let valid = SubjectBloom::new().encode();
        let truncated = &valid[..valid.len() - 1];
        assert_eq!(
            SubjectBloom::decode(truncated),
            Err(SubjectBloomDecodeError::LengthMismatch {
                expected: valid.len(),
                actual: truncated.len(),
            })
        );
        let mut trailing = valid.clone();
        trailing.push(0);
        assert_eq!(
            SubjectBloom::decode(&trailing),
            Err(SubjectBloomDecodeError::LengthMismatch {
                expected: valid.len(),
                actual: trailing.len(),
            })
        );
    }

    // Property-based oracle: BTreeSet membership (0 false negatives), bitwise-OR
    // commutativity (insertion-order invariance), v2 encode/decode identity, and
    // sizing bounds invariants over arbitrary subject sets.
    proptest::proptest! {
        #[test]
        fn prop_bloom_invariants_and_round_trip(
            subjects in proptest::collection::vec(".*", 0..300),
            probes in proptest::collection::vec(".*", 0..50),
        ) {
            let unique: BTreeSet<&str> = subjects.iter().map(String::as_str).collect();
            let forward = SubjectBloom::from_subjects(unique.iter().copied());
            let reverse = SubjectBloom::from_subjects(unique.iter().rev().copied());

            // Invariants: bounded dimensions and order invariance.
            proptest::prop_assert!(forward.word_len() >= MIN_BLOOM_WORDS);
            proptest::prop_assert!(forward.word_len() <= MAX_BLOOM_WORDS);
            proptest::prop_assert!(forward.hash_count() >= MIN_BLOOM_HASHES);
            proptest::prop_assert!(forward.hash_count() <= MAX_BLOOM_HASHES);
            proptest::prop_assert_eq!(forward.is_empty(), unique.is_empty());
            proptest::prop_assert_eq!(&forward, &reverse);

            // Round-trip identity.
            let encoded = forward.encode();
            let decoded = SubjectBloom::decode(&encoded)
                .map_err(|err| proptest::test_runner::TestCaseError::fail(err.to_string()))?;
            proptest::prop_assert_eq!(&decoded, &forward);

            // Zero false negatives against exact set oracle.
            for subject in &unique {
                proptest::prop_assert!(forward.may_contain(subject));
                proptest::prop_assert!(decoded.may_contain(subject));
            }
            for probe in &probes {
                proptest::prop_assert_eq!(decoded.may_contain(probe), forward.may_contain(probe));
            }
        }
    }
}
