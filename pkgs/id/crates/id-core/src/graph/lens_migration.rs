//! A schema lens plan as the record function of a background
//! expand-contract migration (#22023, IDEA-0637).
//!
//! [`crate::graph::schema_migration::MigrationRunner`] is the throttled,
//! checkpointed state machine, and [`crate::schema_lens::SchemaPlan`] is
//! a declared, hashed, reversible projection between two record shapes.
//! [`LensMigration`] joins them:
//!
//! - **The plan names the lens.** The migration's name is `lens:` and
//!   the hex of the lens plan's hash, so the migration plan id, and every
//!   checkpoint bound to it, commits to the exact lens. A checkpoint taken
//!   under one lens cannot resume a migration under another.
//! - **Backfill.** [`LensMigration::forward`] is the record function a
//!   tick runs: it parses a source record as JSON, projects it through the
//!   lens and re-encodes it. A record the lens refuses stops the tick with
//!   its key, and the watermark stays before it.
//! - **Writes from either shape.** While a migration runs, some writers
//!   still speak the source shape and some already speak the target one.
//!   [`LensMigration::route_source_write`] and
//!   [`LensMigration::route_target_write`] turn one write into the record
//!   for each generation the runner's [`WriteRoute`] names, projecting
//!   forward or back through the lens. A write in the target shape reaches
//!   the source through the lens's inverse, so the source stays current and
//!   rollback stays instant. A `remove` step's inverse restores its
//!   declared default, so such a write carries the default into the source.
//!
//! Pure and I/O-free, like the runner: the caller owns both generations.

use serde_json::Value;

use crate::graph::schema_migration::{MigrationError, MigrationPlan, MigrationRunner, WriteRoute};
use crate::hex::hex_encode;
use crate::id_shape::ContentId;
use crate::schema_lens::{SchemaPlan, SchemaPlanError};

/// Largest record, in bytes, the lens reads or writes.
pub const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

/// Why a record could not be carried through the lens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LensRecordError {
    /// The record is larger than [`MAX_RECORD_BYTES`], before or after
    /// projection.
    TooLarge,
    /// The record is not one JSON value.
    NotJson,
    /// The lens refused the record.
    Lens(SchemaPlanError),
}

/// The records one write puts into each generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedWrite {
    /// The record for the source generation, in the source shape.
    pub source: Option<Vec<u8>>,
    /// The record for the derived generation, in the target shape.
    pub derived: Option<Vec<u8>>,
}

/// A migration from one schema to another by one lens plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensMigration {
    plan: MigrationPlan,
    lens: SchemaPlan,
}

impl LensMigration {
    /// A migration from schema `from` to schema `to` through `lens`.
    ///
    /// # Errors
    ///
    /// [`MigrationError::InvalidPlan`] when the schemas are the same.
    pub fn new(from: ContentId, to: ContentId, lens: SchemaPlan) -> Result<Self, MigrationError> {
        let name = format!("lens:{}", hex_encode(&lens.plan_hash()));
        Ok(Self {
            plan: MigrationPlan::new(from, to, &name)?,
            lens,
        })
    }

    /// The migration plan, named by the lens.
    #[must_use]
    pub const fn plan(&self) -> &MigrationPlan {
        &self.plan
    }

    /// The lens plan.
    #[must_use]
    pub const fn lens(&self) -> &SchemaPlan {
        &self.lens
    }

    /// A runner at the start of the backfill.
    #[must_use]
    pub fn runner(&self) -> MigrationRunner {
        MigrationRunner::new(self.plan.clone())
    }

    /// A runner resumed from `checkpoint`.
    ///
    /// # Errors
    ///
    /// The runner's [`MigrationError`], including a checkpoint taken
    /// under another lens.
    pub fn resume(&self, checkpoint: &[u8]) -> Result<MigrationRunner, MigrationError> {
        MigrationRunner::resume(self.plan.clone(), checkpoint)
    }

    /// Projects one source record into the target shape. Its signature
    /// matches the record function of
    /// [`MigrationRunner::tick`](crate::graph::schema_migration::MigrationRunner::tick).
    ///
    /// # Errors
    ///
    /// [`LensRecordError`] for an oversized or non-JSON record, or one the
    /// lens refuses.
    pub fn forward(&self, _key: &[u8], record: &[u8]) -> Result<Vec<u8>, LensRecordError> {
        carry(record, |value| self.lens.project(value))
    }

    /// Projects one target-shape record back into the source shape.
    ///
    /// # Errors
    ///
    /// As [`Self::forward`].
    pub fn backward(&self, record: &[u8]) -> Result<Vec<u8>, LensRecordError> {
        carry(record, |value| self.lens.reverse(value))
    }

    /// The records a write in the source shape puts where `runner`
    /// routes `key`.
    ///
    /// # Errors
    ///
    /// As [`Self::forward`], when the route needs the target shape.
    pub fn route_source_write(
        &self,
        runner: &MigrationRunner,
        key: &[u8],
        record: &[u8],
    ) -> Result<RoutedWrite, LensRecordError> {
        let (source, derived) = sides(runner.route_write(key));
        Ok(RoutedWrite {
            source: source.then(|| record.to_vec()),
            derived: derived
                .then(|| self.forward(key, record))
                .transpose()?,
        })
    }

    /// The records a write in the target shape puts where `runner`
    /// routes `key`.
    ///
    /// # Errors
    ///
    /// As [`Self::backward`], when the route needs the source shape.
    pub fn route_target_write(
        &self,
        runner: &MigrationRunner,
        key: &[u8],
        record: &[u8],
    ) -> Result<RoutedWrite, LensRecordError> {
        let (source, derived) = sides(runner.route_write(key));
        Ok(RoutedWrite {
            source: source.then(|| self.backward(record)).transpose()?,
            derived: derived.then(|| record.to_vec()),
        })
    }
}

/// Whether a route writes the source and the derived generation.
const fn sides(route: WriteRoute) -> (bool, bool) {
    match route {
        WriteRoute::SourceOnly => (true, false),
        WriteRoute::Both => (true, true),
        WriteRoute::DerivedOnly => (false, true),
    }
}

fn carry(
    record: &[u8],
    step: impl FnOnce(&Value) -> Result<Value, SchemaPlanError>,
) -> Result<Vec<u8>, LensRecordError> {
    if record.len() > MAX_RECORD_BYTES {
        return Err(LensRecordError::TooLarge);
    }
    let value: Value = serde_json::from_slice(record).map_err(|_err| LensRecordError::NotJson)?;
    let projected = step(&value).map_err(LensRecordError::Lens)?;
    let bytes = serde_json::to_vec(&projected).map_err(|_err| LensRecordError::NotJson)?;
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(LensRecordError::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::graph::schema_migration::{Phase, ReadFrom, TickBudget};
    use crate::id_shape::HashProfile;
    use crate::schema_lens::{
        ConvertLens, FieldLensError, RemoveLens, RenameLens, SchemaStep, SchemaStepError,
    };

    fn schema(seed: &[u8]) -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap()
    }

    fn lens() -> SchemaPlan {
        SchemaPlan::new(vec![
            SchemaStep::Rename(RenameLens::new("name", "title").unwrap()),
            SchemaStep::Remove(RemoveLens::new("legacy", json!(false)).unwrap()),
            SchemaStep::Convert(
                ConvertLens::new(
                    "state",
                    vec![(json!("todo"), json!(0)), (json!("done"), json!(1))],
                )
                .unwrap(),
            ),
        ])
        .unwrap()
    }

    fn migration() -> LensMigration {
        LensMigration::new(schema(b"v1"), schema(b"v2"), lens()).unwrap()
    }

    fn source(count: u32) -> Vec<(Vec<u8>, Vec<u8>)> {
        (0..count)
            .map(|index| {
                let state = if index % 3 == 0 { "done" } else { "todo" };
                let record = json!({"name": format!("n{index}"), "legacy": index % 2 == 0, "state": state});
                (
                    format!("key-{index:04}").into_bytes(),
                    serde_json::to_vec(&record).unwrap(),
                )
            })
            .collect()
    }

    fn pairs(source: &[(Vec<u8>, Vec<u8>)]) -> impl Iterator<Item = (&[u8], &[u8])> {
        source
            .iter()
            .map(|(key, record)| (key.as_slice(), record.as_slice()))
    }

    const BUDGET: TickBudget = TickBudget {
        max_records: 6,
        max_bytes: 1 << 20,
    };

    #[test]
    fn a_throttled_resumed_backfill_matches_one_pass_and_projects_every_record() {
        let migration = migration();
        let records = source(40);
        let mut runner = migration.runner();
        let mut written = Vec::new();
        for _ in 0..3 {
            let tick = runner
                .tick(pairs(&records), BUDGET, |key, record| {
                    migration.forward(key, record)
                })
                .unwrap();
            assert!(tick.throttled && tick.failure.is_none());
            written.extend(tick.writes);
        }
        let checkpoint = runner.checkpoint().unwrap();
        let mut runner = migration.resume(&checkpoint).unwrap();
        loop {
            let tick = runner
                .tick(pairs(&records), BUDGET, |key, record| {
                    migration.forward(key, record)
                })
                .unwrap();
            written.extend(tick.writes);
            if tick.exhausted {
                break;
            }
        }
        assert_eq!(written.len(), 40);
        let first: Value = serde_json::from_slice(&written[0].record).unwrap();
        assert_eq!(first, json!({"title":"n0","state":1}));

        let mut once = migration.runner();
        let tick = once
            .tick(
                pairs(&records),
                TickBudget {
                    max_records: 100,
                    max_bytes: 1 << 20,
                },
                |key, record| migration.forward(key, record),
            )
            .unwrap();
        assert!(tick.exhausted);
        assert_eq!(once.digest(), runner.digest());
        assert_eq!(once.migrated(), runner.migrated());
        runner.cut_over().unwrap();
        assert_eq!(runner.read_from(), ReadFrom::Derived);
    }

    #[test]
    fn writes_in_either_shape_reach_each_generation_the_runner_names() {
        let migration = migration();
        let records = source(10);
        let mut runner = migration.runner();
        runner
            .tick(pairs(&records), BUDGET, |key, record| {
                migration.forward(key, record)
            })
            .unwrap();
        let old = br#"{"name":"edit","legacy":true,"state":"todo"}"#;
        let new = br#"{"title":"edit","state":1}"#;

        // A key the backfill passed is dual-written; one ahead is not.
        let passed = migration
            .route_source_write(&runner, b"key-0001", old)
            .unwrap();
        assert_eq!(passed.source.as_deref(), Some(old.as_slice()));
        let derived: Value = serde_json::from_slice(&passed.derived.unwrap()).unwrap();
        assert_eq!(derived, json!({"title":"edit","state":0}));
        let ahead = migration
            .route_source_write(&runner, b"key-0009", old)
            .unwrap();
        assert_eq!(ahead.derived, None);

        // After cut-over a target-shape writer still keeps the source
        // current, through the inverse.
        while !runner
            .tick(pairs(&records), BUDGET, |key, record| {
                migration.forward(key, record)
            })
            .unwrap()
            .exhausted
        {}
        runner.cut_over().unwrap();
        let both = migration
            .route_target_write(&runner, b"key-0003", new)
            .unwrap();
        let back: Value = serde_json::from_slice(&both.source.unwrap()).unwrap();
        assert_eq!(back, json!({"name":"edit","legacy":false,"state":"done"}));
        assert_eq!(both.derived.as_deref(), Some(new.as_slice()));

        let mut rolled = runner.clone();
        let dropped = rolled.rollback().unwrap();
        assert_eq!(dropped.plan_id, migration.plan().id());
        let after = migration
            .route_target_write(&rolled, b"key-0003", new)
            .unwrap();
        assert!(after.source.is_some() && after.derived.is_none());

        runner.contract().unwrap();
        assert_eq!(runner.phase(), Phase::Contracted);
        let only = migration
            .route_target_write(&runner, b"key-0003", new)
            .unwrap();
        assert_eq!(only.source, None);
        assert_eq!(only.derived.as_deref(), Some(new.as_slice()));
    }

    #[test]
    fn a_refused_record_stops_the_tick_before_it() {
        let migration = migration();
        let mut records = source(5);
        records[2].1 = br#"{"name":"x","legacy":true,"state":"lost"}"#.to_vec();
        records[4].1 = b"not json".to_vec();
        let mut runner = migration.runner();
        let tick = runner
            .tick(pairs(&records), BUDGET, |key, record| {
                migration.forward(key, record)
            })
            .unwrap();
        assert_eq!(tick.writes.len(), 2);
        let failure = tick.failure.unwrap();
        assert_eq!(failure.key, b"key-0002".to_vec());
        assert_eq!(
            failure.error,
            LensRecordError::Lens(SchemaPlanError::Step {
                index: 2,
                reason: SchemaStepError::Field(FieldLensError::Unmapped),
            })
        );
        assert!(!runner.watermark().covers(b"key-0002"));
        assert_eq!(
            migration.forward(b"k", b"not json"),
            Err(LensRecordError::NotJson)
        );
        assert_eq!(
            migration.forward(b"k", &vec![b' '; MAX_RECORD_BYTES + 1]),
            Err(LensRecordError::TooLarge)
        );
    }

    #[test]
    fn the_plan_commits_to_the_lens_and_refuses_another_lens_checkpoint() {
        let one = migration();
        let other = LensMigration::new(
            schema(b"v1"),
            schema(b"v2"),
            SchemaPlan::new(vec![SchemaStep::Rename(
                RenameLens::new("name", "label").unwrap(),
            )])
            .unwrap(),
        )
        .unwrap();
        assert_ne!(one.plan().id(), other.plan().id());
        assert!(one.plan().name().starts_with("lens:"));
        let checkpoint = one.runner().checkpoint().unwrap();
        assert!(other.resume(&checkpoint).is_err());
        assert!(one.resume(&checkpoint).is_ok());
        assert!(LensMigration::new(schema(b"v1"), schema(b"v1"), lens()).is_err());
    }
}
