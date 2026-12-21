//! The shared load & workload generator core (#5891, step 1 of the
//! record's implementation order; step packet #8307).
//!
//! One generator for the honest benchmark workloads and the
//! adversarial DoS profiles, per the design record
//! (`doc/2026-11-08T11-27-00Z_design_shared_workload_generator/`):
//!
//! - **Workloads are data, profiles are parameters.** A [`Workload`]
//!   is a named [`MixTable`] over the operation families; a
//!   [`Profile`] parameterizes pacing and misbehaviour. The same
//!   workload definition runs as a benchmark and as the honest phase
//!   of a DoS scenario; only the profile changes.
//! - **Determinism before realism.** Every run is driven by a
//!   recorded seed; mixes are fixed counts per 1,000 ops, never
//!   time-sampled; payload corpora are generated from the seed,
//!   never fetched. A run is replayable from its header (seed +
//!   workload + profile + scale + surface) or it is a debugging
//!   session, not a measurement.
//! - **Surfaces behind one trait.** [`Target`] is the surface
//!   contract of record §2 (`InProcess` / `WebSocket` / `Iroh`).
//!   Step 1 ships the scheduler and the `InProcess` surface (the
//!   `world_bench` pattern: direct calls on the core types, provided
//!   by the bench). `WebSocket` and `Iroh` are steps 3 and 5.
//! - **The generator asserts nothing.** It reports counts, errors
//!   and latencies; verdicts belong to the consumers (#5894
//!   baselines, #5892 scenarios). The measurement header/summary
//!   writer of record §4 is [`report_lines`] (step 2): one header
//!   line carrying the #5894 harness fields, one summary line per
//!   operation family, and one run-level line.
//! - **Adversarial profiles are generator data too** (step 4). The
//!   `garbage` and `churn` modifiers are seeded streams
//!   ([`GarbageStream`], [`ChurnStream`]) over an
//!   [`OpenLoopSchedule`]; the surface renders each
//!   input in its own framing and reports [`OfferedLoadCounts`]. The
//!   record §5 assertion vocabulary has [`healthy_within`] and
//!   [`no_wedge`], which return a verdict for the scenario to assert
//!   on.
//!
//! This module is `std`-only on purpose: integration tests reach it
//! through `mod common;`, benches through a `#[path]` include, and
//! neither context may grow a dependency for it.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::time::Duration;

/// The generator version. A change to a unit, a metric definition,
/// or a workload's mix table is a version event under #5894's
/// baseline versioning: numbers across the event are incomparable.
pub const GENERATOR_VERSION: u64 = 1;

/// SplitMix64: a small deterministic PRNG, seeded per run. Chosen
/// because it is fully specified here — the same seed produces the
/// same stream on every machine, which the determinism invariant
/// (record decision 4) requires of the corpus and the scheduler.
#[derive(Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn fill_bytes(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
    }
}

/// One operation family a workload's mix is stated over (record §1,
/// §2). `JournalCompact` extends the journal family for the existing
/// `checkpoint_compaction` workload, whose measured operation is a
/// compaction, not an append or a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpKind {
    Identity,
    CapabilityCheck,
    JournalAppend,
    JournalRead,
    JournalCompact,
    WorldSync,
    BlobPut,
    BlobGet,
}

impl OpKind {
    pub const ALL: [OpKind; 8] = [
        OpKind::Identity,
        OpKind::CapabilityCheck,
        OpKind::JournalAppend,
        OpKind::JournalRead,
        OpKind::JournalCompact,
        OpKind::WorldSync,
        OpKind::BlobPut,
        OpKind::BlobGet,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OpKind::Identity => "identity",
            OpKind::CapabilityCheck => "capability_check",
            OpKind::JournalAppend => "journal_append",
            OpKind::JournalRead => "journal_read",
            OpKind::JournalCompact => "journal_compact",
            OpKind::WorldSync => "world_sync",
            OpKind::BlobPut => "blob_put",
            OpKind::BlobGet => "blob_get",
        }
    }
}

/// Why a mix table cannot be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixError {
    /// Counts must sum to exactly 1,000 (the mix is counts per 1,000 ops).
    TotalNotThousand(u32),
    /// The same family appears twice; state its total once.
    DuplicateKind(OpKind),
}

impl fmt::Display for MixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MixError::TotalNotThousand(total) => {
                write!(f, "mix counts sum to {total}, not 1000")
            }
            MixError::DuplicateKind(kind) => {
                write!(f, "mix states {} twice", kind.name())
            }
        }
    }
}

impl std::error::Error for MixError {}

/// A workload's operation mix: counts per 1,000 ops per family
/// (record §1). The op stream of a run is a pure function of the
/// mix: op `i` is decided by `i % 1000` walking the table in
/// declaration order, so the same mix always produces the same
/// stream, with no sampling and no seed dependence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixTable {
    entries: Vec<(OpKind, u32)>,
}

impl MixTable {
    /// # Errors
    ///
    /// Fails unless the counts sum to exactly 1,000 with no family
    /// stated twice.
    pub fn new(entries: &[(OpKind, u32)]) -> Result<Self, MixError> {
        let mut total = 0u32;
        let mut seen: Vec<OpKind> = Vec::new();
        for &(kind, count) in entries {
            if seen.contains(&kind) {
                return Err(MixError::DuplicateKind(kind));
            }
            seen.push(kind);
            total = total.saturating_add(count);
        }
        if total != 1_000 {
            return Err(MixError::TotalNotThousand(total));
        }
        Ok(Self {
            entries: entries.to_vec(),
        })
    }

    /// A mix that is only this family (the existing `world_bench`
    /// workloads are each a single family, stated honestly).
    pub fn single(kind: OpKind) -> Self {
        Self {
            entries: vec![(kind, 1_000)],
        }
    }

    /// The operation at stream position `index`. Pure: the same
    /// index always yields the same operation.
    pub fn op_at(&self, index: u64) -> OpKind {
        let mut at = index % 1_000;
        for &(kind, count) in &self.entries {
            if at < u64::from(count) {
                return kind;
            }
            at -= u64::from(count);
        }
        // The table sums to 1,000, so some entry always claims the
        // position; the last entry is the unreachable fallback.
        self.entries[self.entries.len() - 1].0
    }

    /// The declared count per 1,000 ops for a family (0 if absent).
    pub fn count(&self, kind: OpKind) -> u32 {
        self.entries
            .iter()
            .find(|&&(k, _)| k == kind)
            .map_or(0, |&(_, c)| c)
    }
}

/// One action of the #5894 standard workloads: the rows of the
/// standard server baseline record's §2 workload table
/// (`doc/2026-11-08T09-55-28Z_design_standard_server_baseline/`).
/// An action is finer than an [`OpKind`] family: W1's five identity
/// actions all report under [`OpKind::Identity`], so the per-family
/// summary stays the record §4 shape while a surface still knows
/// exactly which action to perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    // W1 identity operations.
    IdentityCreate,
    ResolveByPetname,
    ResolveByKey,
    SignVerify,
    RotateKey,
    // W2 capability checks.
    CapabilityGrant,
    AllowedCheck,
    DeniedCheck,
    DelegatedCheck,
    // W3 journal append/read, over the 2,000-entry fixture journal.
    JournalAppend,
    JournalFullRead,
    JournalTailRead,
    JournalCompact,
    // W4 world sync.
    WorldJoin,
    /// Replays the scale's [`Scale::catch_up_replay_events`].
    CatchUpReplay,
    /// Fans one input out to the scale's connected clients.
    LiveFanOut,
    // W5 blob transfer.
    BlobPutSmall,
    BlobPutMedium,
    BlobPutLarge,
    BlobGetSmall,
    BlobGetMedium,
    BlobGetLarge,
    /// Fetches a seeded blob from a peer; sizes round-robin over the
    /// three W5 sizes (see [`ActionMix::blob_bytes_at`]).
    BlobPeerFetch,
}

/// W5's small blob size, 4 KiB.
pub const BLOB_SMALL_BYTES: usize = 4 * 1024;
/// W5's medium blob size, 1 MiB.
pub const BLOB_MEDIUM_BYTES: usize = 1024 * 1024;
/// W5's large blob size, 64 MiB.
pub const BLOB_LARGE_BYTES: usize = 64 * 1024 * 1024;
/// The W5 sizes in the order peer fetches cycle through them.
pub const BLOB_SIZES: [usize; 3] = [BLOB_SMALL_BYTES, BLOB_MEDIUM_BYTES, BLOB_LARGE_BYTES];

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Action::IdentityCreate => "identity_create",
            Action::ResolveByPetname => "resolve_by_petname",
            Action::ResolveByKey => "resolve_by_key",
            Action::SignVerify => "sign_verify",
            Action::RotateKey => "rotate_key",
            Action::CapabilityGrant => "capability_grant",
            Action::AllowedCheck => "allowed_check",
            Action::DeniedCheck => "denied_check",
            Action::DelegatedCheck => "delegated_check",
            Action::JournalAppend => "journal_append",
            Action::JournalFullRead => "journal_full_read",
            Action::JournalTailRead => "journal_tail_read",
            Action::JournalCompact => "journal_compact",
            Action::WorldJoin => "world_join",
            Action::CatchUpReplay => "catch_up_replay",
            Action::LiveFanOut => "live_fan_out",
            Action::BlobPutSmall => "blob_put_4k",
            Action::BlobPutMedium => "blob_put_1m",
            Action::BlobPutLarge => "blob_put_64m",
            Action::BlobGetSmall => "blob_get_4k",
            Action::BlobGetMedium => "blob_get_1m",
            Action::BlobGetLarge => "blob_get_64m",
            Action::BlobPeerFetch => "blob_peer_fetch",
        }
    }

    /// The summary family this action reports under.
    pub fn family(self) -> OpKind {
        match self {
            Action::IdentityCreate
            | Action::ResolveByPetname
            | Action::ResolveByKey
            | Action::SignVerify
            | Action::RotateKey => OpKind::Identity,
            Action::CapabilityGrant
            | Action::AllowedCheck
            | Action::DeniedCheck
            | Action::DelegatedCheck => OpKind::CapabilityCheck,
            Action::JournalAppend => OpKind::JournalAppend,
            Action::JournalFullRead | Action::JournalTailRead => OpKind::JournalRead,
            Action::JournalCompact => OpKind::JournalCompact,
            Action::WorldJoin | Action::CatchUpReplay | Action::LiveFanOut => OpKind::WorldSync,
            Action::BlobPutSmall | Action::BlobPutMedium | Action::BlobPutLarge => OpKind::BlobPut,
            Action::BlobGetSmall
            | Action::BlobGetMedium
            | Action::BlobGetLarge
            | Action::BlobPeerFetch => OpKind::BlobGet,
        }
    }

    /// The fixed blob size of a W5 put or local get. `None` for
    /// actions that carry no blob, and for a peer fetch, whose size
    /// depends on its position ([`ActionMix::blob_bytes_at`]).
    pub fn fixed_blob_bytes(self) -> Option<usize> {
        match self {
            Action::BlobPutSmall | Action::BlobGetSmall => Some(BLOB_SMALL_BYTES),
            Action::BlobPutMedium | Action::BlobGetMedium => Some(BLOB_MEDIUM_BYTES),
            Action::BlobPutLarge | Action::BlobGetLarge => Some(BLOB_LARGE_BYTES),
            _ => None,
        }
    }
}

/// Why an action mix cannot be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionMixError {
    /// Counts must sum to exactly 1,000.
    TotalNotThousand(u32),
    /// The same action appears twice; state its total once.
    DuplicateAction(Action),
    /// A family's actions are not adjacent, so the family stream
    /// ([`ActionMix::family_mix`]) could not agree with the action
    /// stream position by position.
    SplitFamily(OpKind),
}

impl fmt::Display for ActionMixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionMixError::TotalNotThousand(total) => {
                write!(f, "action counts sum to {total}, not 1000")
            }
            ActionMixError::DuplicateAction(action) => {
                write!(f, "mix states {} twice", action.name())
            }
            ActionMixError::SplitFamily(kind) => {
                write!(f, "the {} actions are not adjacent", kind.name())
            }
        }
    }
}

impl std::error::Error for ActionMixError {}

/// The operation selector for a standard workload: exact action
/// counts per 1,000 measured operations, in the same pure,
/// index-driven shape as [`MixTable`]. Position `i` is decided by
/// `i % 1000` walking the table in declaration order, so the stream
/// is periodic and needs no seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionMix {
    entries: Vec<(Action, u32)>,
}

impl ActionMix {
    /// # Errors
    ///
    /// Fails unless the counts sum to exactly 1,000, no action is
    /// stated twice, and each family's actions are adjacent.
    pub fn new(entries: &[(Action, u32)]) -> Result<Self, ActionMixError> {
        let mut total = 0u32;
        let mut seen: Vec<Action> = Vec::new();
        let mut closed: Vec<OpKind> = Vec::new();
        let mut current: Option<OpKind> = None;
        for &(action, count) in entries {
            if seen.contains(&action) {
                return Err(ActionMixError::DuplicateAction(action));
            }
            seen.push(action);
            let family = action.family();
            if current != Some(family) {
                if closed.contains(&family) {
                    return Err(ActionMixError::SplitFamily(family));
                }
                if let Some(previous) = current {
                    closed.push(previous);
                }
                current = Some(family);
            }
            total = total.saturating_add(count);
        }
        if total != 1_000 {
            return Err(ActionMixError::TotalNotThousand(total));
        }
        Ok(Self {
            entries: entries.to_vec(),
        })
    }

    /// The action at stream position `index`. Pure: the same index
    /// always yields the same action.
    pub fn action_at(&self, index: u64) -> Action {
        self.locate(index).0
    }

    /// The declared count per 1,000 ops for an action (0 if absent).
    pub fn count(&self, action: Action) -> u32 {
        self.entries
            .iter()
            .find(|&&(a, _)| a == action)
            .map_or(0, |&(_, c)| c)
    }

    /// The per-family mix this selector reports under. Its
    /// [`MixTable::op_at`] equals `action_at(i).family()` at every
    /// position, so a run over the family table and a surface acting
    /// on the action stream agree on every operation.
    pub fn family_mix(&self) -> MixTable {
        let mut families: Vec<(OpKind, u32)> = Vec::new();
        for &(action, count) in &self.entries {
            match families.last_mut() {
                Some((kind, total)) if *kind == action.family() => *total += count,
                _ => families.push((action.family(), count)),
            }
        }
        MixTable { entries: families }
    }

    /// The blob size of the operation at `index`, if it moves one.
    /// Puts and local gets have their action's fixed size. Peer
    /// fetches cycle through [`BLOB_SIZES`] by their position within
    /// the period, so 20 fetches per 1,000 split 7 small, 7 medium
    /// and 6 large.
    pub fn blob_bytes_at(&self, index: u64) -> Option<usize> {
        let (action, offset) = self.locate(index);
        match action {
            Action::BlobPeerFetch => {
                let slot = usize::try_from(offset % 3).unwrap_or(0);
                Some(BLOB_SIZES[slot])
            }
            other => other.fixed_blob_bytes(),
        }
    }

    /// The action at `index` and its offset within that action's
    /// block of the period.
    fn locate(&self, index: u64) -> (Action, u64) {
        let mut at = index % 1_000;
        for &(action, count) in &self.entries {
            if at < u64::from(count) {
                return (action, at);
            }
            at -= u64::from(count);
        }
        // The table sums to 1,000, so some entry always claims the
        // position; the last entry is the unreachable fallback.
        let (action, count) = self.entries[self.entries.len() - 1];
        (action, u64::from(count.saturating_sub(1)))
    }
}

/// The five standard workloads of the #5894 baseline record §2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StandardWorkload {
    W1,
    W2,
    W3,
    W4,
    W5,
}

impl StandardWorkload {
    pub const ALL: [StandardWorkload; 5] = [
        StandardWorkload::W1,
        StandardWorkload::W2,
        StandardWorkload::W3,
        StandardWorkload::W4,
        StandardWorkload::W5,
    ];

    /// The workload's name as run headers record it.
    pub fn name(self) -> &'static str {
        match self {
            StandardWorkload::W1 => "w1_identity",
            StandardWorkload::W2 => "w2_capability",
            StandardWorkload::W3 => "w3_journal",
            StandardWorkload::W4 => "w4_world_sync",
            StandardWorkload::W5 => "w5_blob_transfer",
        }
    }

    /// The record's action counts per 1,000 measured operations,
    /// verbatim. Changing one is a MAJOR baseline version event
    /// under #5894 and a [`GENERATOR_VERSION`] event here.
    pub fn entries(self) -> &'static [(Action, u32)] {
        match self {
            StandardWorkload::W1 => &[
                (Action::IdentityCreate, 50),
                (Action::ResolveByPetname, 250),
                (Action::ResolveByKey, 250),
                (Action::SignVerify, 400),
                (Action::RotateKey, 50),
            ],
            StandardWorkload::W2 => &[
                (Action::CapabilityGrant, 100),
                (Action::AllowedCheck, 500),
                (Action::DeniedCheck, 300),
                (Action::DelegatedCheck, 100),
            ],
            StandardWorkload::W3 => &[
                (Action::JournalAppend, 600),
                (Action::JournalFullRead, 100),
                (Action::JournalTailRead, 250),
                (Action::JournalCompact, 50),
            ],
            StandardWorkload::W4 => &[
                (Action::WorldJoin, 100),
                (Action::CatchUpReplay, 100),
                (Action::LiveFanOut, 800),
            ],
            // Puts first, then local gets and peer fetches, so each
            // family is one adjacent block.
            StandardWorkload::W5 => &[
                (Action::BlobPutSmall, 400),
                (Action::BlobPutMedium, 80),
                (Action::BlobPutLarge, 10),
                (Action::BlobGetSmall, 400),
                (Action::BlobGetMedium, 80),
                (Action::BlobGetLarge, 10),
                (Action::BlobPeerFetch, 20),
            ],
        }
    }

    /// The workload's operation selector. The tables in
    /// [`Self::entries`] are fixed, and the tests check that each one
    /// passes [`ActionMix::new`], so this skips the check.
    pub fn mix(self) -> ActionMix {
        ActionMix {
            entries: self.entries().to_vec(),
        }
    }
}

/// The seeded payload corpus (record decision 4): payloads are
/// generated from the run's seed, never fetched, so a run's traffic
/// is a pure function of (seed, actor, op index).
#[derive(Clone, Copy, Debug)]
pub struct Corpus {
    seed: u64,
}

impl Corpus {
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }

    /// The payload bytes for one operation. Same (seed, actor,
    /// index, len) in, same bytes out, on every machine.
    pub fn payload(&self, actor: u32, index: u64, len: usize) -> Vec<u8> {
        let mut rng = SplitMix64::new(
            self.seed ^ (u64::from(actor) << 32) ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        let mut out = vec![0u8; len];
        rng.fill_bytes(&mut out);
        out
    }

    /// A printable payload of exactly `len` bytes, for surfaces
    /// whose payloads are text (chat bodies, journal lines).
    pub fn text(&self, actor: u32, index: u64, len: usize) -> String {
        const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789 ";
        let bytes = self.payload(actor, index, len);
        bytes
            .iter()
            .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
            .collect()
    }
}

/// One virtual actor of a run. Its identity material is derived
/// from the run seed (record §1: "signing keys derived from the
/// seed"): the bytes are deterministic per (seed, index); a surface
/// turns them into its real key type at connect time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub index: u32,
    pub key: [u8; 32],
}

impl Actor {
    pub fn derive(seed: u64, index: u32) -> Self {
        let mut rng = SplitMix64::new(seed ^ 0xAC70_0000_0000_0001 ^ u64::from(index));
        let mut key = [0u8; 32];
        rng.fill_bytes(&mut key);
        Self { index, key }
    }
}

/// How a run's operations are issued (record §1). The modes are
/// never compared: the mode is part of the profile and the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pacing {
    /// Actors issue the next op when the previous completes — the
    /// benchmark mode, measuring service capacity.
    ClosedLoop,
    /// Ops issued at a target rate regardless of completions — the
    /// DoS mode, measuring overload behaviour.
    OpenLoop,
}

impl Pacing {
    pub fn name(self) -> &'static str {
        match self {
            Pacing::ClosedLoop => "closed_loop",
            Pacing::OpenLoop => "open_loop",
        }
    }
}

/// A named misbehaviour parameterization (record §3). Adversarial
/// profiles are modifiers on an honest profile, not workloads of
/// their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    None,
    Churn,
    Slowloris,
    Amplify,
    Bomb,
    Garbage,
    Exhaust,
}

impl Modifier {
    pub fn name(self) -> &'static str {
        match self {
            Modifier::None => "none",
            Modifier::Churn => "churn",
            Modifier::Slowloris => "slowloris",
            Modifier::Amplify => "amplify",
            Modifier::Bomb => "bomb",
            Modifier::Garbage => "garbage",
            Modifier::Exhaust => "exhaust",
        }
    }
}

/// A profile: the parameterization of a workload (record §3) —
/// pacing, and for adversarial profiles the modifier and the target
/// rate. Honest profiles are closed-loop with no modifier; the
/// scales of #5894 (S0/S1/S2) arrive as the run's scale field, not
/// as separate profiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub pacing: Pacing,
    pub modifier: Modifier,
    /// The open-loop target rate (ops/sec across the run). Honest
    /// (closed-loop) profiles carry none.
    pub target_rate_per_sec: Option<f64>,
}

impl Profile {
    pub fn honest(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            pacing: Pacing::ClosedLoop,
            modifier: Modifier::None,
            target_rate_per_sec: None,
        }
    }

    pub fn adversarial(
        name: impl Into<String>,
        modifier: Modifier,
        target_rate_per_sec: f64,
    ) -> Self {
        Self {
            name: name.into(),
            pacing: Pacing::OpenLoop,
            modifier,
            target_rate_per_sec: Some(target_rate_per_sec),
        }
    }
}

/// The `garbage` modifier's invalid inputs (record §3: "malformed
/// frames, wrong-version handshakes, truncated messages"; #5892
/// scenario row 2, "truncated/invalid encodings" and the
/// `M_bytes + 1` case). The generator picks the case; the surface
/// renders it in its own framing, so one schedule drives every
/// surface. Wrong-version handshakes are a connect-time case and
/// arrive with the churn modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GarbageCase {
    /// A valid frame cut short.
    Truncated,
    /// Bytes that do not parse as the surface's encoding at all.
    NotEncoded,
    /// Well-formed encoding naming an operation the protocol lacks.
    UnknownOperation,
    /// A valid frame padded to one byte over the surface's cap.
    AboveCap,
}

impl GarbageCase {
    pub const ALL: [Self; 4] = [
        Self::Truncated,
        Self::NotEncoded,
        Self::UnknownOperation,
        Self::AboveCap,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Truncated => "truncated",
            Self::NotEncoded => "not_encoded",
            Self::UnknownOperation => "unknown_operation",
            Self::AboveCap => "above_cap",
        }
    }
}

/// One offered input of a `garbage` stream. Valid inputs include
/// the two in-cap boundary sizes (#5892 row 2: `M_bytes - 1` and
/// `M_bytes` "follow normal semantics").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferedInput {
    /// A valid operation at its natural size.
    Valid,
    /// A valid operation padded to exactly this many bytes.
    ValidAtSize(usize),
    Invalid(GarbageCase),
}

impl OfferedInput {
    pub const fn is_valid(self) -> bool {
        !matches!(self, Self::Invalid(_))
    }
}

/// The deterministic input stream of the `garbage` modifier: a pure
/// function of (seed, offer index), like the corpus. Every
/// `invalid_every`-th offer is invalid (the catalogue's "1 in 10"),
/// its case drawn from the seed; two fixed slots per
/// `boundary_period` carry the in-cap boundary sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GarbageStream {
    pub seed: u64,
    pub invalid_every: u64,
    /// The surface's frame cap in bytes (`M_bytes`).
    pub cap: usize,
    /// Offers per boundary cycle: slot 0 is `cap - 1` bytes, the
    /// middle slot is exactly `cap`.
    pub boundary_period: u64,
}

impl GarbageStream {
    pub fn input_at(&self, index: u64) -> OfferedInput {
        if self.invalid_every > 0 && index % self.invalid_every == self.invalid_every - 1 {
            let draw = SplitMix64::new(
                self.seed ^ 0x6A4B_A6E0_0000_0000 ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            )
            .next_u64();
            let cases = GarbageCase::ALL;
            let pick = usize::try_from(draw % u64::try_from(cases.len()).unwrap_or(1)).unwrap_or(0);
            return OfferedInput::Invalid(cases[pick]);
        }
        if self.boundary_period > 1 {
            let slot = index % self.boundary_period;
            if slot == 0 {
                return OfferedInput::ValidAtSize(self.cap.saturating_sub(1));
            }
            if slot == self.boundary_period / 2 {
                return OfferedInput::ValidAtSize(self.cap);
            }
        }
        OfferedInput::Valid
    }
}

/// Pad a JSON text with trailing whitespace to exactly `len` bytes.
/// JSON allows trailing whitespace, so the padded frame keeps its
/// meaning: the size changes, the operation does not. Returns `None`
/// when the frame is already longer than `len`.
pub fn pad_json_to(frame: &str, len: usize) -> Option<String> {
    let pad = len.checked_sub(frame.len())?;
    let mut out = String::with_capacity(len);
    out.push_str(frame);
    out.extend(std::iter::repeat_n(' ', pad));
    Some(out)
}

/// The `churn` modifier's session lifecycles (record §3: "connection
/// open/close floods, short-lived sessions"; #5892 scenario row 1).
/// Each offered attempt opens a fresh connection and ends it one of
/// these ways; the surface maps them onto its own handshake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChurnCase {
    /// Complete the surface's join, then close cleanly.
    JoinThenClose,
    /// Open the transport, then close before joining.
    OpenThenClose,
    /// Complete the join, then drop the connection without a close.
    JoinThenDrop,
}

impl ChurnCase {
    pub const ALL: [Self; 3] = [Self::JoinThenClose, Self::OpenThenClose, Self::JoinThenDrop];

    pub const fn name(self) -> &'static str {
        match self {
            Self::JoinThenClose => "join_then_close",
            Self::OpenThenClose => "open_then_close",
            Self::JoinThenDrop => "join_then_drop",
        }
    }
}

/// The deterministic attempt stream of the `churn` modifier: a pure
/// function of (seed, attempt index), like the corpus and the garbage
/// stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChurnStream {
    pub seed: u64,
}

impl ChurnStream {
    pub fn case_at(self, index: u64) -> ChurnCase {
        let draw = SplitMix64::new(
            self.seed ^ 0xC4A2_0000_0000_0000 ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        )
        .next_u64();
        let cases = ChurnCase::ALL;
        let pick = usize::try_from(draw % u64::try_from(cases.len()).unwrap_or(1)).unwrap_or(0);
        cases[pick]
    }
}

/// An open-loop offered-load schedule (record §1; #5892: "submits at
/// the configured rate without slowing down in response to
/// rejects"). Offer `i` is due `i / rate` seconds after the phase
/// starts, whatever happened to offer `i - 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenLoopSchedule {
    pub rate_per_sec: f64,
    pub duration: Duration,
}

impl OpenLoopSchedule {
    /// Offers in the phase: every offer due strictly before its end.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn offers(&self) -> u64 {
        if self.rate_per_sec <= 0.0 {
            return 0;
        }
        // Offers are due at 0, 1/rate, …; one due exactly at the end
        // belongs to the next phase, hence the ceiling. The product is
        // a non-negative count bounded by the phase.
        (self.duration.as_secs_f64() * self.rate_per_sec).ceil() as u64
    }

    pub fn due_at(&self, index: u64) -> Duration {
        #[allow(clippy::cast_precision_loss)]
        let offset = index as f64 / self.rate_per_sec;
        Duration::from_secs_f64(offset)
    }
}

/// A linearly ramped open-loop schedule (#5892 scenario row 7,
/// legitimate surge: "ramp valid, representative operations from
/// `C_rate/2` to `C_rate` over 30 s"). The offered rate climbs from
/// `from_per_sec` at the start to `to_per_sec` at the end; offer `n`
/// is due when the ramp's cumulative offers reach `n`, whatever
/// happened to the offers before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RampSchedule {
    pub from_per_sec: f64,
    pub to_per_sec: f64,
    pub duration: Duration,
}

impl RampSchedule {
    /// The rate's slope, in offers per second per second.
    fn slope(&self) -> f64 {
        let secs = self.duration.as_secs_f64();
        if secs <= 0.0 {
            return 0.0;
        }
        (self.to_per_sec - self.from_per_sec) / secs
    }

    /// Offers in the phase: every offer due strictly before its end,
    /// the ramp's area rounded up as [`OpenLoopSchedule::offers`] does.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn offers(&self) -> u64 {
        if self.from_per_sec < 0.0 || self.to_per_sec < 0.0 {
            return 0;
        }
        let area = f64::midpoint(self.from_per_sec, self.to_per_sec) * self.duration.as_secs_f64();
        if area <= 0.0 {
            return 0;
        }
        area.ceil() as u64
    }

    /// When offer `index` is due: the root of
    /// `from·t + slope·t²/2 = index`, in the form that stays exact
    /// for a flat ramp (`slope` zero) and a ramp from zero.
    pub fn due_at(&self, index: u64) -> Duration {
        if index == 0 {
            return Duration::ZERO;
        }
        #[allow(clippy::cast_precision_loss)]
        let n = index as f64;
        let from = self.from_per_sec;
        let root = from.mul_add(from, 2.0 * self.slope() * n).max(0.0).sqrt();
        let denominator = from + root;
        if denominator <= 0.0 {
            // An idle ramp offers nothing; no offer is ever due.
            return self.duration;
        }
        Duration::from_secs_f64(2.0 * n / denominator)
    }

    /// The offered rate `at` into the phase, for reporting.
    pub fn rate_at(&self, at: Duration) -> f64 {
        let at = at.min(self.duration).as_secs_f64();
        self.slope().mul_add(at, self.from_per_sec)
    }
}

/// What an open-loop phase did with its offers (#5892: "records
/// offered/admitted/rejected/completed counts"), split so a scenario
/// can tell a correct refusal from a wrong answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfferedLoadCounts {
    pub offered: u64,
    /// Valid inputs answered normally.
    pub admitted: u64,
    /// Invalid inputs refused at the boundary, as expected.
    pub rejected: u64,
    /// Valid inputs refused, or invalid inputs answered as if valid.
    pub misjudged: u64,
    /// Offers with no answer before the drain deadline.
    pub unanswered: u64,
    /// Refusals per input case, by the case's recorded name.
    pub rejected_by_case: BTreeMap<&'static str, u64>,
}

impl OfferedLoadCounts {
    pub fn summary_line(&self) -> String {
        let mut line = format!(
            "loadgen-offered offered={} admitted={} rejected={} misjudged={} unanswered={}",
            self.offered, self.admitted, self.rejected, self.misjudged, self.unanswered,
        );
        for (case, count) in &self.rejected_by_case {
            let _ = write!(line, " rejected_{case}={count}");
        }
        line
    }
}

/// The record §5 `no_wedge` assertion: the server's queues drain to
/// empty and stay empty for a probe interval. `depth` samples the
/// queued work the surface can see; the result is how long the drain
/// took.
///
/// # Errors
///
/// A message naming the depth when the queues never drained within
/// `drain_within`, or refilled during the probe interval; a sampling
/// failure is passed through as its message.
pub fn no_wedge(
    drain_within: Duration,
    probe_interval: Duration,
    sample_gap: Duration,
    mut depth: impl FnMut() -> Result<u64, OpError>,
) -> Result<Duration, String> {
    let mut sample = || depth().map_err(|error| format!("sampling queue depth: {error:?}"));
    let start = std::time::Instant::now();
    let deadline = start + drain_within;
    let drained = loop {
        let queued = sample()?;
        // A sample counts at the moment it returned: an empty answer
        // that arrives after the window is a late drain, not a pass.
        let at = start.elapsed();
        if queued == 0 {
            if at > drain_within {
                return Err(format!(
                    "queues drained only after {at:?}, past {drain_within:?}"
                ));
            }
            break at;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return Err(format!("queues still held {queued} after {drain_within:?}"));
        }
        // Spend the rest of the window, not past it.
        std::thread::sleep(sample_gap.min(deadline - now));
    };
    let probe_end = std::time::Instant::now() + probe_interval;
    let probe_start = std::time::Instant::now();
    loop {
        let now = std::time::Instant::now();
        if now >= probe_end {
            return Ok(drained);
        }
        // Every probe sample falls inside the interval, the last at
        // its end.
        std::thread::sleep(sample_gap.min(probe_end - now));
        let queued = sample()?;
        if queued != 0 {
            return Err(format!(
                "queues refilled to {queued} {:?} into the probe interval",
                probe_start.elapsed()
            ));
        }
    }
}

/// The record §5 `state_bounded(<bytes>)` assertion: once the attack's
/// connections close, the server state the surface can measure has
/// grown by at most `bound` bytes over `baseline`, the same measure
/// taken before the attack. The result is the growth; state that
/// shrank counts as none.
///
/// # Errors
///
/// A message naming the growth, the bound and both measures when the
/// growth is over the bound.
pub fn state_bounded(baseline: u64, settled: u64, bound: u64) -> Result<u64, String> {
    let growth = settled.saturating_sub(baseline);
    if growth > bound {
        return Err(format!(
            "state grew {growth} bytes ({baseline} -> {settled}), over the {bound}-byte bound"
        ));
    }
    Ok(growth)
}

/// Completed honest operations over a measured window: the input to
/// record §5 `honest_throughput_at_least`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Throughput {
    pub ops: u64,
    pub window: Duration,
}

impl Throughput {
    /// Operations per second over the window; none for an empty window.
    pub fn per_sec(self) -> f64 {
        let secs = self.window.as_secs_f64();
        if secs > 0.0 {
            #[allow(clippy::cast_precision_loss)]
            let ops = self.ops as f64;
            ops / secs
        } else {
            0.0
        }
    }
}

/// The record §5 `honest_throughput_at_least(<fraction>)` assertion:
/// during the attack the honest co-tenant sustains at least `fraction`
/// of its solo rate. The result is the measured fraction.
///
/// # Errors
///
/// A message naming both rates when the solo run completed nothing
/// (no rate to compare against) or the attack-phase rate is under the
/// named fraction of it.
pub fn honest_throughput_at_least(
    solo: Throughput,
    under_attack: Throughput,
    fraction: f64,
) -> Result<f64, String> {
    let solo_rate = solo.per_sec();
    if solo_rate <= 0.0 {
        return Err(format!("the solo run completed nothing: {solo:?}"));
    }
    let kept = under_attack.per_sec() / solo_rate;
    if kept < fraction {
        return Err(format!(
            "honest throughput fell to {kept:.3} of solo ({:.1}/s under attack vs {solo_rate:.1}/s solo), under {fraction}",
            under_attack.per_sec()
        ));
    }
    Ok(kept)
}

/// The record §5 `healthy_within(<duration>)` assertion: retry the
/// honest probe until it succeeds or the window closes. Returns how
/// long recovery took, or the last probe failure.
///
/// # Errors
///
/// The probe's last error when it never succeeded inside `window`.
pub fn healthy_within(
    window: Duration,
    retry_gap: Duration,
    mut probe: impl FnMut() -> Result<(), OpError>,
) -> Result<Duration, OpError> {
    let start = std::time::Instant::now();
    loop {
        let last = match probe() {
            Ok(()) => return Ok(start.elapsed()),
            Err(error) => error,
        };
        if start.elapsed() + retry_gap > window {
            return Err(last);
        }
        std::thread::sleep(retry_gap);
    }
}

/// Where a target's server runs, as invariant 3 judges it: on this
/// machine's loopback (the run-created fixtures) or anywhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetLocation {
    Loopback,
    Remote,
}

impl TargetLocation {
    /// Loopback only when every address the target is reached at is a
    /// loopback address; no addresses at all is not proof of loopback.
    pub fn of_addresses(addresses: impl IntoIterator<Item = std::net::IpAddr>) -> Self {
        let mut any = false;
        for address in addresses {
            if !address.is_loopback() {
                return Self::Remote;
            }
            any = true;
        }
        if any { Self::Loopback } else { Self::Remote }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Loopback => "loopback",
            Self::Remote => "remote",
        }
    }
}

/// Invariant 3: no adversarial profile runs against a target off
/// loopback unless the run configuration carries the operator's
/// explicit flag. Honest profiles may measure any target.
///
/// # Errors
///
/// [`OpError::RemoteTargetRefused`] for an adversarial profile aimed
/// at a remote target without the flag.
pub fn guard_target(
    profile: &Profile,
    location: TargetLocation,
    operator_allows_remote: bool,
) -> Result<(), OpError> {
    if profile.modifier != Modifier::None
        && location == TargetLocation::Remote
        && !operator_allows_remote
    {
        return Err(OpError::RemoteTargetRefused);
    }
    Ok(())
}

/// The interface surface a run drives (record §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    InProcess,
    WebSocket,
    Iroh,
}

impl Surface {
    pub fn name(self) -> &'static str {
        match self {
            Surface::InProcess => "in_process",
            Surface::WebSocket => "websocket",
            Surface::Iroh => "iroh",
        }
    }
}

/// A workload definition: a name, its mix, and the per-actor shape
/// of a run over it. Phase boundaries are op counts, not wall-clock
/// (record §1): `warm_up_ops` per actor are executed and discarded
/// before the measured ops.
#[derive(Clone, Debug, PartialEq)]
pub struct Workload {
    pub name: String,
    pub mix: MixTable,
    pub ops_per_actor: u64,
    pub warm_up_ops: u64,
    /// The corpus payload size for operations that carry one.
    pub payload_bytes: usize,
}

/// Everything that identifies a run (record decision 4, §4). The
/// server commit and machine class of the §4 header belong to the
/// harness that owns the server process; the fields here are the
/// generator's own.
#[derive(Clone, Debug, PartialEq)]
pub struct RunSpec {
    pub seed: u64,
    pub workload: Workload,
    pub profile: Profile,
    /// The #5894 scale name (S0, S1, S2), as recorded.
    pub scale: String,
    pub surface: Surface,
    pub actors: u32,
    /// The explicit operator flag of invariant 3: without it an
    /// adversarial profile refuses a target that is not on loopback.
    /// Constructors leave it off; only a run configuration that sets
    /// it on purpose can aim an attack at another host.
    pub operator_allows_remote: bool,
}

/// One of the #5894 scales, as data (standard server baseline
/// record §4). The figures are the record's table verbatim; changing
/// one is a MAJOR baseline version event there, so they live in one
/// place here.
///
/// The generator drives `connected_clients` actors (the scale's
/// concurrent sessions); the remaining fields are the dataset shape
/// the harness seeds before the run, from the run's seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    /// The scale's name as recorded in run headers.
    pub name: &'static str,
    pub identities: u64,
    pub worlds: u64,
    /// Members in the largest world.
    pub max_members_per_world: u64,
    /// Journal history in the largest world, in events.
    pub journal_events_largest_world: u64,
    /// W4 catch-up replay length, in committed events.
    pub catch_up_replay_events: u64,
    /// Clients connected during W4; the run's actor count.
    pub connected_clients: u32,
    pub blobs_preseeded: u64,
}

impl Scale {
    /// S0, single user.
    pub const S0: Self = Self {
        name: "S0",
        identities: 1,
        worlds: 1,
        max_members_per_world: 1,
        journal_events_largest_world: 2_000,
        catch_up_replay_events: 2_000,
        connected_clients: 1,
        blobs_preseeded: 10,
    };

    /// S1, small community.
    pub const S1: Self = Self {
        name: "S1",
        identities: 50,
        worlds: 5,
        max_members_per_world: 50,
        journal_events_largest_world: 10_000,
        catch_up_replay_events: 10_000,
        connected_clients: 32,
        blobs_preseeded: 500,
    };

    /// S2, large world.
    pub const S2: Self = Self {
        name: "S2",
        identities: 5_000,
        worlds: 20,
        max_members_per_world: 1_000,
        journal_events_largest_world: 100_000,
        catch_up_replay_events: 10_000,
        connected_clients: 256,
        blobs_preseeded: 10_000,
    };

    /// The three scales, smallest first.
    pub const ALL: [Self; 3] = [Self::S0, Self::S1, Self::S2];

    /// The scale a run header names, if it is one of the three.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scale| scale.name == name)
    }

    /// The dataset shape in the header's key=value style, so a run's
    /// report can carry the shape it was measured at.
    pub fn shape_line(&self) -> String {
        format!(
            "loadgen-scale scale={} identities={} worlds={} max_members_per_world={} journal_events_largest_world={} catch_up_replay_events={} connected_clients={} blobs_preseeded={}",
            self.name,
            self.identities,
            self.worlds,
            self.max_members_per_world,
            self.journal_events_largest_world,
            self.catch_up_replay_events,
            self.connected_clients,
            self.blobs_preseeded,
        )
    }
}

impl RunSpec {
    /// An honest run (generator record §3): the workload at `scale`,
    /// closed-loop with no modifier, one actor per connected client
    /// of the scale.
    pub fn honest(seed: u64, workload: Workload, scale: Scale, surface: Surface) -> Self {
        Self {
            seed,
            workload,
            profile: Profile::honest(format!("honest-{}", scale.name.to_lowercase())),
            scale: scale.name.to_owned(),
            surface,
            actors: scale.connected_clients,
            operator_allows_remote: false,
        }
    }

    /// The run header in the key=value style `world_bench` emits
    /// and `BASELINES.md` parses (record §4). The writer that prints
    /// it as part of a run is step 2; the fields and their order are
    /// fixed here so the header cannot drift between consumers.
    pub fn header_line(&self) -> String {
        format!(
            "loadgen seed={} workload={} profile={} pacing={} modifier={} scale={} surface={} actors={} generator={}",
            self.seed,
            self.workload.name,
            self.profile.name,
            self.profile.pacing.name(),
            self.profile.modifier.name(),
            self.scale,
            self.surface.name(),
            self.actors,
            GENERATOR_VERSION,
        )
    }
}

/// The error classes of the record §4 summary. A surface that can
/// tell why an operation failed reports it with
/// [`OpError::Rejected`]; [`OpError::Failed`] is counted as
/// `unclassified`, never guessed into one of the four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorClass {
    /// The server refused the operation (rate limit, quota,
    /// capability denial, admission).
    Refused,
    /// The operation did not complete within its deadline.
    Timeout,
    /// The connection or stream failed underneath the operation.
    Transport,
    /// The server answered with something the protocol does not
    /// allow, or the client could not decode the answer.
    Protocol,
    /// The surface reported a failure without a class.
    Unclassified,
}

impl ErrorClass {
    pub const ALL: [Self; 5] = [
        Self::Refused,
        Self::Timeout,
        Self::Transport,
        Self::Protocol,
        Self::Unclassified,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::Protocol => "protocol",
            Self::Unclassified => "unclassified",
        }
    }
}

/// Why an operation or a run failed at the surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    /// The surface cannot express this operation. Recorded, never
    /// silently downgraded to a different operation (record §2).
    Unsupported(OpKind),
    /// The core scheduler executes closed-loop runs in this step;
    /// open-loop pacing is the DoS consumers' executor work
    /// (record implementation order, step 4).
    UnsupportedPacing,
    /// Invariant 3: an adversarial profile was aimed at a target off
    /// loopback without the operator's explicit flag.
    RemoteTargetRefused,
    /// The operation itself failed; the run records it and
    /// continues (record §4: errors are measurement, not verdicts).
    /// Counted as [`ErrorClass::Unclassified`].
    Failed(String),
    /// The operation failed for a known reason; the run records it
    /// under that class and continues.
    Rejected { class: ErrorClass, message: String },
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpError::Unsupported(kind) => {
                write!(
                    f,
                    "operation {} is unsupported on this surface",
                    kind.name()
                )
            }
            OpError::UnsupportedPacing => {
                write!(f, "this step's scheduler executes closed-loop runs only")
            }
            OpError::RemoteTargetRefused => write!(
                f,
                "an adversarial profile refuses a remote target without the operator's explicit flag"
            ),
            OpError::Failed(msg) => write!(f, "operation failed: {msg}"),
            OpError::Rejected { class, message } => {
                write!(f, "operation failed ({}): {message}", class.name())
            }
        }
    }
}

impl std::error::Error for OpError {}

/// The surface contract of record §2, in the synchronous shape the
/// step-1 surfaces use. `connect` is per actor: the surface turns
/// the actor's derived identity material into its real session. A
/// workload names the operations it needs, never the transport; the
/// adapter owns framing, connection handling, and teardown.
pub trait Target<S> {
    /// # Errors
    ///
    /// Fails when the surface cannot establish the actor's session.
    fn connect(&mut self, seed: u64, actor: &Actor) -> Result<S, OpError>;

    /// Where the target's server runs (invariant 3). The in-process
    /// and run-created loopback fixtures keep this default; a surface
    /// that can be pointed at another host reports what it dials.
    fn location(&self) -> TargetLocation {
        TargetLocation::Loopback
    }

    /// Execute one operation of the run's stream, returning its
    /// latency. `Err(OpError::Unsupported)` refuses the operation
    /// class for this surface; any other error is recorded as an
    /// operation failure and the run continues.
    ///
    /// # Errors
    ///
    /// As described above.
    fn execute(&mut self, session: &mut S, op: OpKind, payload: &[u8])
    -> Result<Duration, OpError>;

    /// Tear the session down. Called exactly once per successful
    /// `connect`, including after an unsupported operation ended
    /// the actor's stream early.
    ///
    /// # Errors
    ///
    /// Fails when teardown itself fails; the run reports the first
    /// teardown failure after the stream completes.
    fn disconnect(&mut self, session: S) -> Result<(), OpError>;
}

/// Per-family measurement: the summary's raw material (record §4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpStats {
    pub count: u64,
    pub errors: u64,
    /// `errors`, split by record §4 class.
    pub errors_by_class: BTreeMap<ErrorClass, u64>,
    pub latencies: Vec<Duration>,
}

impl OpStats {
    /// Sum of the measured operation latencies.
    pub fn total(&self) -> Duration {
        self.latencies.iter().sum()
    }

    /// Mean measured latency, or zero when nothing was measured.
    pub fn mean(&self) -> Duration {
        if self.latencies.is_empty() {
            return Duration::ZERO;
        }
        self.total() / u32::try_from(self.latencies.len()).unwrap_or(u32::MAX)
    }

    /// Errors of one class.
    pub fn errors_of(&self, class: ErrorClass) -> u64 {
        self.errors_by_class.get(&class).copied().unwrap_or(0)
    }

    /// The nearest-rank percentile of the measured latencies in
    /// whole microseconds, with the percentile in per-mille (`500`
    /// is p50, `990` is p99; values above `1000` count as `1000`),
    /// or `None` when nothing was measured.
    pub fn percentile_us(&self, per_mille: u32) -> Option<u128> {
        if self.latencies.is_empty() {
            return None;
        }
        let mut sorted = self.latencies.clone();
        sorted.sort_unstable();
        let len = sorted.len();
        // Nearest rank: the smallest value with at least the given
        // share of the samples at or below it.
        let share = u128::from(per_mille.min(1_000));
        let rank = (share * len as u128).div_ceil(1_000);
        let index = usize::try_from(rank).unwrap_or(len).clamp(1, len) - 1;
        Some(sorted[index].as_micros())
    }

    fn record_error(&mut self, class: ErrorClass) {
        self.errors += 1;
        *self.errors_by_class.entry(class).or_insert(0) += 1;
    }
}

/// The outcome of a run: the header that identifies it and the
/// per-family measurement. Warm-up operations are executed but
/// never appear here (record §1: the warm-up phase is discarded).
#[derive(Clone, Debug, PartialEq)]
pub struct RunSummary {
    pub header: String,
    pub per_kind: BTreeMap<OpKind, OpStats>,
    pub ops: u64,
    pub errors: u64,
}

impl RunSummary {
    pub fn stats(&self, kind: OpKind) -> OpStats {
        self.per_kind.get(&kind).cloned().unwrap_or_default()
    }
}

/// The scheduler: a single-threaded, closed-loop driver over a
/// fixed population of virtual actors (record §1). Each actor
/// connects once, executes `warm_up_ops + ops_per_actor` operations
/// from the workload's mix (op index within the actor decides the
/// family, so every actor runs the same stream), and disconnects.
/// The run is a pure function of the spec and the surface's answers:
/// same seed, same stream, same payloads.
///
/// # Errors
///
/// - [`OpError::RemoteTargetRefused`] for an adversarial profile
///   aimed off loopback without the operator's flag (invariant 3).
/// - [`OpError::UnsupportedPacing`] for an open-loop profile (see
///   the variant: this step's executor is closed-loop).
/// - [`OpError::Unsupported`] the first time the surface refuses an
///   operation family — the run stops rather than downgrading.
/// - A `connect` failure, propagated as-is.
pub fn run<T, S>(target: &mut T, spec: &RunSpec) -> Result<RunSummary, OpError>
where
    T: Target<S>,
{
    guard_target(
        &spec.profile,
        target.location(),
        spec.operator_allows_remote,
    )?;
    if spec.profile.pacing == Pacing::OpenLoop {
        return Err(OpError::UnsupportedPacing);
    }
    let corpus = Corpus::new(spec.seed);
    let mut summary = RunSummary {
        header: spec.header_line(),
        per_kind: BTreeMap::new(),
        ops: 0,
        errors: 0,
    };
    let stream_len = spec.workload.warm_up_ops + spec.workload.ops_per_actor;
    for actor_index in 0..spec.actors {
        let actor = Actor::derive(spec.seed, actor_index);
        let mut session = target.connect(spec.seed, &actor)?;
        let mut outcome: Result<(), OpError> = Ok(());
        for index in 0..stream_len {
            let kind = spec.workload.mix.op_at(index);
            let payload = corpus.payload(actor_index, index, spec.workload.payload_bytes);
            match target.execute(&mut session, kind, &payload) {
                Ok(latency) => {
                    if index >= spec.workload.warm_up_ops {
                        let stats = summary.per_kind.entry(kind).or_default();
                        stats.count += 1;
                        stats.latencies.push(latency);
                        summary.ops += 1;
                    }
                }
                Err(OpError::Unsupported(kind)) => {
                    outcome = Err(OpError::Unsupported(kind));
                    break;
                }
                Err(OpError::Failed(_)) => {
                    if index >= spec.workload.warm_up_ops {
                        let stats = summary.per_kind.entry(kind).or_default();
                        stats.record_error(ErrorClass::Unclassified);
                        summary.errors += 1;
                    }
                }
                Err(OpError::Rejected { class, .. }) => {
                    if index >= spec.workload.warm_up_ops {
                        let stats = summary.per_kind.entry(kind).or_default();
                        stats.record_error(class);
                        summary.errors += 1;
                    }
                }
                Err(other) => {
                    outcome = Err(other);
                    break;
                }
            }
        }
        let teardown = target.disconnect(session);
        outcome?;
        teardown?;
    }
    Ok(summary)
}

/// What the harness that owns the server process adds to the run
/// header (record §4, and the #5894 baseline record §1/§5): the
/// fields that make a number citable. Every value is one token —
/// no whitespace, no `=` — so the key=value line stays parseable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessInfo {
    /// The server build's commit.
    pub server_commit: String,
    /// The #5894 machine-class tag (e.g. `fleet-laptop`,
    /// `ci-ubuntu-latest`). Series of different classes are never
    /// compared.
    pub machine_class: String,
    /// The baseline version the run is measured under (e.g.
    /// `v1.0`), or `none` for a run that is not a baseline run.
    pub baseline: String,
    /// The configuration: `baseline`, or the labelled #5895
    /// technique the run compares.
    pub configuration: String,
    /// The server build profile (e.g. `release`).
    pub build_profile: String,
    /// The toolchain (e.g. `rustc-1.99.0`).
    pub toolchain: String,
    /// The flake lock state (e.g. the lock file's hash), or
    /// `unknown` when the harness cannot read it.
    pub flake_lock: String,
}

/// Resource counters the surface or harness can report (record
/// §4). A counter the harness does not own is `None` and is left
/// out of the run line rather than printed as zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceCounters {
    pub peak_connections: Option<u64>,
    pub peak_memory_bytes: Option<u64>,
}

/// Why a measurement report cannot be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportError {
    /// A harness field is empty or would break the key=value line.
    BadField { field: &'static str, value: String },
}

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadField { field, value } => write!(
                f,
                "harness field {field}={value:?} must be one non-empty token without whitespace or '='"
            ),
        }
    }
}

impl std::error::Error for ReportError {}

impl HarnessInfo {
    fn fields(&self) -> [(&'static str, &str); 7] {
        [
            ("server_commit", &self.server_commit),
            ("machine_class", &self.machine_class),
            ("baseline", &self.baseline),
            ("configuration", &self.configuration),
            ("build_profile", &self.build_profile),
            ("toolchain", &self.toolchain),
            ("flake_lock", &self.flake_lock),
        ]
    }

    fn validate(&self) -> Result<(), ReportError> {
        for (field, value) in self.fields() {
            if value.is_empty() || value.contains(|c: char| c.is_whitespace() || c == '=') {
                return Err(ReportError::BadField {
                    field,
                    value: value.to_owned(),
                });
            }
        }
        Ok(())
    }
}

/// The record §4 measurement report for one run, in the key=value
/// style `world_bench` emits:
///
/// 1. the header: the generator's [`RunSpec::header_line`] followed
///    by the harness fields, in a fixed order;
/// 2. one `loadgen-family` line per operation family that ran, in
///    family order: count, errors by class, and latency p50/p95/p99
///    in microseconds (`-` when no operation of the family
///    succeeded);
/// 3. one `loadgen-run` line: total ops and errors, the summed
///    measured latency in microseconds, ops/sec over that measured
///    time, and the resource counters the harness reported.
///
/// Units are part of the contract: changing one is a
/// [`GENERATOR_VERSION`] event.
///
/// # Errors
///
/// [`ReportError::BadField`] for a harness field that is empty or
/// not a single token.
pub fn report_lines(
    summary: &RunSummary,
    harness: &HarnessInfo,
    counters: ResourceCounters,
) -> Result<Vec<String>, ReportError> {
    harness.validate()?;
    let mut header = summary.header.clone();
    for (field, value) in harness.fields() {
        let _ = write!(header, " {field}={value}");
    }
    let mut lines = vec![header];

    let mut measured = Duration::ZERO;
    for (kind, stats) in &summary.per_kind {
        measured += stats.total();
        let mut line = format!(
            "loadgen-family family={} count={} errors={}",
            kind.name(),
            stats.count,
            stats.errors
        );
        for class in ErrorClass::ALL {
            let _ = write!(line, " errors_{}={}", class.name(), stats.errors_of(class));
        }
        for (label, per_mille) in [("p50_us", 500), ("p95_us", 950), ("p99_us", 990)] {
            match stats.percentile_us(per_mille) {
                Some(value) => {
                    let _ = write!(line, " {label}={value}");
                }
                None => {
                    let _ = write!(line, " {label}=-");
                }
            }
        }
        lines.push(line);
    }

    let measured_us = measured.as_micros();
    // ops/sec over the measured time, to three decimals, in integer
    // arithmetic so the unit cannot drift with float formatting.
    let ops_per_sec = if measured.is_zero() {
        "-".to_owned()
    } else {
        let milli = u128::from(summary.ops) * 1_000_000_000_000 / measured.as_nanos();
        format!("{}.{:03}", milli / 1_000, milli % 1_000)
    };
    let mut run_line = format!(
        "loadgen-run ops={} errors={} measured_us={measured_us} ops_per_sec={ops_per_sec}",
        summary.ops, summary.errors
    );
    if let Some(peak) = counters.peak_connections {
        let _ = write!(run_line, " peak_connections={peak}");
    }
    if let Some(peak) = counters.peak_memory_bytes {
        let _ = write!(run_line, " peak_memory_bytes={peak}");
    }
    lines.push(run_line);
    Ok(lines)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn mix_table_must_sum_to_a_thousand() {
        assert_eq!(
            MixTable::new(&[(OpKind::JournalAppend, 999)]),
            Err(MixError::TotalNotThousand(999))
        );
        assert_eq!(
            MixTable::new(&[(OpKind::JournalAppend, 500), (OpKind::JournalAppend, 500)]),
            Err(MixError::DuplicateKind(OpKind::JournalAppend))
        );
        assert!(MixTable::new(&[(OpKind::JournalAppend, 600), (OpKind::WorldSync, 400)]).is_ok());
    }

    #[test]
    fn mix_stream_is_the_table_counts() {
        // The record's example shape: 60% append, 25% capability
        // check, 15% sync — over one 1,000-op period the stream
        // contains exactly the table's counts, in table order.
        let mix = MixTable::new(&[
            (OpKind::JournalAppend, 600),
            (OpKind::CapabilityCheck, 250),
            (OpKind::WorldSync, 150),
        ])
        .unwrap();
        let mut counts = BTreeMap::new();
        for i in 0..1_000 {
            *counts.entry(mix.op_at(i)).or_insert(0u32) += 1;
        }
        assert_eq!(counts[&OpKind::JournalAppend], 600);
        assert_eq!(counts[&OpKind::CapabilityCheck], 250);
        assert_eq!(counts[&OpKind::WorldSync], 150);
        // The stream is periodic and index-pure.
        assert_eq!(mix.op_at(0), mix.op_at(1_000));
        assert_eq!(mix.op_at(599), OpKind::JournalAppend);
        assert_eq!(mix.op_at(600), OpKind::CapabilityCheck);
        assert_eq!(mix.op_at(850), OpKind::WorldSync);
    }

    #[test]
    fn standard_workloads_are_the_baseline_record_table() {
        // Oracle: the #5894 baseline record §2 table, copied here
        // independently of `StandardWorkload::entries`.
        let expected: [(StandardWorkload, &[(&str, u32)]); 5] = [
            (
                StandardWorkload::W1,
                &[
                    ("identity_create", 50),
                    ("resolve_by_petname", 250),
                    ("resolve_by_key", 250),
                    ("sign_verify", 400),
                    ("rotate_key", 50),
                ],
            ),
            (
                StandardWorkload::W2,
                &[
                    ("capability_grant", 100),
                    ("allowed_check", 500),
                    ("denied_check", 300),
                    ("delegated_check", 100),
                ],
            ),
            (
                StandardWorkload::W3,
                &[
                    ("journal_append", 600),
                    ("journal_full_read", 100),
                    ("journal_tail_read", 250),
                    ("journal_compact", 50),
                ],
            ),
            (
                StandardWorkload::W4,
                &[
                    ("world_join", 100),
                    ("catch_up_replay", 100),
                    ("live_fan_out", 800),
                ],
            ),
            (
                StandardWorkload::W5,
                &[
                    ("blob_put_4k", 400),
                    ("blob_put_1m", 80),
                    ("blob_put_64m", 10),
                    ("blob_get_4k", 400),
                    ("blob_get_1m", 80),
                    ("blob_get_64m", 10),
                    ("blob_peer_fetch", 20),
                ],
            ),
        ];
        for (workload, rows) in expected {
            ActionMix::new(workload.entries()).unwrap();
            let mix = workload.mix();
            let mut counted: BTreeMap<&str, u32> = BTreeMap::new();
            for i in 0..1_000 {
                *counted.entry(mix.action_at(i).name()).or_insert(0) += 1;
            }
            let want: BTreeMap<&str, u32> = rows.iter().copied().collect();
            assert_eq!(counted, want, "{}", workload.name());
            for &(action, count) in workload.entries() {
                assert_eq!(mix.count(action), count);
            }
        }
    }

    #[test]
    fn action_stream_agrees_with_its_family_table() {
        for workload in StandardWorkload::ALL {
            let mix = workload.mix();
            let families = mix.family_mix();
            let total: u32 = OpKind::ALL.iter().map(|&k| families.count(k)).sum();
            assert_eq!(total, 1_000);
            for i in 0..2_000 {
                assert_eq!(
                    mix.action_at(i).family(),
                    families.op_at(i),
                    "{} at {i}",
                    workload.name()
                );
                assert_eq!(mix.action_at(i), mix.action_at(i + 1_000));
            }
        }
        let w3 = StandardWorkload::W3.mix().family_mix();
        assert_eq!(w3.count(OpKind::JournalAppend), 600);
        assert_eq!(w3.count(OpKind::JournalRead), 350);
        assert_eq!(w3.count(OpKind::JournalCompact), 50);
    }

    #[test]
    fn w5_blob_sizes_follow_the_record() {
        let mix = StandardWorkload::W5.mix();
        let mut by_size: BTreeMap<(OpKind, usize), u32> = BTreeMap::new();
        let mut peer: BTreeMap<usize, u32> = BTreeMap::new();
        for i in 0..1_000 {
            let size = mix.blob_bytes_at(i).unwrap();
            *by_size
                .entry((mix.action_at(i).family(), size))
                .or_insert(0) += 1;
            if mix.action_at(i) == Action::BlobPeerFetch {
                *peer.entry(size).or_insert(0) += 1;
            }
        }
        // The bounded W5 fixture: ten 64 MiB puts and ten 64 MiB
        // local gets per 1,000, plus the large share of peer fetches.
        assert_eq!(by_size[&(OpKind::BlobPut, BLOB_LARGE_BYTES)], 10);
        assert_eq!(by_size[&(OpKind::BlobPut, BLOB_MEDIUM_BYTES)], 80);
        assert_eq!(by_size[&(OpKind::BlobPut, BLOB_SMALL_BYTES)], 400);
        assert_eq!(
            peer,
            BTreeMap::from([
                (BLOB_SMALL_BYTES, 7),
                (BLOB_MEDIUM_BYTES, 7),
                (BLOB_LARGE_BYTES, 6)
            ])
        );
        assert_eq!(by_size[&(OpKind::BlobGet, BLOB_LARGE_BYTES)], 16);
        assert_eq!(StandardWorkload::W1.mix().blob_bytes_at(0), None);
    }

    #[test]
    fn action_mix_rejects_bad_tables() {
        assert_eq!(
            ActionMix::new(&[(Action::JournalAppend, 999)]),
            Err(ActionMixError::TotalNotThousand(999))
        );
        assert_eq!(
            ActionMix::new(&[(Action::JournalAppend, 500), (Action::JournalAppend, 500)]),
            Err(ActionMixError::DuplicateAction(Action::JournalAppend))
        );
        assert_eq!(
            ActionMix::new(&[
                (Action::BlobPutSmall, 400),
                (Action::BlobGetSmall, 400),
                (Action::BlobPutMedium, 200),
            ]),
            Err(ActionMixError::SplitFamily(OpKind::BlobPut))
        );
    }

    #[test]
    fn corpus_is_deterministic_per_seed() {
        // The acceptance invariant of #8307: same seed, same
        // workload sequence — the corpus is part of that sequence.
        let a = Corpus::new(42);
        let b = Corpus::new(42);
        for index in 0..16 {
            assert_eq!(a.payload(3, index, 64), b.payload(3, index, 64));
            assert_eq!(a.text(3, index, 32), b.text(3, index, 32));
        }
        let other = Corpus::new(43);
        assert_ne!(a.payload(3, 0, 64), other.payload(3, 0, 64));
        assert_ne!(a.payload(3, 0, 64), a.payload(4, 0, 64));
        assert_ne!(a.payload(3, 0, 64), a.payload(3, 1, 64));
        assert_eq!(a.payload(3, 0, 17).len(), 17);
        assert_eq!(a.text(3, 0, 17).len(), 17);
    }

    #[test]
    fn actors_derive_deterministically_from_the_seed() {
        assert_eq!(Actor::derive(7, 0), Actor::derive(7, 0));
        assert_ne!(Actor::derive(7, 0), Actor::derive(7, 1));
        assert_ne!(Actor::derive(7, 0), Actor::derive(8, 0));
    }

    /// A target that records the stream it was driven through.
    #[derive(Default)]
    struct RecordingTarget {
        stream: Vec<(u32, OpKind, Vec<u8>)>,
        connects: u32,
        disconnects: u32,
    }

    struct RecordingSession {
        actor: u32,
    }

    impl Target<RecordingSession> for RecordingTarget {
        fn connect(&mut self, _seed: u64, actor: &Actor) -> Result<RecordingSession, OpError> {
            self.connects += 1;
            Ok(RecordingSession { actor: actor.index })
        }

        fn execute(
            &mut self,
            session: &mut RecordingSession,
            op: OpKind,
            payload: &[u8],
        ) -> Result<Duration, OpError> {
            self.stream.push((session.actor, op, payload.to_vec()));
            Ok(Duration::from_micros(10))
        }

        fn disconnect(&mut self, _session: RecordingSession) -> Result<(), OpError> {
            self.disconnects += 1;
            Ok(())
        }
    }

    fn spec(seed: u64) -> RunSpec {
        RunSpec {
            seed,
            workload: Workload {
                name: "mixed".to_owned(),
                mix: MixTable::new(&[(OpKind::JournalAppend, 600), (OpKind::WorldSync, 400)])
                    .unwrap(),
                ops_per_actor: 10,
                warm_up_ops: 2,
                payload_bytes: 8,
            },
            profile: Profile::honest("bench"),
            scale: "S0".to_owned(),
            surface: Surface::InProcess,
            actors: 2,
            operator_allows_remote: false,
        }
    }

    #[test]
    fn same_seed_same_stream() {
        // The seeded determinism invariant, end to end through the
        // scheduler: two runs of one spec drive identical streams.
        let mut a = RecordingTarget::default();
        let mut b = RecordingTarget::default();
        let summary_a = run(&mut a, &spec(99)).unwrap();
        let summary_b = run(&mut b, &spec(99)).unwrap();
        assert_eq!(a.stream, b.stream);
        assert_eq!(summary_a, summary_b);
        // Warm-up ops are driven but not measured.
        assert_eq!(a.stream.len(), 2 * 12);
        assert_eq!(summary_a.ops, 2 * 10);
        assert_eq!(a.connects, 2);
        assert_eq!(a.disconnects, 2);
    }

    #[test]
    fn different_seed_different_payloads() {
        let mut a = RecordingTarget::default();
        let mut b = RecordingTarget::default();
        run(&mut a, &spec(1)).unwrap();
        run(&mut b, &spec(2)).unwrap();
        let kinds_a: Vec<OpKind> = a.stream.iter().map(|(_, k, _)| *k).collect();
        let kinds_b: Vec<OpKind> = b.stream.iter().map(|(_, k, _)| *k).collect();
        assert_eq!(kinds_a, kinds_b, "the mix stream itself is seed-free");
        assert_ne!(a.stream, b.stream, "the payloads carry the seed");
    }

    #[test]
    fn unsupported_operation_stops_the_run() {
        struct RefusingTarget;
        struct Session;
        impl Target<Session> for RefusingTarget {
            fn connect(&mut self, _seed: u64, _actor: &Actor) -> Result<Session, OpError> {
                Ok(Session)
            }
            fn execute(
                &mut self,
                _session: &mut Session,
                op: OpKind,
                _payload: &[u8],
            ) -> Result<Duration, OpError> {
                Err(OpError::Unsupported(op))
            }
            fn disconnect(&mut self, _session: Session) -> Result<(), OpError> {
                Ok(())
            }
        }
        let mut target = RefusingTarget;
        assert_eq!(
            run(&mut target, &spec(5)),
            Err(OpError::Unsupported(OpKind::JournalAppend))
        );
    }

    #[test]
    fn open_loop_profiles_are_refused_by_this_scheduler() {
        let mut open = spec(5);
        open.profile = Profile::adversarial("dos", Modifier::Churn, 1_000.0);
        let mut target = RecordingTarget::default();
        assert_eq!(run(&mut target, &open), Err(OpError::UnsupportedPacing));
        assert_eq!(target.connects, 0, "a refused run must not connect");
    }

    #[test]
    fn header_line_carries_the_run_identity() {
        let line = spec(7).header_line();
        for field in [
            "seed=7",
            "workload=mixed",
            "profile=bench",
            "pacing=closed_loop",
            "scale=S0",
            "surface=in_process",
            "actors=2",
            "generator=1",
        ] {
            assert!(line.contains(field), "header {line:?} lacks {field}");
        }
    }

    fn harness() -> HarnessInfo {
        HarnessInfo {
            server_commit: "abc123".to_owned(),
            machine_class: "ci-ubuntu-latest".to_owned(),
            baseline: "v1.0".to_owned(),
            configuration: "baseline".to_owned(),
            build_profile: "release".to_owned(),
            toolchain: "rustc-1.99.0".to_owned(),
            flake_lock: "unknown".to_owned(),
        }
    }

    /// A target whose latencies and failures are scripted by op
    /// index, so the report's numbers are known in advance.
    struct ScriptedTarget {
        index: u64,
    }

    impl Target<()> for ScriptedTarget {
        fn connect(&mut self, _seed: u64, _actor: &Actor) -> Result<(), OpError> {
            Ok(())
        }

        fn execute(
            &mut self,
            _session: &mut (),
            op: OpKind,
            _payload: &[u8],
        ) -> Result<Duration, OpError> {
            self.index += 1;
            match (op, self.index % 5) {
                (OpKind::WorldSync, 0) => Err(OpError::Rejected {
                    class: ErrorClass::Refused,
                    message: "rate limited".to_owned(),
                }),
                (OpKind::WorldSync, 1) => Err(OpError::Failed("boom".to_owned())),
                _ => Ok(Duration::from_micros(self.index * 10)),
            }
        }

        fn disconnect(&mut self, _session: ()) -> Result<(), OpError> {
            Ok(())
        }
    }

    /// One actor running a full 1,000-op period, so every family of
    /// the mix appears.
    fn full_period_spec(seed: u64) -> RunSpec {
        let mut spec = spec(seed);
        spec.workload.ops_per_actor = 1_000;
        spec.workload.warm_up_ops = 0;
        spec.actors = 1;
        spec
    }

    #[test]
    fn errors_are_counted_by_class() {
        let summary = run(&mut ScriptedTarget { index: 0 }, &full_period_spec(3)).unwrap();
        let sync = summary.stats(OpKind::WorldSync);
        assert!(sync.errors_of(ErrorClass::Refused) > 0);
        assert!(sync.errors_of(ErrorClass::Unclassified) > 0);
        assert_eq!(
            sync.errors,
            ErrorClass::ALL
                .iter()
                .map(|c| sync.errors_of(*c))
                .sum::<u64>()
        );
        assert_eq!(summary.stats(OpKind::JournalAppend).errors, 0);
        let total: u64 = summary.per_kind.values().map(|s| s.errors).sum();
        assert_eq!(summary.errors, total);
    }

    #[test]
    fn percentiles_are_nearest_rank_in_microseconds() {
        let stats = OpStats {
            count: 100,
            latencies: (1..=100).rev().map(Duration::from_micros).collect(),
            ..OpStats::default()
        };
        assert_eq!(stats.percentile_us(500), Some(50));
        assert_eq!(stats.percentile_us(950), Some(95));
        assert_eq!(stats.percentile_us(990), Some(99));
        assert_eq!(stats.percentile_us(1_000), Some(100));
        assert_eq!(stats.percentile_us(2_000), Some(100));
        assert_eq!(stats.percentile_us(0), Some(1));
        assert_eq!(OpStats::default().percentile_us(500), None);
    }

    #[test]
    fn report_writes_header_family_and_run_lines() {
        let summary = run(&mut ScriptedTarget { index: 0 }, &full_period_spec(3)).unwrap();
        let counters = ResourceCounters {
            peak_connections: Some(1),
            peak_memory_bytes: None,
        };
        let lines = report_lines(&summary, &harness(), counters).unwrap();
        assert_eq!(summary.per_kind.len(), 2);
        assert_eq!(lines.len(), 1 + 2 + 1);
        assert!(lines[0].starts_with(&summary.header));
        assert!(lines[0].ends_with(
            " server_commit=abc123 machine_class=ci-ubuntu-latest baseline=v1.0 configuration=baseline build_profile=release toolchain=rustc-1.99.0 flake_lock=unknown"
        ));
        let sync = lines
            .iter()
            .find(|l| l.starts_with("loadgen-family family=world_sync "))
            .unwrap();
        for field in [
            "errors_refused=",
            "errors_timeout=0",
            "errors_transport=0",
            "errors_protocol=0",
            "errors_unclassified=",
            "p50_us=",
            "p95_us=",
            "p99_us=",
        ] {
            assert!(sync.contains(field), "{sync:?} lacks {field}");
        }
        let run_line = lines.last().unwrap();
        assert!(run_line.starts_with(&format!(
            "loadgen-run ops={} errors={} measured_us=",
            summary.ops, summary.errors
        )));
        assert!(run_line.contains(" peak_connections=1"));
        assert!(!run_line.contains("peak_memory_bytes"));
        // Every token after the line's tag is key=value.
        for line in &lines {
            for token in line.split(' ').skip(1) {
                assert_eq!(token.matches('=').count(), 1, "{token:?} in {line:?}");
            }
        }
    }

    #[test]
    fn report_marks_a_family_with_no_successes() {
        let mut summary = run(&mut RecordingTarget::default(), &spec(3)).unwrap();
        summary.per_kind.insert(
            OpKind::BlobGet,
            OpStats {
                errors: 2,
                errors_by_class: BTreeMap::from([(ErrorClass::Timeout, 2)]),
                ..OpStats::default()
            },
        );
        let lines = report_lines(&summary, &harness(), ResourceCounters::default()).unwrap();
        let blob = lines
            .iter()
            .find(|l| l.contains("family=blob_get"))
            .unwrap();
        assert!(blob.contains("count=0 errors=2"));
        assert!(blob.contains("errors_timeout=2"));
        assert!(blob.ends_with("p50_us=- p95_us=- p99_us=-"));
    }

    #[test]
    fn report_refuses_fields_that_break_the_line() {
        let summary = run(&mut RecordingTarget::default(), &spec(3)).unwrap();
        for bad in ["", "two words", "a=b"] {
            let mut info = harness();
            info.machine_class = bad.to_owned();
            assert_eq!(
                report_lines(&summary, &info, ResourceCounters::default()),
                Err(ReportError::BadField {
                    field: "machine_class",
                    value: bad.to_owned(),
                })
            );
        }
    }

    #[test]
    fn scales_are_the_baseline_record_table() {
        assert_eq!(Scale::ALL.map(|scale| scale.name), ["S0", "S1", "S2"]);
        assert_eq!(Scale::named("S1"), Some(Scale::S1));
        assert_eq!(Scale::named("S3"), None);
        // The record's own consistency rules: S0 replays its whole
        // history (the #1403 lesson), S1 and S2 replay 10,000 events,
        // and every dimension grows with the scale.
        assert_eq!(
            Scale::S0.catch_up_replay_events,
            Scale::S0.journal_events_largest_world
        );
        assert_eq!(Scale::S1.catch_up_replay_events, 10_000);
        assert_eq!(Scale::S2.catch_up_replay_events, 10_000);
        for pair in Scale::ALL.windows(2) {
            let (small, large) = (pair[0], pair[1]);
            assert!(small.identities < large.identities);
            assert!(small.worlds < large.worlds);
            assert!(small.connected_clients < large.connected_clients);
            assert!(small.blobs_preseeded < large.blobs_preseeded);
            assert!(small.journal_events_largest_world < large.journal_events_largest_world);
        }
        for scale in Scale::ALL {
            assert!(scale.catch_up_replay_events <= scale.journal_events_largest_world);
            assert!(scale.max_members_per_world <= scale.identities);
        }
    }

    #[test]
    fn honest_spec_takes_its_actors_from_the_scale() {
        let workload = spec(1).workload;
        let honest = RunSpec::honest(11, workload, Scale::S1, Surface::WebSocket);
        assert_eq!(honest.actors, 32);
        assert_eq!(honest.scale, "S1");
        assert_eq!(honest.profile, Profile::honest("honest-s1"));
        assert_eq!(Surface::WebSocket.name(), "websocket");
        let header = honest.header_line();
        for field in [
            "scale=S1",
            "actors=32",
            "pacing=closed_loop",
            "modifier=none",
        ] {
            assert!(header.contains(field), "{header:?} lacks {field}");
        }
        let shape = Scale::S2.shape_line();
        assert!(shape.starts_with("loadgen-scale scale=S2 identities=5000 "));
        for token in shape.split(' ').skip(1) {
            assert_eq!(token.matches('=').count(), 1, "{token:?}");
        }
    }
}
