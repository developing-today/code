//! Throttled, resumable expand-contract schema migration (IDEA-0637,
//! #22947).
//!
//! A migration projects every record of a source schema into a derived
//! generation under a target schema, in the background and without
//! touching the source's signed bytes. [`MigrationRunner`] is the state
//! machine that keeps that safe at any size:
//!
//! - **Expand.** The derived generation is written beside the source.
//!   Readers stay on the source ([`ReadFrom::Source`]) until cut-over.
//! - **Throttled backfill.** [`MigrationRunner::tick`] migrates records in
//!   ascending key order after the watermark, up to a [`TickBudget`] of
//!   records and source bytes per tick, so a multi-terabyte hub migrates
//!   as many small, bounded steps. Each tick always makes progress: a
//!   record larger than the byte budget is migrated alone.
//! - **Watermark checkpoints.** The watermark is the last key the
//!   backfill reached. [`MigrationRunner::checkpoint`] encodes it, with
//!   the phase, counters and an order-dependent digest of everything the
//!   backfill wrote, as canonical CBOR bound to the plan's id, so a
//!   restarted runner resumes exactly where it stopped and refuses a
//!   checkpoint taken for another plan.
//! - **Writes during the migration.** [`MigrationRunner::route_write`]
//!   says where a new write goes. A key the backfill has already passed
//!   must be dual-written into the derived generation, or the derived
//!   generation would miss it; a key ahead of the watermark is written to
//!   the source only, and the backfill will reach it.
//! - **Cut-over and contract.** Once the backfill has passed every key,
//!   [`MigrationRunner::cut_over`] moves readers to the derived
//!   generation while writes keep going to both, so rollback stays
//!   instant. [`MigrationRunner::contract`] then ends dual writes.
//! - **Instant rollback.** Before contract, [`MigrationRunner::rollback`]
//!   returns readers to the source and names the derived generation to
//!   drop. Nothing in the source was ever changed, so there is nothing to
//!   undo.
//!
//! Pure and I/O-free: the caller owns the store, iterates the source,
//! applies the [`DerivedWrite`]s and persists checkpoints.

use std::fmt;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::graph::schema_lineage::MAX_MIGRATION_BYTES;
use crate::id_shape::ContentId;

/// Encoding version written into every checkpoint.
pub const CHECKPOINT_VERSION: u64 = 1;
/// Longest record key a runner accepts, in bytes.
pub const MAX_KEY_BYTES: usize = 4096;
/// Largest checkpoint a runner decodes, in bytes.
pub const MAX_CHECKPOINT_BYTES: usize = MAX_KEY_BYTES + 512;

const PLAN_CONTEXT: &str = "id/schema-migration/plan/v1";
const DIGEST_CONTEXT: &str = "id/schema-migration/backfill/v1";

/// One migration: which schema to which, by which named migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPlan {
    from: ContentId,
    to: ContentId,
    name: String,
}

impl MigrationPlan {
    /// A plan from schema `from` to schema `to`.
    ///
    /// # Errors
    ///
    /// [`MigrationError::InvalidPlan`] when the schemas are the same, or
    /// the name is empty or longer than [`MAX_MIGRATION_BYTES`].
    pub fn new(from: ContentId, to: ContentId, name: &str) -> Result<Self, MigrationError> {
        if from == to {
            return Err(MigrationError::InvalidPlan(
                "source and target schema are the same",
            ));
        }
        if name.is_empty() || name.len() > MAX_MIGRATION_BYTES {
            return Err(MigrationError::InvalidPlan("migration name length"));
        }
        Ok(Self {
            from,
            to,
            name: name.to_owned(),
        })
    }

    /// The source schema id.
    #[must_use]
    pub const fn from(&self) -> &ContentId {
        &self.from
    }

    /// The target schema id.
    #[must_use]
    pub const fn to(&self) -> &ContentId {
        &self.to
    }

    /// The migration's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The plan's id: a digest of both schema ids and the name, which
    /// every checkpoint carries.
    #[must_use]
    pub fn id(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_derive_key(PLAN_CONTEXT);
        for part in [
            self.from.to_string().as_bytes(),
            self.to.to_string().as_bytes(),
            self.name.as_bytes(),
        ] {
            hasher.update(&(part.len() as u64).to_be_bytes());
            hasher.update(part);
        }
        *hasher.finalize().as_bytes()
    }
}

/// How much one tick may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickBudget {
    /// Most records migrated in one tick.
    pub max_records: u32,
    /// Most source bytes read in one tick. A single record larger than
    /// this is still migrated when it is the tick's first.
    pub max_bytes: u64,
}

/// Where a migration stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Writing the derived generation beside the source.
    Backfilling,
    /// Readers on the derived generation; writes still go to both.
    CutOver,
    /// Done: the derived generation is the only one written.
    Contracted,
    /// Abandoned: readers on the source, derived generation dropped.
    RolledBack,
}

impl Phase {
    const fn tag(self) -> u64 {
        match self {
            Self::Backfilling => 0,
            Self::CutOver => 1,
            Self::Contracted => 2,
            Self::RolledBack => 3,
        }
    }

    const fn from_tag(tag: u64) -> Option<Self> {
        match tag {
            0 => Some(Self::Backfilling),
            1 => Some(Self::CutOver),
            2 => Some(Self::Contracted),
            3 => Some(Self::RolledBack),
            _ => None,
        }
    }
}

/// How far the backfill has reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Watermark {
    /// Nothing migrated yet.
    Start,
    /// Every key up to and including this one is migrated.
    After(Vec<u8>),
    /// Every key is migrated.
    End,
}

impl Watermark {
    /// Whether the backfill has already passed `key`.
    #[must_use]
    pub fn covers(&self, key: &[u8]) -> bool {
        match self {
            Self::Start => false,
            Self::After(last) => key <= last.as_slice(),
            Self::End => true,
        }
    }
}

/// Which generation readers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFrom {
    /// The source schema's records.
    Source,
    /// The derived generation.
    Derived,
}

/// Where one new write goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteRoute {
    /// Source only: the backfill has not reached the key, or the
    /// migration was rolled back.
    SourceOnly,
    /// Source and derived: the backfill has passed the key, or readers
    /// are on the derived generation and rollback must stay instant.
    Both,
    /// Derived only: the migration is contracted.
    DerivedOnly,
}

/// One record the caller writes into the derived generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedWrite {
    /// The record's key, unchanged by the migration.
    pub key: Vec<u8>,
    /// The migrated record.
    pub record: Vec<u8>,
}

/// A record the migration function refused; the watermark stays before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure<E> {
    /// The refused record's key.
    pub key: Vec<u8>,
    /// Why.
    pub error: E,
}

/// What one tick did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tick<E> {
    /// The derived records to write, in key order.
    pub writes: Vec<DerivedWrite>,
    /// Source bytes read.
    pub bytes: u64,
    /// Whether the tick stopped on its budget with records left.
    pub throttled: bool,
    /// Whether the source ran out, so the backfill is complete.
    pub exhausted: bool,
    /// The record that stopped the tick, if any.
    pub failure: Option<Failure<E>>,
}

/// What rollback leaves the caller to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropGeneration {
    /// The target schema whose derived generation to drop.
    pub schema: ContentId,
    /// The plan it belongs to.
    pub plan_id: [u8; 32],
}

/// Why a step was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationError {
    /// The plan is malformed.
    InvalidPlan(&'static str),
    /// The budget allows nothing.
    InvalidBudget,
    /// The step needs another phase.
    WrongPhase {
        /// The phase the step needs.
        expected: Phase,
        /// The phase the migration is in.
        actual: Phase,
    },
    /// A source key came out of ascending order.
    OutOfOrder,
    /// A key exceeds [`MAX_KEY_BYTES`].
    KeyTooLong,
    /// Cut-over before the backfill passed every key.
    BackfillIncomplete,
    /// The checkpoint is malformed.
    Checkpoint(&'static str),
    /// The checkpoint belongs to another plan.
    PlanMismatch,
}

impl fmt::Display for MigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPlan(why) => write!(f, "invalid migration plan: {why}"),
            Self::InvalidBudget => f.write_str("tick budget allows nothing"),
            Self::WrongPhase { expected, actual } => {
                write!(f, "migration is {actual:?}, step needs {expected:?}")
            }
            Self::OutOfOrder => f.write_str("source keys out of ascending order"),
            Self::KeyTooLong => f.write_str("record key too long"),
            Self::BackfillIncomplete => f.write_str("backfill has not passed every key"),
            Self::Checkpoint(why) => write!(f, "malformed checkpoint: {why}"),
            Self::PlanMismatch => f.write_str("checkpoint belongs to another plan"),
        }
    }
}

impl std::error::Error for MigrationError {}

/// The migration state machine: phase, watermark and backfill counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationRunner {
    plan: MigrationPlan,
    phase: Phase,
    watermark: Watermark,
    migrated: u64,
    bytes: u64,
    digest: [u8; 32],
}

impl MigrationRunner {
    /// A runner at the start of `plan`'s backfill.
    #[must_use]
    pub const fn new(plan: MigrationPlan) -> Self {
        Self {
            plan,
            phase: Phase::Backfilling,
            watermark: Watermark::Start,
            migrated: 0,
            bytes: 0,
            digest: [0; 32],
        }
    }

    /// The plan.
    #[must_use]
    pub const fn plan(&self) -> &MigrationPlan {
        &self.plan
    }

    /// The phase.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// The watermark.
    #[must_use]
    pub const fn watermark(&self) -> &Watermark {
        &self.watermark
    }

    /// Records the backfill migrated.
    #[must_use]
    pub const fn migrated(&self) -> u64 {
        self.migrated
    }

    /// Source bytes the backfill read.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The order-dependent digest of every key and derived record the
    /// backfill wrote. Two runners of the same plan over the same source
    /// agree on it.
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// Which generation readers use.
    #[must_use]
    pub const fn read_from(&self) -> ReadFrom {
        match self.phase {
            Phase::Backfilling | Phase::RolledBack => ReadFrom::Source,
            Phase::CutOver | Phase::Contracted => ReadFrom::Derived,
        }
    }

    /// Where a new write to `key` goes.
    #[must_use]
    pub fn route_write(&self, key: &[u8]) -> WriteRoute {
        match self.phase {
            Phase::Backfilling if self.watermark.covers(key) => WriteRoute::Both,
            Phase::Backfilling | Phase::RolledBack => WriteRoute::SourceOnly,
            Phase::CutOver => WriteRoute::Both,
            Phase::Contracted => WriteRoute::DerivedOnly,
        }
    }

    /// Migrates up to `budget` of `source`, which yields `(key, record)`
    /// pairs in ascending key order. Keys the watermark already covers
    /// are skipped, so the caller may resume its scan from the start or
    /// from the watermark. The watermark advances past every migrated
    /// record and stops before a refused one.
    ///
    /// # Errors
    ///
    /// [`MigrationError`] for a wrong phase, an empty budget, a key out
    /// of order or too long; the runner is unchanged.
    pub fn tick<'a, I, F, E>(
        &mut self,
        source: I,
        budget: TickBudget,
        mut migrate: F,
    ) -> Result<Tick<E>, MigrationError>
    where
        I: IntoIterator<Item = (&'a [u8], &'a [u8])>,
        F: FnMut(&[u8], &[u8]) -> Result<Vec<u8>, E>,
    {
        self.expect(Phase::Backfilling)?;
        if budget.max_records == 0 || budget.max_bytes == 0 {
            return Err(MigrationError::InvalidBudget);
        }
        let mut next = self.clone();
        let mut tick = Tick {
            writes: Vec::new(),
            bytes: 0,
            throttled: false,
            exhausted: false,
            failure: None,
        };
        let mut previous: Option<&[u8]> = None;
        let mut source = source.into_iter();
        loop {
            let Some((key, record)) = source.next() else {
                tick.exhausted = true;
                next.watermark = Watermark::End;
                break;
            };
            if key.len() > MAX_KEY_BYTES {
                return Err(MigrationError::KeyTooLong);
            }
            if previous.is_some_and(|last| key <= last) {
                return Err(MigrationError::OutOfOrder);
            }
            previous = Some(key);
            if next.watermark.covers(key) {
                continue;
            }
            let size = record.len() as u64;
            let full = tick.writes.len() >= budget.max_records as usize
                || (!tick.writes.is_empty() && tick.bytes.saturating_add(size) > budget.max_bytes);
            if full {
                tick.throttled = true;
                break;
            }
            match migrate(key, record) {
                Ok(derived) => {
                    next.absorb(key, &derived, size);
                    tick.bytes = tick.bytes.saturating_add(size);
                    tick.writes.push(DerivedWrite {
                        key: key.to_vec(),
                        record: derived,
                    });
                }
                Err(error) => {
                    tick.failure = Some(Failure {
                        key: key.to_vec(),
                        error,
                    });
                    break;
                }
            }
        }
        *self = next;
        Ok(tick)
    }

    fn absorb(&mut self, key: &[u8], derived: &[u8], size: u64) {
        let mut hasher = blake3::Hasher::new_derive_key(DIGEST_CONTEXT);
        hasher.update(&self.digest);
        for part in [key, derived] {
            hasher.update(&(part.len() as u64).to_be_bytes());
            hasher.update(part);
        }
        self.digest = *hasher.finalize().as_bytes();
        self.migrated += 1;
        self.bytes = self.bytes.saturating_add(size);
        self.watermark = Watermark::After(key.to_vec());
    }

    /// Moves readers to the derived generation.
    ///
    /// # Errors
    ///
    /// [`MigrationError::WrongPhase`] outside the backfill, or
    /// [`MigrationError::BackfillIncomplete`] before it passed every key.
    pub fn cut_over(&mut self) -> Result<(), MigrationError> {
        self.expect(Phase::Backfilling)?;
        if self.watermark != Watermark::End {
            return Err(MigrationError::BackfillIncomplete);
        }
        self.phase = Phase::CutOver;
        Ok(())
    }

    /// Ends dual writes; rollback is no longer instant.
    ///
    /// # Errors
    ///
    /// [`MigrationError::WrongPhase`] before cut-over.
    pub fn contract(&mut self) -> Result<(), MigrationError> {
        self.expect(Phase::CutOver)?;
        self.phase = Phase::Contracted;
        Ok(())
    }

    /// Returns readers to the source and names the derived generation to
    /// drop.
    ///
    /// # Errors
    ///
    /// [`MigrationError::WrongPhase`] once contracted or rolled back.
    pub fn rollback(&mut self) -> Result<DropGeneration, MigrationError> {
        match self.phase {
            Phase::Backfilling | Phase::CutOver => {
                self.phase = Phase::RolledBack;
                Ok(DropGeneration {
                    schema: self.plan.to,
                    plan_id: self.plan.id(),
                })
            }
            actual @ (Phase::Contracted | Phase::RolledBack) => Err(MigrationError::WrongPhase {
                expected: Phase::CutOver,
                actual,
            }),
        }
    }

    const fn expect(&self, expected: Phase) -> Result<(), MigrationError> {
        if self.phase as u8 == expected as u8 {
            Ok(())
        } else {
            Err(MigrationError::WrongPhase {
                expected,
                actual: self.phase,
            })
        }
    }

    /// The checkpoint: canonical CBOR of the plan id, phase, watermark,
    /// counters and digest.
    ///
    /// # Errors
    ///
    /// [`MigrationError::Checkpoint`] if the encoder refuses the value.
    pub fn checkpoint(&self) -> Result<Vec<u8>, MigrationError> {
        let watermark = match &self.watermark {
            Watermark::Start => Value::Array(vec![Value::UInt(0)]),
            Watermark::After(key) => Value::Array(vec![Value::UInt(1), Value::Bytes(key.clone())]),
            Watermark::End => Value::Array(vec![Value::UInt(2)]),
        };
        let value = Value::Array(vec![
            Value::UInt(CHECKPOINT_VERSION),
            Value::Bytes(self.plan.id().to_vec()),
            Value::UInt(self.phase.tag()),
            watermark,
            Value::UInt(self.migrated),
            Value::UInt(self.bytes),
            Value::Bytes(self.digest.to_vec()),
        ]);
        encode_canonical(&value).map_err(|_error| MigrationError::Checkpoint("encode"))
    }

    /// Resumes `plan` from a checkpoint.
    ///
    /// # Errors
    ///
    /// [`MigrationError::Checkpoint`] for malformed bytes, or
    /// [`MigrationError::PlanMismatch`] for another plan's checkpoint.
    pub fn resume(plan: MigrationPlan, bytes: &[u8]) -> Result<Self, MigrationError> {
        if bytes.len() > MAX_CHECKPOINT_BYTES {
            return Err(MigrationError::Checkpoint("too large"));
        }
        let value = decode_canonical(bytes)
            .map_err(|_error| MigrationError::Checkpoint("not canonical"))?;
        let Value::Array(items) = value else {
            return Err(MigrationError::Checkpoint("not an array"));
        };
        let [version, plan_id, phase, watermark, migrated, read, digest] = items.as_slice() else {
            return Err(MigrationError::Checkpoint("wrong length"));
        };
        if *version != Value::UInt(CHECKPOINT_VERSION) {
            return Err(MigrationError::Checkpoint("unknown version"));
        }
        if *plan_id != Value::Bytes(plan.id().to_vec()) {
            return Err(MigrationError::PlanMismatch);
        }
        let phase = match phase {
            Value::UInt(tag) => Phase::from_tag(*tag),
            _ => None,
        }
        .ok_or(MigrationError::Checkpoint("phase"))?;
        let watermark = match watermark {
            Value::Array(parts) => match parts.as_slice() {
                [Value::UInt(0)] => Some(Watermark::Start),
                [Value::UInt(1), Value::Bytes(key)] if key.len() <= MAX_KEY_BYTES => {
                    Some(Watermark::After(key.clone()))
                }
                [Value::UInt(2)] => Some(Watermark::End),
                _ => None,
            },
            _ => None,
        }
        .ok_or(MigrationError::Checkpoint("watermark"))?;
        let (Value::UInt(migrated), Value::UInt(read)) = (migrated, read) else {
            return Err(MigrationError::Checkpoint("counters"));
        };
        let digest: [u8; 32] = match digest {
            Value::Bytes(bytes) => bytes.as_slice().try_into().ok(),
            _ => None,
        }
        .ok_or(MigrationError::Checkpoint("digest"))?;
        if phase != Phase::Backfilling && phase != Phase::RolledBack && watermark != Watermark::End
        {
            return Err(MigrationError::Checkpoint(
                "cut over before the backfill ended",
            ));
        }
        Ok(Self {
            plan,
            phase,
            watermark,
            migrated: *migrated,
            bytes: *read,
            digest,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::id_shape::HashProfile;

    fn schema(seed: &[u8]) -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap()
    }

    fn plan() -> MigrationPlan {
        MigrationPlan::new(schema(b"v1"), schema(b"v2"), "split-name").unwrap()
    }

    fn source(count: u32) -> Vec<(Vec<u8>, Vec<u8>)> {
        (0..count)
            .map(|index| {
                (
                    format!("key-{index:04}").into_bytes(),
                    vec![b'x'; 10 + index as usize % 7],
                )
            })
            .collect()
    }

    fn view(records: &[(Vec<u8>, Vec<u8>)]) -> Vec<(&[u8], &[u8])> {
        records
            .iter()
            .map(|(key, record)| (key.as_slice(), record.as_slice()))
            .collect()
    }

    #[allow(clippy::unnecessary_wraps)]
    fn upper(_key: &[u8], record: &[u8]) -> Result<Vec<u8>, &'static str> {
        Ok(record.to_ascii_uppercase())
    }

    const BUDGET: TickBudget = TickBudget {
        max_records: 8,
        max_bytes: 1 << 20,
    };

    #[test]
    fn plan_rejects_same_schema_and_bad_names() {
        assert!(MigrationPlan::new(schema(b"a"), schema(b"a"), "x").is_err());
        assert!(MigrationPlan::new(schema(b"a"), schema(b"b"), "").is_err());
        let long = "n".repeat(MAX_MIGRATION_BYTES + 1);
        assert!(MigrationPlan::new(schema(b"a"), schema(b"b"), &long).is_err());
        assert_ne!(
            plan().id(),
            MigrationPlan::new(schema(b"v1"), schema(b"v2"), "other")
                .unwrap()
                .id()
        );
    }

    #[test]
    fn backfill_is_throttled_and_complete() {
        let records = source(20);
        let mut runner = MigrationRunner::new(plan());
        let mut written = Vec::new();
        let mut ticks = 0;
        loop {
            let tick = runner.tick(view(&records), BUDGET, upper).unwrap();
            ticks += 1;
            assert!(tick.writes.len() <= 8);
            written.extend(tick.writes);
            if tick.exhausted {
                break;
            }
            assert!(tick.throttled);
        }
        assert_eq!(ticks, 3);
        assert_eq!(written.len(), 20);
        assert_eq!(runner.migrated(), 20);
        assert_eq!(runner.watermark(), &Watermark::End);
        for (write, (key, record)) in written.iter().zip(&records) {
            assert_eq!(&write.key, key);
            assert_eq!(write.record, record.to_ascii_uppercase());
        }
    }

    #[test]
    fn byte_budget_still_makes_progress() {
        let records = source(3);
        let mut runner = MigrationRunner::new(plan());
        let tiny = TickBudget {
            max_records: 100,
            max_bytes: 1,
        };
        let tick = runner.tick(view(&records), tiny, upper).unwrap();
        assert_eq!(tick.writes.len(), 1);
        assert!(tick.throttled);
    }

    #[test]
    fn resume_from_checkpoint_matches_uninterrupted_run() {
        let records = source(17);
        let mut straight = MigrationRunner::new(plan());
        while !straight
            .tick(view(&records), BUDGET, upper)
            .unwrap()
            .exhausted
        {}

        let mut runner = MigrationRunner::new(plan());
        let small = TickBudget {
            max_records: 3,
            max_bytes: 1 << 20,
        };
        loop {
            let saved = runner.checkpoint().unwrap();
            runner = MigrationRunner::resume(plan(), &saved).unwrap();
            if runner.tick(view(&records), small, upper).unwrap().exhausted {
                break;
            }
        }
        assert_eq!(runner.digest(), straight.digest());
        assert_eq!(runner.migrated(), straight.migrated());
        assert_eq!(
            MigrationRunner::resume(plan(), &runner.checkpoint().unwrap()).unwrap(),
            runner
        );
    }

    #[test]
    fn failure_holds_the_watermark() {
        let records = source(5);
        let mut runner = MigrationRunner::new(plan());
        let tick = runner
            .tick(view(&records), BUDGET, |key, record| {
                if key == b"key-0002" {
                    Err("bad record")
                } else {
                    Ok(record.to_vec())
                }
            })
            .unwrap();
        assert_eq!(tick.writes.len(), 2);
        let failure = tick.failure.unwrap();
        assert_eq!(failure.key, b"key-0002");
        assert_eq!(runner.watermark(), &Watermark::After(b"key-0001".to_vec()));
        assert!(runner.cut_over().is_err());
    }

    #[test]
    fn out_of_order_source_changes_nothing() {
        let mut records = source(4);
        records.swap(1, 2);
        let mut runner = MigrationRunner::new(plan());
        let before = runner.clone();
        assert_eq!(
            runner.tick(view(&records), BUDGET, upper),
            Err(MigrationError::OutOfOrder)
        );
        assert_eq!(runner, before);
    }

    #[test]
    fn writes_route_by_watermark_and_phase() {
        let records = source(6);
        let mut runner = MigrationRunner::new(plan());
        let half = TickBudget {
            max_records: 3,
            max_bytes: 1 << 20,
        };
        runner.tick(view(&records), half, upper).unwrap();
        assert_eq!(runner.route_write(b"key-0001"), WriteRoute::Both);
        assert_eq!(runner.route_write(b"key-0005"), WriteRoute::SourceOnly);
        assert_eq!(runner.read_from(), ReadFrom::Source);
        while !runner.tick(view(&records), half, upper).unwrap().exhausted {}
        assert_eq!(runner.route_write(b"zzz-new"), WriteRoute::Both);
        runner.cut_over().unwrap();
        assert_eq!(runner.read_from(), ReadFrom::Derived);
        assert_eq!(runner.route_write(b"key-0005"), WriteRoute::Both);
        runner.contract().unwrap();
        assert_eq!(runner.route_write(b"key-0005"), WriteRoute::DerivedOnly);
        assert!(runner.rollback().is_err());
    }

    #[test]
    fn rollback_is_instant_until_contract() {
        let records = source(4);
        let mut runner = MigrationRunner::new(plan());
        while !runner
            .tick(view(&records), BUDGET, upper)
            .unwrap()
            .exhausted
        {}
        runner.cut_over().unwrap();
        let drop = runner.rollback().unwrap();
        assert_eq!(drop.schema, *plan().to());
        assert_eq!(drop.plan_id, plan().id());
        assert_eq!(runner.read_from(), ReadFrom::Source);
        assert_eq!(runner.route_write(b"key-0000"), WriteRoute::SourceOnly);
        assert!(runner.tick(view(&records), BUDGET, upper).is_err());
    }

    #[test]
    fn checkpoint_refuses_other_plans_and_garbage() {
        let runner = MigrationRunner::new(plan());
        let saved = runner.checkpoint().unwrap();
        let other = MigrationPlan::new(schema(b"v1"), schema(b"v3"), "split-name").unwrap();
        assert_eq!(
            MigrationRunner::resume(other, &saved),
            Err(MigrationError::PlanMismatch)
        );
        assert!(MigrationRunner::resume(plan(), b"\x00").is_err());
        assert!(MigrationRunner::resume(plan(), &saved[..saved.len() - 1]).is_err());
    }
}
