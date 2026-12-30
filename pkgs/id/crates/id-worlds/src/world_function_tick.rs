//! The per-tick mapping over a [`FunctionHost`] (design #5967 §2, §3): the
//! bound binding set, its fixed order, one outcome row and one intent per
//! binding, and the strike and suspension rule.
//!
//! [`FunctionTickDriver::step`] runs one tick:
//!
//! 1. **Freeze.** The host's tick boundary applies every pending swap and
//!    recovers crashed versions. A version that activates resets its
//!    binding's strikes and lifts a suspension: a switch is how a user
//!    repairs a suspended binding (§3 "until the user switches or repairs
//!    the function").
//! 2. **Order.** The bound bindings are sorted by (user, binding name) and
//!    rotated by the tick number, the same rule as
//!    [`FunctionHost::run_tick`], so an auditor replays the same order from
//!    the tick number and the binding set alone.
//! 3. **Invoke.** Each binding that is not suspended is called in that
//!    order with the view the caller projects for it. A suspended binding
//!    is not invoked.
//! 4. **Collect.** Every bound binding ends in exactly one
//!    [`OutcomeRow`] and exactly one [`TickIntent`]: the returned bytes on
//!    a success, the world's default intent on any other row.
//! 5. **Strikes.** A fuel exhaustion, a crash, or a version still awaiting
//!    recovery is a strike; a success resets the count; budget, refused
//!    input and unpublished rows leave it alone, since the user is not at
//!    fault. At the strike limit ([`DEFAULT_STRIKE_LIMIT`] unless set) the
//!    binding is suspended until a new version activates or
//!    [`FunctionTickDriver::resume`] is called.
//!
//! The returned [`FunctionTickLog`] lists the rows in mapping order; it is
//! what a world hands to its tick resolution (#5968) and records as the
//! tick's log. Turning a returned intent into a world event, and the
//! world's default intent, belong to the world actor and are not here.

use std::collections::BTreeMap;

use crate::sandbox::SandboxLimits;
use crate::world_function_host::{
    BindingBoundary, BudgetScope, CallOutcome, CheckpointError, FunctionHost,
    FunctionHostCheckpoint, rotation_start,
};
use crate::world_functions::{BoundaryOutcome, Version};

/// Consecutive strikes after which a binding is suspended (#5967 §3).
pub const DEFAULT_STRIKE_LIMIT: u32 = 3;

/// A bound binding's strike record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BindingRecord {
    /// Consecutive failure rows in the crash family.
    pub strikes: u32,
    /// Whether the binding reached the strike limit and is not invoked.
    pub suspended: bool,
}

/// How one binding's turn in a tick ended (#5967 §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutcomeRow {
    /// The function returned; its output is the binding's intent.
    Success {
        /// The version that ran.
        version: Version,
    },
    /// The call ran out of fuel.
    FuelExhausted {
        /// The version that ran.
        version: Version,
        /// The host's report.
        message: String,
    },
    /// The call trapped.
    Crash {
        /// The version that ran.
        version: Version,
        /// The host's report.
        message: String,
    },
    /// The version crashed earlier and could not be recovered at this
    /// tick's boundary.
    AwaitingRecovery {
        /// The crashed version.
        version: Version,
    },
    /// The sandbox refused the view before the guest saw it.
    InputRefused {
        /// The version that would have run.
        version: Version,
        /// The host's report.
        message: String,
    },
    /// The world's or the function's per-tick fuel was spent before this
    /// binding's turn.
    BudgetExhausted {
        /// Which budget refused it.
        scope: BudgetScope,
    },
    /// The binding has no active version.
    NotPublished,
    /// The binding is suspended and was not invoked.
    Suspended,
}

impl OutcomeRow {
    fn of(outcome: &CallOutcome) -> Self {
        match outcome {
            CallOutcome::Returned { version, .. } => Self::Success { version: *version },
            CallOutcome::Trapped { version, message } => Self::Crash {
                version: *version,
                message: message.clone(),
            },
            CallOutcome::FuelExhausted { version, message } => Self::FuelExhausted {
                version: *version,
                message: message.clone(),
            },
            CallOutcome::Refused { version, message } => Self::InputRefused {
                version: *version,
                message: message.clone(),
            },
            CallOutcome::AwaitingRecovery { version } => {
                Self::AwaitingRecovery { version: *version }
            }
            CallOutcome::TickBudgetExhausted { scope, .. } => {
                Self::BudgetExhausted { scope: *scope }
            }
            CallOutcome::NotPublished => Self::NotPublished,
        }
    }

    /// `Some(true)` for a strike, `Some(false)` for a reset, `None` when
    /// the row leaves the count alone.
    const fn strike(&self) -> Option<bool> {
        match self {
            Self::Success { .. } => Some(false),
            Self::FuelExhausted { .. } | Self::Crash { .. } | Self::AwaitingRecovery { .. } => {
                Some(true)
            }
            Self::InputRefused { .. }
            | Self::BudgetExhausted { .. }
            | Self::NotPublished
            | Self::Suspended => None,
        }
    }
}

/// The one intent a binding contributes to a tick (#5967 §2 step 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TickIntent {
    /// The bytes the function returned.
    Returned(Vec<u8>),
    /// The world's default intent for the binding's entity.
    Default,
}

/// One bound binding's turn in a tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingTick {
    /// The user.
    pub user: String,
    /// The binding name.
    pub name: String,
    /// How its turn ended.
    pub row: OutcomeRow,
    /// Its intent for the tick.
    pub intent: TickIntent,
    /// Fuel it spent this tick, its boundary work included.
    pub fuel: u64,
    /// Its strike count after this tick.
    pub strikes: u32,
    /// Whether it is suspended after this tick.
    pub suspended: bool,
}

/// What one tick of the mapping did (#5967 §2 step 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionTickLog {
    /// The tick number.
    pub tick: u64,
    /// The host's boundary outcomes, in (user, binding name) order.
    pub boundaries: Vec<BindingBoundary>,
    /// One entry per bound binding, in mapping order.
    pub bindings: Vec<BindingTick>,
}

/// The per-tick mapping over a [`FunctionHost`] (design #5967).
#[derive(Debug)]
pub struct FunctionTickDriver {
    host: FunctionHost,
    bindings: BTreeMap<(String, String), BindingRecord>,
    strike_limit: u32,
}

/// Serializable host-owned state for rebuilding a [`FunctionTickDriver`].
///
/// Module bytes remain content-addressed in the world cache; restore resolves
/// each saved module hash through the caller-provided store.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FunctionTickDriverCheckpoint {
    host: FunctionHostCheckpoint,
    bindings: Vec<FunctionTickBindingCheckpoint>,
    strike_limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct FunctionTickBindingCheckpoint {
    user: String,
    name: String,
    record: BindingRecord,
}

/// A saved function tick runtime could not be restored.
#[derive(Debug, thiserror::Error)]
pub enum FunctionTickDriverCheckpointError {
    /// The underlying function host could not resolve or instantiate a
    /// checkpointed artifact.
    #[error(transparent)]
    Host(#[from] CheckpointError),
    /// A checkpoint must use the same positive strike limit accepted by the
    /// live driver.
    #[error("function tick checkpoint has a zero strike limit")]
    ZeroStrikeLimit,
    /// A checkpoint listed one (user, binding) record more than once.
    #[error("function tick checkpoint repeats binding {user}/{name}")]
    DuplicateBinding {
        /// The user owning the duplicated binding.
        user: String,
        /// The duplicated binding name.
        name: String,
    },
}

impl FunctionTickDriver {
    /// A driver over `host` with no bound bindings and the default strike
    /// limit.
    #[must_use]
    pub const fn new(host: FunctionHost) -> Self {
        Self {
            host,
            bindings: BTreeMap::new(),
            strike_limit: DEFAULT_STRIKE_LIMIT,
        }
    }

    /// Capture the host's durable state together with the mapper records and
    /// strike policy that `FunctionHostCheckpoint` does not own.
    #[must_use]
    pub fn checkpoint(&self) -> FunctionTickDriverCheckpoint {
        FunctionTickDriverCheckpoint {
            host: self.host.checkpoint(),
            bindings: self
                .bindings
                .iter()
                .map(|((user, name), record)| FunctionTickBindingCheckpoint {
                    user: user.clone(),
                    name: name.clone(),
                    record: *record,
                })
                .collect(),
            strike_limit: self.strike_limit,
        }
    }

    /// Module bytes needed to restore all active and pending versions. The
    /// durable world sidecar stores them by their content hash before it
    /// installs this checkpoint.
    pub(crate) fn checkpoint_modules(&self) -> Vec<(String, Vec<u8>)> {
        self.host.checkpoint_modules()
    }

    /// Rebuild a driver from a checkpoint, resolving module bytes by their
    /// content hash. The mapper's order, suspension records, and strike
    /// threshold are restored exactly.
    ///
    /// # Errors
    ///
    /// Returns an error if the host cannot rebuild a module, if the saved
    /// strike threshold is zero, or if the checkpoint repeats a binding.
    pub fn from_checkpoint(
        limits: SandboxLimits,
        checkpoint: FunctionTickDriverCheckpoint,
        modules: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, FunctionTickDriverCheckpointError> {
        let FunctionTickDriverCheckpoint {
            host,
            bindings: saved_bindings,
            strike_limit,
        } = checkpoint;
        if strike_limit == 0 {
            return Err(FunctionTickDriverCheckpointError::ZeroStrikeLimit);
        }
        let mut bindings = BTreeMap::new();
        for saved in saved_bindings {
            let key = (saved.user.clone(), saved.name.clone());
            if bindings.insert(key, saved.record).is_some() {
                return Err(FunctionTickDriverCheckpointError::DuplicateBinding {
                    user: saved.user,
                    name: saved.name,
                });
            }
        }
        Ok(Self {
            host: FunctionHost::from_checkpoint(limits, host, modules)?,
            bindings,
            strike_limit,
        })
    }

    /// Set the strike limit; 0 is read as 1, so one strike suspends.
    pub fn set_strike_limit(&mut self, limit: u32) {
        self.strike_limit = limit.max(1);
    }

    /// The host the mapping drives.
    #[must_use]
    pub const fn host(&self) -> &FunctionHost {
        &self.host
    }

    /// The host, mutably: publishing, expectations and budgets go through
    /// it.
    #[must_use]
    pub const fn host_mut(&mut self) -> &mut FunctionHost {
        &mut self.host
    }

    /// Add (user, name) to the binding set from the next tick on. Binding
    /// an already bound binding keeps its record.
    pub fn bind(&mut self, user: &str, name: &str) {
        self.bindings
            .entry((user.to_owned(), name.to_owned()))
            .or_default();
    }

    /// Remove (user, name) from the binding set; `false` when it was not
    /// bound.
    pub fn unbind(&mut self, user: &str, name: &str) -> bool {
        self.bindings
            .remove(&(user.to_owned(), name.to_owned()))
            .is_some()
    }

    /// Lift a suspension and clear the strikes; `false` when the binding is
    /// not bound.
    pub fn resume(&mut self, user: &str, name: &str) -> bool {
        let Some(record) = self.bindings.get_mut(&(user.to_owned(), name.to_owned())) else {
            return false;
        };
        *record = BindingRecord::default();
        true
    }

    /// The strike record of a bound binding.
    #[must_use]
    pub fn record(&self, user: &str, name: &str) -> Option<BindingRecord> {
        self.bindings
            .get(&(user.to_owned(), name.to_owned()))
            .copied()
    }

    /// Run tick `tick` (#5967 §2). `view` projects the tick view for one
    /// (user, binding name); it is asked only for bindings that will be
    /// invoked, in mapping order.
    pub fn step(
        &mut self,
        tick: u64,
        mut view: impl FnMut(&str, &str) -> Vec<u8>,
    ) -> FunctionTickLog {
        let boundaries = self.host.tick();
        for boundary in &boundaries {
            if matches!(boundary.outcome, BoundaryOutcome::Activated { .. })
                && let Some(record) = self
                    .bindings
                    .get_mut(&(boundary.user.clone(), boundary.name.clone()))
            {
                *record = BindingRecord::default();
            }
        }
        let mut order: Vec<(String, String)> = self.bindings.keys().cloned().collect();
        let start = rotation_start(tick, order.len());
        order.rotate_left(start);
        let bindings = order
            .into_iter()
            .map(|(user, name)| self.turn(user, name, &mut view))
            .collect();
        FunctionTickLog {
            tick,
            boundaries,
            bindings,
        }
    }

    /// One bound binding's turn.
    fn turn(
        &mut self,
        user: String,
        name: String,
        view: &mut impl FnMut(&str, &str) -> Vec<u8>,
    ) -> BindingTick {
        let key = (user, name);
        let record = self.bindings.get(&key).copied().unwrap_or_default();
        let (user, name) = key;
        let before = self.host.tick_fuel(&user, &name);
        let (row, intent) = if record.suspended {
            (OutcomeRow::Suspended, TickIntent::Default)
        } else {
            let input = view(&user, &name);
            let outcome = self.host.call(&user, &name, &input);
            let row = OutcomeRow::of(&outcome);
            let intent = match outcome {
                CallOutcome::Returned { output, .. } => TickIntent::Returned(output),
                _ => TickIntent::Default,
            };
            (row, intent)
        };
        let fuel = self.host.tick_fuel(&user, &name).saturating_sub(before);
        let limit = self.strike_limit;
        let key = (user, name);
        let record = self.bindings.entry(key.clone()).or_default();
        match row.strike() {
            Some(true) => {
                record.strikes = record.strikes.saturating_add(1);
                record.suspended |= record.strikes >= limit;
            }
            Some(false) => record.strikes = 0,
            None => {}
        }
        let (user, name) = key;
        BindingTick {
            user,
            name,
            row,
            intent,
            fuel,
            strikes: record.strikes,
            suspended: record.suspended,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::sandbox::SandboxLimits;
    use crate::world_compile::FunctionBinding;
    use crate::world_function_host::tests::{Fault, artifact, counter, named_interface};

    const NAME: &str = "counter";

    /// Expect, publish and activate `module` as (user, NAME), and bind it.
    fn deploy(driver: &mut FunctionTickDriver, user: &str, module: Vec<u8>) {
        let interface = named_interface(NAME, "counter-u32");
        let host = driver.host_mut();
        if host.registry().expectation(user, NAME).is_none() {
            let _ = host.set_expectation(user, FunctionBinding::expecting(&interface));
        }
        host.publish(user, NAME, &artifact(interface, module), 0)
            .unwrap();
        let _ = host.tick_boundary(user, NAME);
        driver.bind(user, NAME);
    }

    fn driver() -> FunctionTickDriver {
        FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()))
    }

    fn counter_of(intent: &TickIntent) -> u32 {
        let TickIntent::Returned(bytes) = intent else {
            panic!("expected a returned intent, got {intent:?}");
        };
        u32::from_le_bytes(bytes.as_slice().try_into().expect("a 4-byte counter"))
    }

    fn users(log: &FunctionTickLog) -> Vec<&str> {
        log.bindings.iter().map(|tick| tick.user.as_str()).collect()
    }

    #[test]
    fn each_bound_binding_gets_its_view_in_the_rotating_order() {
        // Oracle: #5967 §2 — the order is the sorted binding set rotated by
        // the tick; each binding is invoked with its own view and returns
        // exactly one intent.
        let mut driver = driver();
        for user in ["carol", "alice", "bob"] {
            deploy(&mut driver, user, counter(1, Fault::UseInputByte));
        }
        let views = BTreeMap::from([("alice", 10_u8), ("bob", 20), ("carol", 30)]);
        let mut asked = Vec::new();
        let log = driver.step(1, |user, name| {
            assert_eq!(name, NAME);
            asked.push(user.to_owned());
            vec![views[user]]
        });
        assert_eq!(users(&log), ["bob", "carol", "alice"]);
        assert_eq!(asked, ["bob", "carol", "alice"]);
        for tick in &log.bindings {
            assert_eq!(tick.row, OutcomeRow::Success { version: 1 });
            assert_eq!(
                counter_of(&tick.intent),
                u32::from(views[tick.user.as_str()]) + 1
            );
            assert!(tick.fuel > 0);
            assert_eq!(tick.strikes, 0);
        }
        let log = driver.step(2, |user, _| vec![views[user]]);
        assert_eq!(users(&log), ["carol", "alice", "bob"]);
        assert_eq!(counter_of(&log.bindings[1].intent), 22);
    }

    #[test]
    fn a_failing_binding_takes_the_default_intent_and_is_suspended_at_the_limit() {
        // Oracle: #5967 §3 — a crash yields the default intent and a strike;
        // the other bindings still return; at the limit the binding is
        // suspended and no longer invoked.
        let mut driver = driver();
        deploy(&mut driver, "alice", counter(1, Fault::Healthy));
        deploy(&mut driver, "bob", counter(1, Fault::UpdateTraps));
        let mut invoked = Vec::new();
        for tick in 0..3 {
            let log = driver.step(tick, |user, _| {
                invoked.push(user.to_owned());
                b"tick".to_vec()
            });
            let bob = log.bindings.iter().find(|t| t.user == "bob").unwrap();
            assert!(
                matches!(bob.row, OutcomeRow::Crash { version: 1, .. }),
                "{bob:?}"
            );
            assert_eq!(bob.intent, TickIntent::Default);
            assert_eq!(bob.strikes, u32::try_from(tick).unwrap() + 1);
            let alice = log.bindings.iter().find(|t| t.user == "alice").unwrap();
            assert_eq!(counter_of(&alice.intent), u32::try_from(tick).unwrap() + 1);
        }
        assert_eq!(
            driver.record("bob", NAME),
            Some(BindingRecord {
                strikes: 3,
                suspended: true
            })
        );
        invoked.clear();
        let log = driver.step(3, |user, _| {
            invoked.push(user.to_owned());
            b"tick".to_vec()
        });
        assert_eq!(invoked, ["alice"]);
        let bob = log.bindings.iter().find(|t| t.user == "bob").unwrap();
        assert_eq!(bob.row, OutcomeRow::Suspended);
        assert_eq!(bob.intent, TickIntent::Default);
        assert_eq!(bob.fuel, 0);

        assert!(driver.resume("bob", NAME));
        assert_eq!(driver.record("bob", NAME), Some(BindingRecord::default()));
        assert!(!driver.resume("dave", NAME));
    }

    #[test]
    fn function_tick_checkpoint_preserves_binding_state() {
        // Oracle: design #5964 §3.2 and §4 — a host checkpoint must carry
        // the mapper's strike/suspension record along with FunctionHost's
        // active version, so a restart does not re-enable a suspended user
        // function.
        let mut driver = driver();
        driver.set_strike_limit(1);
        let module = counter(1, Fault::UpdateTraps);
        deploy(&mut driver, "alice", module.clone());
        let log = driver.step(0, |_, _| b"tick".to_vec());
        assert!(log.bindings[0].suspended);
        let record = driver.record("alice", NAME).unwrap();

        // The host checkpoint is serialized with the mapping state and
        // strike policy; restore must not re-enable the suspended binding.
        let module_hash = crate::world_cache::artifact_hash(&module);
        let json = serde_json::to_vec(&driver.checkpoint()).unwrap();
        let checkpoint: FunctionTickDriverCheckpoint = serde_json::from_slice(&json).unwrap();
        assert_eq!(checkpoint, driver.checkpoint());
        let mut restored =
            FunctionTickDriver::from_checkpoint(SandboxLimits::default(), checkpoint, |hash| {
                (hash == module_hash).then(|| module.clone())
            })
            .unwrap();
        assert_eq!(restored.record("alice", NAME), Some(record));
        let log = restored.step(1, |_, _| b"tick".to_vec());
        assert_eq!(log.bindings[0].row, OutcomeRow::Suspended);
        assert_eq!(log.bindings[0].fuel, 0);
    }

    #[test]
    fn a_new_version_lifts_a_suspension() {
        // Oracle: #5967 §3 — suspension lasts until the user switches or
        // repairs the function; a version that activates is that repair.
        let mut driver = driver();
        driver.set_strike_limit(1);
        deploy(&mut driver, "bob", counter(1, Fault::UpdateTraps));
        let log = driver.step(0, |_, _| b"tick".to_vec());
        assert!(log.bindings[0].suspended);
        let interface = named_interface(NAME, "counter-u32");
        driver
            .host_mut()
            .publish(
                "bob",
                NAME,
                &artifact(interface, counter(1, Fault::Healthy)),
                0,
            )
            .unwrap();
        let log = driver.step(1, |_, _| b"tick".to_vec());
        assert!(matches!(
            log.boundaries[0].outcome,
            BoundaryOutcome::Activated { version: 2, .. }
        ));
        assert_eq!(log.bindings[0].row, OutcomeRow::Success { version: 2 });
        assert!(!log.bindings[0].suspended);
    }

    #[test]
    fn rows_outside_the_users_control_leave_strikes_alone() {
        // Oracle: #5967 §3 — an unpublished binding, a refused input and an
        // exhausted world budget are not the user's fault: default intent,
        // no strike.
        let mut driver = driver();
        driver.bind("nobody", NAME);
        deploy(&mut driver, "alice", counter(1, Fault::Healthy));
        let oversized = vec![0; SandboxLimits::default().message_bytes + 1];
        let log = driver.step(0, |user, _| {
            if user == "alice" {
                oversized.clone()
            } else {
                Vec::new()
            }
        });
        let rows: Vec<_> = log.bindings.iter().map(|t| (&t.row, t.strikes)).collect();
        assert!(
            matches!(rows[0], (OutcomeRow::InputRefused { version: 1, .. }, 0)),
            "{rows:?}"
        );
        assert_eq!(rows[1], (&OutcomeRow::NotPublished, 0));

        driver
            .host_mut()
            .set_tick_budget(crate::world_function_host::TickBudget {
                world: 0,
                per_function: u64::MAX,
            });
        let log = driver.step(2, |_, _| b"tick".to_vec());
        let alice = log.bindings.iter().find(|t| t.user == "alice").unwrap();
        assert_eq!(
            alice.row,
            OutcomeRow::BudgetExhausted {
                scope: BudgetScope::World
            }
        );
        assert_eq!(alice.strikes, 0);
        assert!(driver.unbind("nobody", NAME));
        assert!(!driver.unbind("nobody", NAME));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use super::*;
    use proptest::prelude::*;

    fn ident_strategy() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9_-]{0,11}"
    }

    proptest! {
        #[test]
        fn step_orders_bindings_by_sorted_key_rotated_by_tick(
            pairs in prop::collection::btree_set((ident_strategy(), ident_strategy()), 0..=8),
            tick in any::<u64>(),
        ) {
            let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
            for (user, name) in &pairs {
                driver.bind(user, name);
            }

            let mut asked = Vec::new();
            let log = driver.step(tick, |user, name| {
                asked.push((user.to_owned(), name.to_owned()));
                Vec::new()
            });

            let mut expected: Vec<(String, String)> = pairs.into_iter().collect();
            let start = rotation_start(tick, expected.len());
            expected.rotate_left(start);

            let observed: Vec<(String, String)> = log
                .bindings
                .iter()
                .map(|b| (b.user.clone(), b.name.clone()))
                .collect();

            prop_assert_eq!(log.tick, tick);
            prop_assert_eq!(observed, expected.clone());
            prop_assert_eq!(asked, expected);
            for entry in &log.bindings {
                prop_assert_eq!(&entry.row, &OutcomeRow::NotPublished);
                prop_assert_eq!(&entry.intent, &TickIntent::Default);
                prop_assert_eq!(entry.fuel, 0);
                prop_assert_eq!(entry.strikes, 0);
                prop_assert!(!entry.suspended);
            }
        }

        #[test]
        fn bind_unbind_resume_and_strike_limit_invariants(
            user in ident_strategy(),
            name in ident_strategy(),
            limit in any::<u32>(),
        ) {
            let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
            driver.set_strike_limit(limit);
            prop_assert_eq!(driver.checkpoint().strike_limit, limit.max(1));

            prop_assert_eq!(driver.record(&user, &name), None);
            prop_assert!(!driver.resume(&user, &name));
            prop_assert!(!driver.unbind(&user, &name));

            driver.bind(&user, &name);
            driver.bind(&user, &name);
            prop_assert_eq!(driver.record(&user, &name), Some(BindingRecord::default()));
            prop_assert!(driver.resume(&user, &name));
            prop_assert!(driver.unbind(&user, &name));
            prop_assert!(!driver.unbind(&user, &name));
            prop_assert_eq!(driver.record(&user, &name), None);
        }

        #[test]
        fn checkpoint_json_roundtrip_and_validation_guards(
            pairs in prop::collection::btree_set((ident_strategy(), ident_strategy()), 1..=6),
            limit in 1_u32..=100,
        ) {
            let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
            driver.set_strike_limit(limit);
            for (user, name) in &pairs {
                driver.bind(user, name);
            }

            let checkpoint = driver.checkpoint();
            let encoded = serde_json::to_vec(&checkpoint).unwrap();
            let decoded: FunctionTickDriverCheckpoint = serde_json::from_slice(&encoded).unwrap();
            prop_assert_eq!(&decoded, &checkpoint);

            let restored = FunctionTickDriver::from_checkpoint(
                SandboxLimits::default(),
                decoded.clone(),
                |_| None,
            )
            .unwrap();
            prop_assert_eq!(restored.checkpoint(), checkpoint);

            let mut zero_limit = decoded.clone();
            zero_limit.strike_limit = 0;
            let zero_err = FunctionTickDriver::from_checkpoint(
                SandboxLimits::default(),
                zero_limit,
                |_| None,
            );
            prop_assert!(matches!(
                zero_err,
                Err(FunctionTickDriverCheckpointError::ZeroStrikeLimit)
            ));

            let mut dup = decoded;
            let first = dup.bindings[0].clone();
            dup.bindings.push(first.clone());
            let dup_err = FunctionTickDriver::from_checkpoint(
                SandboxLimits::default(),
                dup,
                |_| None,
            );
            let rejected_duplicate = matches!(
                dup_err,
                Err(FunctionTickDriverCheckpointError::DuplicateBinding { user, name })
                    if user == first.user && name == first.name
            );
            prop_assert!(rejected_duplicate);
        }

        #[test]
        fn outcome_row_strike_classification_is_consistent(
            version in any::<u64>(),
            msg in "[a-z ]{0,24}",
        ) {
            prop_assert_eq!(OutcomeRow::Success { version }.strike(), Some(false));
            prop_assert_eq!(
                OutcomeRow::FuelExhausted {
                    version,
                    message: msg.clone(),
                }
                .strike(),
                Some(true)
            );
            prop_assert_eq!(
                OutcomeRow::Crash {
                    version,
                    message: msg.clone(),
                }
                .strike(),
                Some(true)
            );
            prop_assert_eq!(OutcomeRow::AwaitingRecovery { version }.strike(), Some(true));
            prop_assert_eq!(
                OutcomeRow::InputRefused {
                    version,
                    message: msg,
                }
                .strike(),
                None
            );
            prop_assert_eq!(
                OutcomeRow::BudgetExhausted {
                    scope: BudgetScope::World,
                }
                .strike(),
                None
            );
            prop_assert_eq!(OutcomeRow::NotPublished.strike(), None);
            prop_assert_eq!(OutcomeRow::Suspended.strike(), None);
        }
    }
}
