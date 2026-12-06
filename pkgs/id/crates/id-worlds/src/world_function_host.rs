//! Per-function Wasm instances behind the publish/swap state machine, and
//! the call path into them (design #5964 §3.1 to §3.3, §4).
//!
//! [`FunctionHost`] is the host half of [`FunctionRegistry`]: it owns one
//! [`WorldInstance`] per active function version and at most one per
//! pending candidate, does the real instantiation, init and state handoff
//! through `sandbox.rs`, and reports the outcomes to the registry it owns.
//! All registry changes go through the host, so the instances it holds
//! always match the registry's active and pending versions.
//!
//! - [`FunctionHost::publish`] checks the candidate against the binding
//!   expectation first; a refused candidate is recorded and never
//!   instantiated. Otherwise the module is compiled and instantiated fresh
//!   and its init runs (§3.1 step 1). A compile, instantiation or init
//!   failure is reported as [`InstantiateOutcome::Trapped`]; on success
//!   the fresh instance is kept as the pending candidate's instance,
//!   replacing (and dropping) the instance of any candidate it superseded.
//! - [`FunctionHost::tick_boundary`] promotes the candidate (§3.2). When a
//!   version is already active, the host snapshots the old instance
//!   (`plaza_snapshot`) and restores the blob into the candidate
//!   (`plaza_restore`, §3.3). On activation the candidate instance becomes
//!   the active one and the old instance is dropped; a failed snapshot or
//!   restore rejects the swap, the candidate instance is dropped and the
//!   old version stays active with its state.
//! - An old version that exports no snapshot/restore pair holds no state
//!   the host can hand over, so the candidate keeps its fresh init. A
//!   candidate that cannot restore a blob the old version produced is
//!   rejected: state is never dropped silently.
//! - [`FunctionHost::call`] resolves (user, name) to the active version's
//!   instance and runs one call on it: the input is the guest's update
//!   event, the output its view after the update, and the call ends with a
//!   state snapshot that becomes the version's last good state. A pending
//!   candidate is never called (§1.2: discovery is by the mapping).
//! - Crash recovery (§4): a call that traps or exhausts its fuel loses its
//!   turn, its instance is discarded and the crash is recorded
//!   ([`FunctionHost::crashes`]). The function answers
//!   [`CallOutcome::AwaitingRecovery`] for the rest of the tick; at the
//!   next tick boundary the host re-instantiates the same version from its
//!   artifact and restores its last good snapshot
//!   ([`FunctionHost::recoveries`]). The mapping never moves on a crash:
//!   the world and every other function continue.
//! - The world's per-tick fuel ceiling (§4 "Hang", #5962) is enforced over
//!   per-function budgets, not as a common pot: every call runs on its own
//!   instance's fuel, and a call is admitted only when its whole budget
//!   ([`FunctionHost::call_allowance`]) fits in both what remains of its
//!   function's per-tick budget and what remains of the world's ceiling
//!   ([`TickBudget`]). The fuel a call actually spends is charged to both.
//!   [`FunctionHost::tick`] resets the accounting.
//!
//! In-flight calls (§3.2): calls are synchronous here, and both a swap and
//! a recovery need the host mutably, so neither can happen while a call
//! runs. A call in flight at a boundary therefore always finishes on the
//! old instance, and the old instance is dropped only after it returned;
//! there is no in-flight drain to build.
//!
//! Isolation (§4): every function version runs in its own Wasmtime store,
//! built from the artifact's own module bytes under the host's per-function
//! [`SandboxLimits`], so each instance has its own fuel budget and memory
//! limit per guest call; no function shares a store or a fuel pool with
//! another function.
//!
//! Persistence (§3.2, §4): [`FunctionHost::checkpoint`] writes the
//! registry, every held version's coordinates and last good state, the
//! per-function budgets and the crash and recovery logs as one
//! serializable [`FunctionHostCheckpoint`]. Module bytes are not in it:
//! they are content-addressed, and [`FunctionHost::from_checkpoint`] asks
//! the caller for each module by its hash, checks the bytes against it,
//! and re-instantiates every version from its artifact and last good
//! state, the same path crash recovery takes. A version that cannot be
//! re-instantiated comes back awaiting recovery, so the next tick
//! boundary retries it and logs the attempt. Per-tick fuel accounting
//! and the pure-call memo are not checkpointed: a host is restored at a
//! tick boundary, and the memo is re-enabled by its caller.
//!
//! Not here, and arriving with later slices: the #5967 mapping integration
//! (resolving a world's call sites through the per-user mapping into this
//! host).

use std::collections::{BTreeMap, BTreeSet};

use crate::sandbox::{GuestCall, Sandbox, SandboxLimits, WorldInstance};
use crate::world_cache::CacheScope;
use crate::world_compile::{FunctionArtifact, FunctionBinding, check_activation};
use crate::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, PublishAccepted, RejectionReason,
    RestoreOutcome, Swap, Version,
};
use crate::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStats, MemoValue, PureCallMemo, content_hash,
};

/// Actor-local undo record; never persisted or exposed to source submitters.
#[derive(Debug)]
pub(crate) struct PublicationRollback {
    registry: FunctionRegistry,
    pending: Option<Loaded>,
}

/// The participant a call's input is delivered as: a function call has no
/// connection behind it, so every call is the host's own event.
const CALL_PARTICIPANT: u64 = 0;

/// Guest calls one [`FunctionHost::call`] makes, each under the
/// per-guest-call fuel limit: the update, the view and the state snapshot.
pub const GUEST_CALLS_PER_CALL: u64 = 3;

/// The world's per-tick fuel budget over its functions (design #5964 §4,
/// #5962).
///
/// A ceiling, not a shared pot: a call is admitted only when its whole
/// budget fits in what remains of both its function's own per-tick budget
/// and the world's ceiling, so one function can never spend another's
/// budget, and a spinning function burns at most one call's budget before
/// it is out until the next tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TickBudget {
    /// Fuel all functions together may spend in one tick.
    pub world: u64,
    /// Fuel any one function may spend in one tick.
    pub per_function: u64,
}

impl TickBudget {
    /// No per-tick limit beyond each call's own fuel budget.
    pub const UNBOUNDED: Self = Self {
        world: u64::MAX,
        per_function: u64::MAX,
    };
}

impl Default for TickBudget {
    fn default() -> Self {
        Self::UNBOUNDED
    }
}

/// Which per-tick budget refused a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetScope {
    /// The called function's own per-tick budget.
    Function,
    /// The world's per-tick ceiling.
    World,
}

/// How a call crashed (design #5964 §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CrashKind {
    /// The guest trapped.
    Trap,
    /// The guest spent its whole per-guest-call fuel: a hang bounded by
    /// fuel, handled like a trap.
    FuelExhausted,
}

/// One recorded crash of an active function version.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Crash {
    /// The version whose instance crashed.
    pub version: Version,
    /// The guest call that failed.
    pub call: GuestCall,
    /// Trap or fuel exhaustion.
    pub kind: CrashKind,
    /// The failure, as the sandbox reported it.
    pub message: String,
    /// Fuel the crashing call spent, all its guest calls together.
    pub fuel: u64,
}

/// What re-instantiating a crashed version did.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RecoveryOutcome {
    /// A fresh instance of the same version serves the function again.
    Recovered {
        /// Whether a last good snapshot was restored into it; `false`
        /// when the version exports no snapshot/restore pair, so the fresh
        /// instance keeps its init.
        restored: bool,
    },
    /// Instantiation, init or the restore failed; the function stays
    /// crashed and recovery runs again at the next tick boundary.
    Failed {
        /// The failure, as the sandbox reported it.
        message: String,
    },
}

/// One recovery attempt at a tick boundary.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Recovery {
    /// The version re-instantiated.
    pub version: Version,
    /// What happened.
    pub outcome: RecoveryOutcome,
}

/// What one [`FunctionHost::call`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallOutcome {
    /// The call ran: its update is committed and its state snapshot is the
    /// version's last good state.
    Returned {
        /// The version that served the call.
        version: Version,
        /// The function's view after the update.
        output: Vec<u8>,
        /// Fuel the call spent, all its guest calls together.
        fuel: u64,
    },
    /// The call trapped and lost its turn; the instance was discarded and
    /// the crash recorded.
    Trapped {
        /// The version that crashed.
        version: Version,
        /// The trap, as the sandbox reported it.
        message: String,
    },
    /// The call exhausted its fuel and lost its turn; handled like a trap.
    FuelExhausted {
        /// The version that crashed.
        version: Version,
        /// The failure, as the sandbox reported it.
        message: String,
    },
    /// The sandbox refused the input before the guest ran (for example an
    /// oversized input); the instance and its state are untouched.
    Refused {
        /// The active version.
        version: Version,
        /// Why.
        message: String,
    },
    /// The active version crashed earlier and waits for the next tick
    /// boundary to be re-instantiated; nothing ran.
    AwaitingRecovery {
        /// The crashed version.
        version: Version,
    },
    /// The call's budget does not fit in what remains of a per-tick
    /// budget; nothing ran and nothing was charged.
    TickBudgetExhausted {
        /// The budget that refused it.
        scope: BudgetScope,
        /// The call's whole budget, [`FunctionHost::call_allowance`].
        needed: u64,
        /// What remained of that budget this tick.
        remaining: u64,
    },
    /// (user, name) has no active version.
    NotPublished,
}

/// What [`FunctionHost::tick`] did for one binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingBoundary {
    /// The publishing user.
    pub user: String,
    /// The binding name.
    pub name: String,
    /// The binding's tick boundary.
    pub outcome: BoundaryOutcome,
    /// Fuel the boundary's own work spent (recovery, the old version's
    /// snapshot and the new version's restore), charged to this tick.
    pub fuel: u64,
}

/// One mapped binding invocation the world selected for a tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionInvocation {
    /// The user whose binding is called.
    pub user: String,
    /// The binding name within that user's mapping.
    pub name: String,
    /// The world-projected input supplied to the function for this tick.
    pub input: Vec<u8>,
}

/// One call outcome in the deterministic order the world tick executed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledFunctionCall {
    /// The user whose binding was called.
    pub user: String,
    /// The binding name.
    pub name: String,
    /// The host's call result, including its output or isolated failure.
    pub outcome: CallOutcome,
}

/// Boundary activations/recoveries and mapped calls for one world tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionTickOutcome {
    /// The pending swaps and crash recoveries applied before invocation.
    pub boundaries: Vec<BindingBoundary>,
    /// One result per supplied binding, in deterministic rotated order.
    pub calls: Vec<ScheduledFunctionCall>,
}

/// A caller supplied a binding more than once in one tick.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FunctionTickError {
    /// A binding must contribute at most one outcome in a tick.
    #[error("duplicate invocation for user {user:?}, binding {name:?}")]
    DuplicateBinding {
        /// The duplicated user.
        user: String,
        /// The duplicated binding name.
        name: String,
    },
}

/// Sort the frozen binding set and rotate its start by the tick number.
/// This is the #5967 mapping model's fairness oracle: the same tick and
/// binding set always produce the same order, and budget cuts move through
/// the set instead of always falling on the same final bindings.
fn scheduled_invocations(
    mut invocations: Vec<FunctionInvocation>,
    tick_id: u64,
) -> Vec<FunctionInvocation> {
    invocations.sort_by(|left, right| (&left.user, &left.name).cmp(&(&right.user, &right.name)));
    let start = rotation_start(tick_id, invocations.len());
    invocations.rotate_left(start);
    invocations
}

/// Where tick `tick_id`'s rotation starts in a sorted binding set of `len`
/// entries: `tick_id mod len`, or 0 for an empty set.
pub(crate) fn rotation_start(tick_id: u64, len: usize) -> usize {
    let Ok(len64) = u64::try_from(len) else {
        return 0;
    };
    if len64 == 0 {
        return 0;
    }
    usize::try_from(tick_id % len64).unwrap_or(0)
}

/// One function version the host holds: its artifact's module and seed,
/// so it can be re-instantiated, its instance, and its last good state.
struct Loaded {
    version: Version,
    module: Vec<u8>,
    /// Content hash of `module` (the artifact hash the memo keys on),
    /// from the published artifact.
    module_hash: String,
    /// Interface hash of the published artifact, the memo's second
    /// key component.
    interface_hash: String,
    /// Whether the published artifact's interface grants no
    /// capability at all — one half of memo eligibility (#18747); the
    /// other half (a certified-pure used-capability scan) is attested
    /// per binding through [`FunctionHost::certify_memo_pure`].
    granted_empty: bool,
    seed: u64,
    /// `None` once a call crashed it, until a tick boundary recovers it.
    instance: Option<WorldInstance>,
    /// The state blob after the version's last successful call, or the
    /// blob handed over when it activated; `None` while its fresh init is
    /// its last good state, or when it exports no snapshot/restore pair.
    last_good: Option<Vec<u8>>,
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loaded")
            .field("version", &self.version)
            .field("seed", &self.seed)
            .field("instance", &self.instance)
            .field("last_good", &self.last_good.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

/// The instances and per-function records held for one (user, binding
/// name).
#[derive(Debug, Default)]
struct Instances {
    /// The active version.
    active: Option<Loaded>,
    /// The pending candidate, freshly initialized.
    pending: Option<Loaded>,
    /// Fuel this binding spent this tick: its calls and its boundary work.
    tick_fuel: u64,
    /// Fuel this binding's last tick boundary spent.
    boundary_fuel: u64,
    /// This binding's own per-tick budget, replacing
    /// [`TickBudget::per_function`] when set.
    budget: Option<u64>,
    /// Every crash, oldest first.
    crashes: Vec<Crash>,
    /// Every recovery attempt, oldest first.
    recoveries: Vec<Recovery>,
}

/// The host's pure-call memo wiring (#18747): the shared memo store,
/// the engine-configuration and hardware-class names its keys carry
/// (until #18745 pins Wasm determinism), the scope new entries are
/// stored at, and the bindings a caller has attested as certified
/// pure from the used-capability scan. A binding is memoised only
/// when it is attested here *and* its active artifact's interface
/// grants nothing — both halves of [`MemoEligibility`], checked from
/// the host's own records at call time.
#[derive(Debug)]
struct MemoHost {
    store: PureCallMemo,
    engine_config: String,
    hardware_class: String,
    scope: CacheScope,
    certified_pure: BTreeSet<(String, String)>,
}

/// Per-function instances driving a [`FunctionRegistry`] with real
/// outcomes (design #5964 §3, §4).
#[derive(Debug)]
pub struct FunctionHost {
    limits: SandboxLimits,
    tick_budget: TickBudget,
    world_tick_fuel: u64,
    registry: FunctionRegistry,
    instances: BTreeMap<String, BTreeMap<String, Instances>>,
    memo: Option<MemoHost>,
}

impl FunctionHost {
    /// An empty host whose function instances each run under `limits`,
    /// with no per-tick limit ([`TickBudget::UNBOUNDED`]).
    ///
    /// The limits apply per instance and per guest call: every function
    /// version gets its own store, so one function's fuel and memory are
    /// never another's.
    #[must_use]
    pub const fn new(limits: SandboxLimits) -> Self {
        Self {
            limits,
            tick_budget: TickBudget::UNBOUNDED,
            world_tick_fuel: 0,
            registry: FunctionRegistry::new(),
            instances: BTreeMap::new(),
            memo: None,
        }
    }

    /// Enable the pure-call memo (#18747) on this host: calls of
    /// certified-pure, zero-grant bindings are served from `store`
    /// when their key hits, and their results are stored at `scope`
    /// after a real call. `engine_config` and `hardware_class` are
    /// key components until #18745 pins Wasm determinism, so a value
    /// is reused only where it would compute identically. Memoisation
    /// is off until this is called, and per binding until
    /// [`Self::certify_memo_pure`] attests its scan.
    pub fn enable_memo(
        &mut self,
        store: PureCallMemo,
        engine_config: String,
        hardware_class: String,
        scope: CacheScope,
    ) {
        self.memo = Some(MemoHost {
            store,
            engine_config,
            hardware_class,
            scope,
            certified_pure: BTreeSet::new(),
        });
    }

    /// Attest that (user, name)'s used-capability scan is certified
    /// pure (the [`id_caps::used_caps`] scan: certified, reaching no
    /// impure capability). This is the scan half of memo eligibility;
    /// the host itself enforces the zero-grant half from the active
    /// artifact's interface descriptor, so a binding that gains a
    /// grant stops being memoised at its next publish with no action
    /// needed here.
    pub fn certify_memo_pure(&mut self, user: &str, name: &str) {
        if let Some(memo) = &mut self.memo {
            memo.certified_pure
                .insert((user.to_owned(), name.to_owned()));
        }
    }

    /// The memo's counters, when memoisation is enabled.
    #[must_use]
    pub fn memo_stats(&self) -> Option<MemoStats> {
        self.memo.as_ref().map(|memo| memo.store.stats())
    }

    /// The per-function limits every new instance runs under.
    #[must_use]
    pub const fn limits(&self) -> SandboxLimits {
        self.limits
    }

    /// The per-tick budgets calls are admitted against.
    #[must_use]
    pub const fn tick_budget(&self) -> TickBudget {
        self.tick_budget
    }

    /// Replace the per-tick budgets. Fuel already spent this tick stays
    /// charged; the new budgets apply from the next call on.
    pub const fn set_tick_budget(&mut self, budget: TickBudget) {
        self.tick_budget = budget;
    }

    /// One call's whole fuel budget: [`GUEST_CALLS_PER_CALL`] guest calls,
    /// each under the per-guest-call fuel limit. A call is admitted only
    /// when this much fits in what remains of the per-tick budgets.
    #[must_use]
    pub const fn call_allowance(&self) -> u64 {
        self.limits.fuel.saturating_mul(GUEST_CALLS_PER_CALL)
    }

    /// Fuel all functions' calls spent this tick.
    #[must_use]
    pub const fn world_tick_fuel(&self) -> u64 {
        self.world_tick_fuel
    }

    /// Fuel (user, name)'s calls spent this tick.
    #[must_use]
    pub fn tick_fuel(&self, user: &str, name: &str) -> u64 {
        self.slot(user, name).map_or(0, |slot| slot.tick_fuel)
    }

    /// Fuel (user, name)'s last tick boundary spent on recovery and on
    /// the snapshot and restore of a swap.
    #[must_use]
    pub fn boundary_fuel(&self, user: &str, name: &str) -> u64 {
        self.slot(user, name).map_or(0, |slot| slot.boundary_fuel)
    }

    /// Give (user, name) its own per-tick budget in place of
    /// [`TickBudget::per_function`], or `None` to go back to the shared
    /// per-function budget. The world's ceiling still applies.
    pub fn set_function_budget(&mut self, user: &str, name: &str, budget: Option<u64>) {
        self.slot_mut(user, name).budget = budget;
    }

    /// (user, name)'s per-tick budget: its own when set, otherwise
    /// [`TickBudget::per_function`].
    #[must_use]
    pub fn function_budget(&self, user: &str, name: &str) -> u64 {
        self.slot(user, name)
            .and_then(|slot| slot.budget)
            .unwrap_or(self.tick_budget.per_function)
    }

    /// The publish/swap state the host drives.
    #[must_use]
    pub const fn registry(&self) -> &FunctionRegistry {
        &self.registry
    }

    /// Every recorded crash of (user, name), oldest first.
    #[must_use]
    pub fn crashes(&self, user: &str, name: &str) -> &[Crash] {
        self.slot(user, name)
            .map_or(&[], |slot| slot.crashes.as_slice())
    }

    /// Every recovery attempt for (user, name), oldest first.
    #[must_use]
    pub fn recoveries(&self, user: &str, name: &str) -> &[Recovery] {
        self.slot(user, name)
            .map_or(&[], |slot| slot.recoveries.as_slice())
    }

    /// Whether (user, name)'s active version crashed and waits for the
    /// next tick boundary to be re-instantiated.
    #[must_use]
    pub fn awaiting_recovery(&self, user: &str, name: &str) -> bool {
        self.slot(user, name)
            .and_then(|slot| slot.active.as_ref())
            .is_some_and(|active| active.instance.is_none())
    }

    fn slot(&self, user: &str, name: &str) -> Option<&Instances> {
        self.instances.get(user)?.get(name)
    }

    fn slot_mut(&mut self, user: &str, name: &str) -> &mut Instances {
        self.instances
            .entry(user.to_owned())
            .or_default()
            .entry(name.to_owned())
            .or_default()
    }

    /// Record a new binding expectation for `user` and return its version.
    ///
    /// Forwards to [`FunctionRegistry::set_expectation`]; when the new
    /// expectation drops the pending candidate, its instance is dropped
    /// with it.
    pub fn set_expectation(&mut self, user: &str, binding: FunctionBinding) -> Version {
        let name = binding.function.clone();
        let version = self.registry.set_expectation(user, binding);
        let pending = self
            .registry
            .pending(user, &name)
            .map(|candidate| candidate.version);
        if let Some(slot) = self
            .instances
            .get_mut(user)
            .and_then(|names| names.get_mut(&name))
            && slot.pending.as_ref().map(|loaded| loaded.version) != pending
        {
            slot.pending = None;
        }
        version
    }

    /// Publish a candidate on (user, name) and keep its fresh instance as
    /// the pending candidate's (§3.1).
    ///
    /// A candidate the binding expectation refuses is recorded and never
    /// instantiated. Otherwise the module is compiled under the host's
    /// per-function limits, instantiated with `seed`, and its init runs;
    /// the outcome goes to [`FunctionRegistry::publish`]. On success the
    /// instance becomes the pending candidate's, replacing the instance of
    /// any candidate it superseded; the host keeps the module and seed so
    /// a crash can re-instantiate the version later.
    ///
    /// # Errors
    ///
    /// The registry's [`RejectionReason`]: no expectation, an activation
    /// refusal, or [`RejectionReason::InitTrap`] carrying the compile,
    /// instantiation or init failure. The fresh instance, if any, is
    /// dropped, and the active and pending instances are untouched.
    pub fn publish(
        &mut self,
        user: &str,
        name: &str,
        artifact: &FunctionArtifact,
        seed: u64,
    ) -> Result<PublishAccepted, RejectionReason> {
        let admitted = self
            .registry
            .expectation(user, name)
            .is_some_and(|current| check_activation(&current.binding, artifact).is_ok());
        if !admitted {
            // The registry runs the same expectation and activation check
            // before it reads the outcome, so it records the refusal with
            // its precise reason; the outcome only guarantees the candidate
            // can never be accepted without an instance.
            let skipped = InstantiateOutcome::Trapped {
                message: "not instantiated: the binding expectation refused the candidate"
                    .to_owned(),
            };
            return self.registry.publish(user, name, artifact, skipped);
        }
        let (outcome, instance) = match instantiate(&artifact.module, self.limits, seed) {
            Ok(instance) => (InstantiateOutcome::Ready, Some(instance)),
            Err(error) => (
                InstantiateOutcome::Trapped {
                    message: format!("{error:#}"),
                },
                None,
            ),
        };
        let accepted = self.registry.publish(user, name, artifact, outcome)?;
        self.slot_mut(user, name).pending = instance.map(|instance| Loaded {
            version: accepted.version,
            module: artifact.module.clone(),
            module_hash: artifact.module_hash.clone(),
            interface_hash: artifact.interface_hash.clone(),
            granted_empty: artifact.interface.granted().is_empty(),
            seed,
            instance: Some(instance),
            last_good: None,
        });
        Ok(accepted)
    }

    /// Stage a publication while retaining the previous pending instance for
    /// actor-side durable placement rollback. Active instances are never moved.
    pub(crate) fn stage_publication(
        &mut self,
        user: &str,
        name: &str,
        artifact: &FunctionArtifact,
        seed: u64,
    ) -> Result<(PublishAccepted, PublicationRollback), RejectionReason> {
        let registry = self.registry.clone();
        let pending = self.slot_mut(user, name).pending.take();
        match self.publish(user, name, artifact, seed) {
            Ok(accepted) => Ok((accepted, PublicationRollback { registry, pending })),
            Err(error) => {
                self.slot_mut(user, name).pending = pending;
                Err(error)
            }
        }
    }

    /// Undo only the staged publication, preserving live state and tick fuel.
    pub(crate) fn rollback_publication(
        &mut self,
        user: &str,
        name: &str,
        rollback: PublicationRollback,
    ) {
        self.registry = rollback.registry;
        self.slot_mut(user, name).pending = rollback.pending;
    }

    /// Run the tick boundary for (user, name): crash recovery, then the
    /// real state handoff (§3.2, §3.3, §4).
    ///
    /// A crashed active version is re-instantiated first, from its
    /// artifact, with its last good snapshot restored; the attempt is
    /// recorded in [`Self::recoveries`], and a failed attempt leaves the
    /// version crashed until the next boundary.
    ///
    /// When a version is already active, its instance is snapshotted and
    /// the blob restored into the candidate's instance; a crashed version
    /// that could not be recovered hands over its last good snapshot
    /// instead. On activation the candidate instance becomes the active one
    /// and the old instance is dropped; on a rejected swap the candidate
    /// instance is dropped and the old version stays active with its state.
    /// A snapshot that traps poisons the old instance, so it is discarded
    /// and recorded as a crash, and recovers from its last good state at
    /// the next boundary.
    ///
    /// Calls are synchronous and need the host mutably, so no call is in
    /// flight while this runs: a call that started on the old instance has
    /// already finished on it (§3.2).
    ///
    /// This is one binding's part of the boundary and does not reset the
    /// per-tick accounting; [`Self::tick`] runs the whole world's.
    ///
    /// The boundary's own guest work (re-instantiating and restoring a
    /// crashed version, the old version's snapshot and the new version's
    /// restore) is charged to the binding's and the world's per-tick fuel,
    /// so it counts against the tick that follows the boundary. It is
    /// never refused: a boundary always runs, and calls that no longer
    /// fit in what it left are refused instead.
    #[must_use]
    pub fn tick_boundary(&mut self, user: &str, name: &str) -> BoundaryOutcome {
        let Self {
            limits,
            registry,
            instances,
            world_tick_fuel,
            ..
        } = self;
        let limits = *limits;
        let mut unknown = Instances::default();
        let slot = instances
            .get_mut(user)
            .and_then(|names| names.get_mut(name))
            .unwrap_or(&mut unknown);
        let mut fuel = 0_u64;
        if let Some(active) = slot.active.as_mut()
            && let Some(recovery) = recover(limits, active)
        {
            fuel = fuel.saturating_add(loaded_fuel(Some(active)));
            slot.recoveries.push(recovery);
        }
        let mut candidate = slot.pending.take();
        let mut crashed = None;
        let mut swap_fuel = 0_u64;
        let active = &mut slot.active;
        let outcome = registry.tick_boundary(user, name, |swap| {
            let old_before = loaded_fuel(active.as_ref());
            let new_before = loaded_fuel(candidate.as_ref());
            let (outcome, crash) = hand_over(swap, limits, active.as_mut(), candidate.as_mut());
            let old_spent = crash.as_ref().map_or_else(
                || loaded_fuel(active.as_ref()).saturating_sub(old_before),
                |crash| crash.fuel,
            );
            let new_spent = loaded_fuel(candidate.as_ref()).saturating_sub(new_before);
            swap_fuel = old_spent.saturating_add(new_spent);
            crashed = crash;
            outcome
        });
        fuel = fuel.saturating_add(swap_fuel);
        if let Some(crash) = crashed {
            slot.crashes.push(crash);
        }
        if matches!(outcome, BoundaryOutcome::Activated { .. }) {
            *active = candidate;
        }
        slot.boundary_fuel = fuel;
        slot.tick_fuel = slot.tick_fuel.saturating_add(fuel);
        *world_tick_fuel = world_tick_fuel.saturating_add(fuel);
        outcome
    }

    /// Run the world's tick boundary: reset the per-tick fuel accounting,
    /// then run [`Self::tick_boundary`] for every binding the host holds,
    /// in (user, name) order, recovering crashed versions and promoting
    /// pending candidates.
    pub fn tick(&mut self) -> Vec<BindingBoundary> {
        self.world_tick_fuel = 0;
        let mut bindings = Vec::new();
        for (user, names) in &mut self.instances {
            for (name, slot) in names {
                slot.tick_fuel = 0;
                bindings.push((user.clone(), name.clone()));
            }
        }
        bindings
            .into_iter()
            .map(|(user, name)| {
                let outcome = self.tick_boundary(&user, &name);
                let fuel = self.boundary_fuel(&user, &name);
                BindingBoundary {
                    user,
                    name,
                    outcome,
                    fuel,
                }
            })
            .collect()
    }

    /// Run the mapping for one world tick. This resets the tick's fuel
    /// accounting and applies every pending boundary before calling the
    /// supplied, frozen binding set. Invocations are sorted by `(user,
    /// name)` and rotated by `tick_id`, as specified in #5967 §2 and §6.
    /// The caller supplies each binding's already-projected input and
    /// applies successful outputs through #5968's intent resolution.
    ///
    /// Duplicate `(user, name)` entries are refused before boundaries or
    /// guest calls run, so one binding can never contribute two outcomes
    /// in the same tick.
    pub fn run_tick(
        &mut self,
        tick_id: u64,
        invocations: Vec<FunctionInvocation>,
    ) -> Result<FunctionTickOutcome, FunctionTickError> {
        let mut seen = BTreeSet::new();
        for invocation in &invocations {
            if !seen.insert((invocation.user.clone(), invocation.name.clone())) {
                return Err(FunctionTickError::DuplicateBinding {
                    user: invocation.user.clone(),
                    name: invocation.name.clone(),
                });
            }
        }

        let boundaries = self.tick();
        let calls = scheduled_invocations(invocations, tick_id)
            .into_iter()
            .map(|invocation| ScheduledFunctionCall {
                user: invocation.user.clone(),
                name: invocation.name.clone(),
                outcome: self.call(&invocation.user, &invocation.name, &invocation.input),
            })
            .collect();
        Ok(FunctionTickOutcome { boundaries, calls })
    }

    /// Call (user, name)'s active version with `input` (§3.2, §4).
    ///
    /// The input is delivered as the guest's update event; the output is
    /// the guest's view after the update; then the host snapshots the
    /// state, and that blob becomes the version's last good state. Each of
    /// the three guest calls runs on the function's own instance under the
    /// per-guest-call fuel limit, so the call's own budget is
    /// [`Self::call_allowance`].
    ///
    /// Admission comes first: the call runs only when its whole budget fits
    /// in what remains of the function's per-tick budget and of the world's
    /// per-tick ceiling ([`CallOutcome::TickBudgetExhausted`] otherwise).
    /// The fuel it actually spent is then charged to both, whether it
    /// returned or crashed.
    ///
    /// A trap or fuel exhaustion in any of the three guest calls crashes
    /// the call: it loses its turn (its update is not kept, since recovery
    /// restores the state from before it), the instance is discarded, the
    /// crash is recorded, and the function answers
    /// [`CallOutcome::AwaitingRecovery`] until the next tick boundary
    /// re-instantiates it.
    #[must_use]
    pub fn call(&mut self, user: &str, name: &str, input: &[u8]) -> CallOutcome {
        let allowance = self.call_allowance();
        let Self {
            limits,
            tick_budget,
            world_tick_fuel,
            instances,
            memo,
            ..
        } = self;
        let Some(slot) = instances
            .get_mut(user)
            .and_then(|names| names.get_mut(name))
        else {
            return CallOutcome::NotPublished;
        };
        let Some(active) = slot.active.as_mut() else {
            return CallOutcome::NotPublished;
        };
        let version = active.version;
        // Memo key material (#18747), read before the instance is
        // borrowed: the artifact and interface hashes, the zero-grant
        // flag, and the prior snapshot's hash (the last good state,
        // or the init-state derivation while there is none).
        let memo_material = (
            active.module_hash.clone(),
            active.interface_hash.clone(),
            active.granted_empty,
            active.last_good.as_deref().map_or_else(
                || init_state_hash(&active.module_hash, active.seed),
                content_hash,
            ),
        );
        let Some(instance) = active.instance.as_mut() else {
            return CallOutcome::AwaitingRecovery { version };
        };
        let remaining = slot
            .budget
            .unwrap_or(tick_budget.per_function)
            .saturating_sub(slot.tick_fuel);
        if allowance > remaining {
            return CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::Function,
                needed: allowance,
                remaining,
            };
        }
        let remaining = tick_budget.world.saturating_sub(*world_tick_fuel);
        if allowance > remaining {
            return CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::World,
                needed: allowance,
                remaining,
            };
        }
        // Pure-call memo (#18747): a certified-pure, zero-grant
        // binding whose key hits is served the stored output and next
        // snapshot without running the guest's update, view or
        // snapshot calls — the stored snapshot is restored into the
        // live instance so its state stays the call's result. The
        // eligibility is built from the host's own records (the
        // caller's scan attestation plus the active artifact's
        // grant set); anything else never reaches the memo.
        let mut memo_key: Option<MemoKeyInput> = None;
        if let Some(memo_host) = memo.as_mut() {
            let certified = memo_host
                .certified_pure
                .contains(&(user.to_owned(), name.to_owned()));
            let (artifact_hash, interface_hash, granted_empty, prior_snapshot_hash) =
                &memo_material;
            if certified && *granted_empty {
                let eligibility = MemoEligibility::new(true, Vec::<String>::new());
                let key_input = MemoKeyInput {
                    artifact_hash: artifact_hash.clone(),
                    interface_hash: interface_hash.clone(),
                    prior_snapshot_hash: prior_snapshot_hash.clone(),
                    input_hash: content_hash(input),
                    engine_config: memo_host.engine_config.clone(),
                    hardware_class: memo_host.hardware_class.clone(),
                };
                if let Ok(MemoLookup::Hit { value, .. }) =
                    memo_host.store.lookup(&key_input, user, &eligibility)
                {
                    let before_restore = fuel_total(instance);
                    if instance.restore(&value.next_snapshot).is_ok() {
                        let fuel = fuel_total(instance).saturating_sub(before_restore);
                        slot.tick_fuel = slot.tick_fuel.saturating_add(fuel);
                        *world_tick_fuel = world_tick_fuel.saturating_add(fuel);
                        active.last_good = Some(value.next_snapshot);
                        return CallOutcome::Returned {
                            version,
                            output: value.output,
                            fuel,
                        };
                    }
                    // The stored snapshot would not restore: serve
                    // nothing from the memo and run the call for
                    // real below.
                }
                memo_key = Some(key_input);
            }
        }
        let updates = instance.metrics().get(GuestCall::Update).calls;
        let before = fuel_total(instance);
        let result = run_call(instance, input);
        let fuel = fuel_total(instance).saturating_sub(before);
        slot.tick_fuel = slot.tick_fuel.saturating_add(fuel);
        *world_tick_fuel = world_tick_fuel.saturating_add(fuel);
        match result {
            Ok((output, state)) => {
                // Memoise the result (#18747) when this call was
                // eligible and produced its next snapshot: the value
                // is the output plus that snapshot, under the key
                // derived before the call ran. A call with no
                // snapshot has no next state to serve, so it is
                // never stored.
                if let (Some(key_input), Some(next_snapshot)) = (&memo_key, &state) {
                    if let Some(memo_host) = memo.as_mut() {
                        let eligibility = MemoEligibility::new(true, Vec::<String>::new());
                        let _ = memo_host.store.store(
                            key_input,
                            user,
                            memo_host.scope,
                            &eligibility,
                            &MemoValue {
                                output: output.clone(),
                                next_snapshot: next_snapshot.clone(),
                            },
                        );
                    }
                }
                if let Some(state) = state {
                    active.last_good = Some(state);
                }
                CallOutcome::Returned {
                    version,
                    output,
                    fuel,
                }
            }
            // The update never reached the guest (an oversized input, an
            // unresolvable charge account): nothing ran, nothing changed.
            Err((GuestCall::Update, error))
                if instance.metrics().get(GuestCall::Update).calls == updates =>
            {
                CallOutcome::Refused {
                    version,
                    message: format!("{error:#}"),
                }
            }
            Err((call, error)) => {
                let crash = crash(version, call, instance, *limits, &error, fuel);
                active.instance = None;
                let message = crash.message.clone();
                let outcome = match crash.kind {
                    CrashKind::Trap => CallOutcome::Trapped { version, message },
                    CrashKind::FuelExhausted => CallOutcome::FuelExhausted { version, message },
                };
                slot.crashes.push(crash);
                outcome
            }
        }
    }

    /// The active version's instance of (user, name), if any; `None` while
    /// a crashed version awaits recovery.
    #[must_use]
    pub fn active_instance(&self, user: &str, name: &str) -> Option<&WorldInstance> {
        self.slot(user, name)?.active.as_ref()?.instance.as_ref()
    }

    /// The active version's instance of (user, name), mutably.
    ///
    /// Guest calls made through it bypass [`Self::call`]: they are not
    /// admitted against or charged to the per-tick budgets, and they do not
    /// move the version's last good state.
    #[must_use]
    pub fn active_instance_mut(&mut self, user: &str, name: &str) -> Option<&mut WorldInstance> {
        self.instances
            .get_mut(user)?
            .get_mut(name)?
            .active
            .as_mut()?
            .instance
            .as_mut()
    }

    /// The pending candidate's instance of (user, name), if any.
    #[must_use]
    pub fn pending_instance(&self, user: &str, name: &str) -> Option<&WorldInstance> {
        self.slot(user, name)?.pending.as_ref()?.instance.as_ref()
    }

    /// The host's durable state (§3.2, §4), taken at a tick boundary: the
    /// registry, the per-tick budgets, and every binding's held versions
    /// with their last good states, budgets and logs. Each version's state
    /// is its last good one, so guest calls made through
    /// [`Self::active_instance_mut`] since its last [`Self::call`] are not
    /// in it.
    #[must_use]
    pub fn checkpoint(&self) -> FunctionHostCheckpoint {
        let bindings = self
            .instances
            .iter()
            .flat_map(|(user, names)| {
                names.iter().map(move |(name, held)| BindingCheckpoint {
                    user: user.clone(),
                    name: name.clone(),
                    active: held.active.as_ref().map(VersionCheckpoint::of),
                    pending: held.pending.as_ref().map(VersionCheckpoint::of),
                    budget: held.budget,
                    crashes: held.crashes.clone(),
                    recoveries: held.recoveries.clone(),
                })
            })
            .collect();
        FunctionHostCheckpoint {
            registry: self.registry.clone(),
            tick_budget: self.tick_budget,
            bindings,
        }
    }

    /// The content-addressed module bytes held by active and pending
    /// versions. Durable world storage keeps these beside the checkpoint so
    /// a restart can resolve hashes without relying on the evictable compile
    /// cache.
    pub(crate) fn checkpoint_modules(&self) -> Vec<(String, Vec<u8>)> {
        let mut modules = BTreeMap::new();
        for names in self.instances.values() {
            for held in names.values() {
                for loaded in [held.active.as_ref(), held.pending.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    modules
                        .entry(loaded.module_hash.clone())
                        .or_insert_with(|| loaded.module.clone());
                }
            }
        }
        modules.into_iter().collect()
    }

    /// Rebuild a host from `checkpoint` under `limits`, resolving each
    /// held version's module through `modules` by its content hash. Every
    /// version is re-instantiated from its artifact and its last good state
    /// restored, as crash recovery does; one that cannot be comes back
    /// awaiting recovery. The pure-call memo is off until re-enabled.
    ///
    /// # Errors
    ///
    /// A module the caller cannot supply, bytes that do not hash to their
    /// name, or a held version the checkpoint's registry does not hold
    /// active or pending for its binding.
    pub fn from_checkpoint(
        limits: SandboxLimits,
        checkpoint: FunctionHostCheckpoint,
        mut modules: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, CheckpointError> {
        let FunctionHostCheckpoint {
            registry,
            tick_budget,
            bindings,
        } = checkpoint;
        let mut instances: BTreeMap<String, BTreeMap<String, Instances>> = BTreeMap::new();
        for binding in bindings {
            let registered = [
                (
                    binding.active.as_ref(),
                    registry.resolve(&binding.user, &binding.name),
                ),
                (
                    binding.pending.as_ref(),
                    registry.pending(&binding.user, &binding.name),
                ),
            ];
            for (held, recorded) in registered {
                if let Some(held) = held
                    && recorded.map(|recorded| recorded.version) != Some(held.version)
                {
                    return Err(CheckpointError::VersionMismatch {
                        user: binding.user,
                        name: binding.name,
                        version: held.version,
                    });
                }
            }
            let active = binding
                .active
                .map(|held| reload(limits, held, &mut modules))
                .transpose()?;
            let pending = binding
                .pending
                .map(|held| reload(limits, held, &mut modules))
                .transpose()?;
            instances.entry(binding.user).or_default().insert(
                binding.name,
                Instances {
                    active,
                    pending,
                    budget: binding.budget,
                    crashes: binding.crashes,
                    recoveries: binding.recoveries,
                    ..Instances::default()
                },
            );
        }
        Ok(Self {
            limits,
            tick_budget,
            world_tick_fuel: 0,
            registry,
            instances,
            memo: None,
        })
    }
}

/// One held function version in a [`FunctionHostCheckpoint`]: what is
/// needed to re-instantiate it, without its module bytes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VersionCheckpoint {
    /// The function version.
    pub version: Version,
    /// Content hash of the module, which the restoring caller resolves.
    pub module_hash: String,
    /// Interface hash of the published artifact.
    pub interface_hash: String,
    /// Whether the published interface grants no capability.
    pub granted_empty: bool,
    /// The seed its init ran with.
    pub seed: u64,
    /// The state blob after its last successful call, or handed over
    /// when it activated; `None` while its fresh init is its state.
    pub last_good: Option<Vec<u8>>,
    /// Whether it had crashed and was awaiting recovery.
    pub awaiting_recovery: bool,
}

impl VersionCheckpoint {
    fn of(loaded: &Loaded) -> Self {
        Self {
            version: loaded.version,
            module_hash: loaded.module_hash.clone(),
            interface_hash: loaded.interface_hash.clone(),
            granted_empty: loaded.granted_empty,
            seed: loaded.seed,
            last_good: loaded.last_good.clone(),
            awaiting_recovery: loaded.instance.is_none(),
        }
    }
}

/// One (user, binding name)'s held versions and records in a
/// [`FunctionHostCheckpoint`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BindingCheckpoint {
    /// The user the binding belongs to.
    pub user: String,
    /// The binding name.
    pub name: String,
    /// The active version, if any.
    pub active: Option<VersionCheckpoint>,
    /// The pending candidate, if any.
    pub pending: Option<VersionCheckpoint>,
    /// The binding's own per-tick budget, if set.
    pub budget: Option<u64>,
    /// Every crash, oldest first.
    pub crashes: Vec<Crash>,
    /// Every recovery attempt, oldest first.
    pub recoveries: Vec<Recovery>,
}

/// A [`FunctionHost`]'s durable state (design #5964 §3.2, §4).
///
/// It holds the registry, the per-tick budgets and every binding's held
/// versions, last good states and logs. It is taken at a tick boundary;
/// module bytes are resolved by hash when it is restored.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FunctionHostCheckpoint {
    /// The per-user mapping's publish/swap state.
    pub registry: FunctionRegistry,
    /// The world's per-tick budget over its functions.
    pub tick_budget: TickBudget,
    /// Every binding the host held instances or records for, in
    /// (user, name) order.
    pub bindings: Vec<BindingCheckpoint>,
}

/// Why [`FunctionHost::from_checkpoint`] could not rebuild a host.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    /// The caller has no module under a hash the checkpoint names.
    #[error("no module is stored under hash {module_hash}")]
    MissingModule {
        /// The hash the checkpoint names.
        module_hash: String,
    },
    /// The module the caller returned does not hash to its name.
    #[error("module stored under {expected} hashes to {actual}")]
    ModuleHashMismatch {
        /// The hash the checkpoint names.
        expected: String,
        /// The hash of the bytes returned.
        actual: String,
    },
    /// A held version does not match the registry's active or pending
    /// version for its binding.
    #[error("user {user:?} binding {name:?}: held version {version} is not the registry's")]
    VersionMismatch {
        /// The user.
        user: String,
        /// The binding name.
        name: String,
        /// The held version.
        version: Version,
    },
}

/// Rebuild one held version from its checkpoint and its module bytes. A
/// version that fails to re-instantiate, or was awaiting recovery when the
/// checkpoint was taken, comes back with no instance, so the next tick
/// boundary recovers it and logs the attempt.
fn reload(
    limits: SandboxLimits,
    checkpoint: VersionCheckpoint,
    modules: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Result<Loaded, CheckpointError> {
    let module =
        modules(&checkpoint.module_hash).ok_or_else(|| CheckpointError::MissingModule {
            module_hash: checkpoint.module_hash.clone(),
        })?;
    let actual = crate::world_cache::artifact_hash(&module);
    if actual != checkpoint.module_hash {
        return Err(CheckpointError::ModuleHashMismatch {
            expected: checkpoint.module_hash,
            actual,
        });
    }
    let mut loaded = Loaded {
        version: checkpoint.version,
        module,
        module_hash: checkpoint.module_hash,
        interface_hash: checkpoint.interface_hash,
        granted_empty: checkpoint.granted_empty,
        seed: checkpoint.seed,
        instance: None,
        last_good: checkpoint.last_good,
    };
    if !checkpoint.awaiting_recovery {
        loaded.instance = reinstantiate(limits, &loaded).ok();
    }
    Ok(loaded)
}

/// The memo's prior-snapshot hash for a version whose fresh init is
/// its last good state (#18747): no snapshot blob exists yet, so the
/// key component is derived from the artifact and the seed that
/// parameterises init — the same inputs that determine the init
/// state — under its own domain tag.
fn init_state_hash(module_hash: &str, seed: u64) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id-pure-call-memo-init-state-v1\0");
    hasher.update(module_hash.as_bytes());
    hasher.update(&seed.to_le_bytes());
    hasher.finalize().to_hex().to_string()
}

/// Compile `module` under the per-function limits and instantiate it
/// fresh, running its init.
fn instantiate(module: &[u8], limits: SandboxLimits, seed: u64) -> anyhow::Result<WorldInstance> {
    Sandbox::compile(module, limits)?.instantiate(seed)
}

/// Fuel `instance` has spent across every guest call kind.
fn fuel_total(instance: &WorldInstance) -> u64 {
    instance
        .metrics()
        .iter()
        .fold(0, |sum, (_, stats)| sum.saturating_add(stats.fuel_total))
}

/// Fuel `loaded`'s live instance has spent, or 0 when there is none.
fn loaded_fuel(loaded: Option<&Loaded>) -> u64 {
    loaded
        .and_then(|loaded| loaded.instance.as_ref())
        .map_or(0, fuel_total)
}

/// What one call returns: the view output and the new state snapshot.
type CallResult = (Vec<u8>, Option<Vec<u8>>);

/// Run one call's three guest calls: the update, the view, the snapshot.
/// A failure names the guest call that failed.
fn run_call(
    instance: &mut WorldInstance,
    input: &[u8],
) -> Result<CallResult, (GuestCall, anyhow::Error)> {
    instance
        .update(CALL_PARTICIPANT, input)
        .map_err(|error| (GuestCall::Update, error))?;
    let output = instance.view().map_err(|error| (GuestCall::View, error))?;
    let state = instance
        .snapshot()
        .map_err(|error| (GuestCall::Snapshot, error))?;
    Ok((output, state))
}

/// Record a crash of `instance` in guest call `call`. A guest call that
/// spent its whole per-guest-call fuel ran out of it: the sandbox leaves
/// the store at zero after fuel exhaustion and reports the full limit as
/// spent, while any other trap stops short of it.
fn crash(
    version: Version,
    call: GuestCall,
    instance: &WorldInstance,
    limits: SandboxLimits,
    error: &anyhow::Error,
    fuel: u64,
) -> Crash {
    let kind = if instance.last_fuel(call) >= limits.fuel {
        CrashKind::FuelExhausted
    } else {
        CrashKind::Trap
    };
    Crash {
        version,
        call,
        kind,
        message: format!("{error:#}"),
        fuel,
    }
}

/// Re-instantiate a crashed version and restore its last good snapshot
/// (§4). `None` when the version is not crashed.
fn recover(limits: SandboxLimits, loaded: &mut Loaded) -> Option<Recovery> {
    if loaded.instance.is_some() {
        return None;
    }
    let restored = loaded.last_good.is_some();
    let outcome = reinstantiate(limits, loaded).map_or_else(
        |error| RecoveryOutcome::Failed {
            message: format!("{error:#}"),
        },
        |instance| {
            loaded.instance = Some(instance);
            RecoveryOutcome::Recovered { restored }
        },
    );
    Some(Recovery {
        version: loaded.version,
        outcome,
    })
}

/// A fresh instance of `loaded`'s version holding its last good state.
fn reinstantiate(limits: SandboxLimits, loaded: &Loaded) -> anyhow::Result<WorldInstance> {
    let mut instance = instantiate(&loaded.module, limits, loaded.seed)?;
    if let Some(state) = &loaded.last_good {
        instance.restore(state)?;
    }
    Ok(instance)
}

/// Hand `from`'s state over to `to` (§3.3): snapshot `from`'s instance, or
/// take its last good snapshot when it crashed and could not be recovered,
/// and restore the blob into `to`'s instance, which then holds it as its
/// last good state. A snapshot that traps discards `from`'s poisoned
/// instance and returns the crash to record.
fn hand_over(
    swap: Swap<'_>,
    limits: SandboxLimits,
    from: Option<&mut Loaded>,
    to: Option<&mut Loaded>,
) -> (RestoreOutcome, Option<Crash>) {
    let (Some(old), Some(new)) = (from, to) else {
        let message = format!(
            "the host holds no instance for version {} or version {}",
            swap.from.version, swap.to.version
        );
        return (RestoreOutcome::Failed { message }, None);
    };
    if old.version != swap.from.version || new.version != swap.to.version {
        let message = format!(
            "the host holds versions {} and {}, the swap moves {} to {}",
            old.version, new.version, swap.from.version, swap.to.version
        );
        return (RestoreOutcome::Failed { message }, None);
    }
    let state = match old.instance.as_mut() {
        Some(instance) => match instance.snapshot() {
            Ok(state) => state,
            Err(error) => {
                let fuel = instance.last_fuel(GuestCall::Snapshot);
                let crash = crash(
                    old.version,
                    GuestCall::Snapshot,
                    instance,
                    limits,
                    &error,
                    fuel,
                );
                old.instance = None;
                let message = format!(
                    "snapshot of version {} failed: {error:#}",
                    swap.from.version
                );
                return (RestoreOutcome::Failed { message }, Some(crash));
            }
        },
        None => old.last_good.clone(),
    };
    // No state blob: the old version exports no snapshot/restore pair (or
    // could not even be re-instantiated), so the candidate keeps its fresh
    // init.
    let Some(state) = state else {
        return (RestoreOutcome::Restored, None);
    };
    let Some(fresh) = new.instance.as_mut() else {
        let message = format!("the host holds no instance for version {}", swap.to.version);
        return (RestoreOutcome::Failed { message }, None);
    };
    match fresh.restore(&state) {
        Ok(()) => {
            new.last_good = Some(state);
            (RestoreOutcome::Restored, None)
        }
        Err(error) => {
            let message = format!("restore into version {} failed: {error:#}", swap.to.version);
            (RestoreOutcome::Failed { message }, None)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod tests {
    use super::*;
    use crate::world::ModuleProvenance;
    use crate::world_compile::{ActivationRefusal, FunctionInterface, FunctionShape};
    use proptest::prelude::*;

    const USER: &str = "alice";
    const NAME: &str = "counter";
    /// A second counter binding of the same user.
    const OTHER: &str = "other";
    /// A binding whose update never returns.
    const SPIN: &str = "spin";

    fn interface(state_schema: &str) -> FunctionInterface {
        named_interface(NAME, state_schema)
    }

    pub(crate) fn named_interface(name: &str, state_schema: &str) -> FunctionInterface {
        FunctionInterface::new(
            name.to_owned(),
            FunctionShape {
                input: "Str".to_owned(),
                output: "U32".to_owned(),
                state_schema: state_schema.to_owned(),
            },
            vec![],
        )
    }

    /// How a counter guest misbehaves, if at all.
    #[derive(Clone, Copy)]
    pub(crate) enum Fault {
        Healthy,
        InitTraps,
        RestoreTraps,
        /// The update traps on an empty event, after it already wrote the
        /// incremented counter into the model's memory.
        UpdateTrapsOnEmpty,
        /// Every update traps.
        UpdateTraps,
        /// Each update also adds the event's first byte.
        UseInputByte,
    }

    /// A counter guest built without the Roc compiler: the model is a
    /// little-endian `u32` at address 16, init stores the seed, every
    /// update adds `step`, the view is the 4-byte counter, and
    /// snapshot/restore move the 4-byte counter.
    pub(crate) fn counter(step: u32, fault: Fault) -> Vec<u8> {
        let init_fault = if matches!(fault, Fault::InitTraps) {
            "unreachable"
        } else {
            ""
        };
        let restore_fault = if matches!(fault, Fault::RestoreTraps) {
            "unreachable"
        } else {
            ""
        };
        let update_fault = match fault {
            Fault::UpdateTrapsOnEmpty => "(if (i32.eqz (local.get $len)) (then unreachable))",
            Fault::UpdateTraps => "unreachable",
            _ => "",
        };
        let input_step = if matches!(fault, Fault::UseInputByte) {
            "(i32.load8_u (local.get $ptr))"
        } else {
            "(i32.const 0)"
        };
        let wat = format!(
            r#"
            (module
              (memory (export "memory") 1 1)
              (global $out (mut i32) (i32.const 0))
              (global $heap (mut i32) (i32.const 4096))
              (func (export "plaza_alloc") (param $n i32) (result i32)
                (local $p i32)
                (local.set $p (global.get $heap))
                (global.set $heap (i32.add (global.get $heap) (local.get $n)))
                (local.get $p))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param $seed i64) (result i32)
                {init_fault}
                (i32.store (i32.const 16) (i32.wrap_i64 (local.get $seed)))
                (i32.const 16))
              (func (export "plaza_update")
                (param $m i32) (param $who i32) (param $ptr i32) (param $len i32)
                (result i32)
                (i32.store (local.get $m)
                  (i32.add (i32.load (local.get $m))
                    (i32.add (i32.const {step}) {input_step})))
                {update_fault}
                (local.get $m))
              (func (export "plaza_view") (param $m i32) (result i32)
                (global.set $out (i32.const 4))
                (local.get $m))
              (func (export "plaza_out_len") (result i32) (global.get $out))
              (func (export "plaza_snapshot") (param $m i32) (result i32)
                (global.set $out (i32.const 4))
                (local.get $m))
              (func (export "plaza_restore") (param $ptr i32) (param $len i32) (result i32)
                {restore_fault}
                (if (i32.ne (local.get $len) (i32.const 4)) (then unreachable))
                (i32.store (i32.const 16) (i32.load (local.get $ptr)))
                (i32.const 16)))
            "#
        );
        wat::parse_str(wat).unwrap()
    }

    /// A candidate artifact under `interface`, built without the compiler.
    pub(crate) fn artifact(interface: FunctionInterface, module: Vec<u8>) -> FunctionArtifact {
        FunctionArtifact {
            function: interface.function().to_owned(),
            module_hash: crate::world_cache::artifact_hash(&module),
            module,
            diagnostics: String::new(),
            provenance: ModuleProvenance::Artifact,
            interface_hash: interface.interface_hash(),
            interface,
        }
    }

    fn host_expecting(interface: &FunctionInterface) -> FunctionHost {
        let mut host = FunctionHost::new(SandboxLimits::default());
        assert_eq!(
            host.set_expectation(USER, FunctionBinding::expecting(interface)),
            1
        );
        host
    }

    /// The active instance's counter, read through its state snapshot.
    fn state(host: &mut FunctionHost) -> u32 {
        let blob = host
            .active_instance_mut(USER, NAME)
            .expect("an active instance")
            .snapshot()
            .unwrap()
            .expect("the counter exports a snapshot");
        u32::from_le_bytes(blob.try_into().expect("a 4-byte counter"))
    }

    fn bump(host: &mut FunctionHost, times: usize) {
        let instance = host.active_instance_mut(USER, NAME).unwrap();
        for _ in 0..times {
            instance.update(0, b"tick").unwrap();
        }
    }

    /// A host with version 1 of the counter (step 1, seed 0) active and
    /// bumped to `value`.
    fn running(value: usize) -> FunctionHost {
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        host.publish(USER, NAME, &artifact(v1, counter(1, Fault::Healthy)), 0)
            .unwrap();
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 1,
                previous: None
            }
        );
        bump(&mut host, value);
        host
    }

    /// A guest whose update never returns: only fuel exhaustion ends the
    /// call. It exports no snapshot/restore pair.
    const SPINNER: &str = r#"
        (module
          (memory (export "memory") 1 1)
          (func (export "plaza_alloc") (param i32) (result i32) (i32.const 64))
          (func (export "plaza_free") (param i32 i32))
          (func (export "plaza_init") (param i64) (result i32) (i32.const 16))
          (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
            (i32.const 0)
            (loop $again (br $again)))
          (func (export "plaza_view") (param i32) (result i32) (i32.const 16))
          (func (export "plaza_out_len") (result i32) (i32.const 0)))
    "#;

    /// Expect, publish (seed 0) and activate `module` as a fresh binding
    /// (USER, `name`).
    fn deploy(host: &mut FunctionHost, name: &str, module: Vec<u8>) {
        let interface = named_interface(name, "counter-u32");
        assert_eq!(
            host.set_expectation(USER, FunctionBinding::expecting(&interface)),
            1
        );
        let accepted = host
            .publish(USER, name, &artifact(interface, module), 0)
            .unwrap();
        assert_eq!(
            host.tick_boundary(USER, name),
            BoundaryOutcome::Activated {
                version: accepted.version,
                previous: None
            }
        );
    }

    #[test]
    fn run_tick_calls_each_user_binding_in_the_rotating_model_order() {
        // Oracle: #5967 §2 fixes the order as a stable (user, binding-name)
        // order rotated by tick. Function state is per binding, and every
        // invocation is returned once in that order for #5968 intent handling.
        let mut host = FunctionHost::new(SandboxLimits::default());
        for user in ["alice", "bob", "carol"] {
            let interface = named_interface("main", "counter-u32");
            assert_eq!(
                host.set_expectation(user, FunctionBinding::expecting(&interface)),
                1
            );
            host.publish(
                user,
                "main",
                &artifact(interface, counter(0, Fault::UseInputByte)),
                0,
            )
            .unwrap();
        }

        let invocations = vec![
            FunctionInvocation {
                user: "carol".to_owned(),
                name: "main".to_owned(),
                input: vec![3],
            },
            FunctionInvocation {
                user: "alice".to_owned(),
                name: "main".to_owned(),
                input: vec![1],
            },
            FunctionInvocation {
                user: "bob".to_owned(),
                name: "main".to_owned(),
                input: vec![2],
            },
        ];

        let first = host.run_tick(0, invocations.clone()).unwrap();
        assert_eq!(
            first
                .calls
                .iter()
                .map(|call| call.user.as_str())
                .collect::<Vec<_>>(),
            ["alice", "bob", "carol"]
        );
        for call in &first.calls {
            let expected = match call.user.as_str() {
                "alice" => 1,
                "bob" => 2,
                "carol" => 3,
                other => panic!("unexpected user {other}"),
            };
            assert_eq!(returned(&call.outcome), expected);
        }

        let second = host.run_tick(1, invocations).unwrap();
        assert_eq!(
            second
                .calls
                .iter()
                .map(|call| call.user.as_str())
                .collect::<Vec<_>>(),
            ["bob", "carol", "alice"]
        );
        for call in &second.calls {
            let expected = match call.user.as_str() {
                "alice" => 2,
                "bob" => 4,
                "carol" => 6,
                other => panic!("unexpected user {other}"),
            };
            assert_eq!(returned(&call.outcome), expected);
        }
    }

    proptest! {
        #[test]
        fn run_tick_order_matches_the_sorted_rotation_model(
            users in prop::collection::btree_set("[a-z]{1,12}", 1..32),
            tick in any::<u64>(),
        ) {
            let calls = users.iter().map(|user| FunctionInvocation {
                user: user.clone(),
                name: "main".to_owned(),
                input: Vec::new(),
            }).collect::<Vec<_>>();
            let mut expected = users.into_iter().collect::<Vec<_>>();
            let start = (tick % expected.len() as u64) as usize;
            expected.rotate_left(start);
            let actual = scheduled_invocations(calls, tick)
                .into_iter()
                .map(|call| call.user)
                .collect::<Vec<_>>();
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn run_tick_rejects_duplicate_binding_inputs_before_any_boundary() {
        // Oracle: a binding has exactly one outcome per tick (#5967 §2);
        // duplicate scheduling is a caller contract error and must not reset
        // budgets or activate pending versions first.
        let mut host = FunctionHost::new(SandboxLimits::default());
        let calls = vec![
            FunctionInvocation {
                user: "alice".to_owned(),
                name: "main".to_owned(),
                input: vec![1],
            },
            FunctionInvocation {
                user: "alice".to_owned(),
                name: "main".to_owned(),
                input: vec![2],
            },
        ];
        assert_eq!(
            host.run_tick(0, calls),
            Err(FunctionTickError::DuplicateBinding {
                user: "alice".to_owned(),
                name: "main".to_owned(),
            })
        );
        assert_eq!(host.world_tick_fuel(), 0);
    }

    /// The counter a call returned.
    fn returned(outcome: &CallOutcome) -> u32 {
        let CallOutcome::Returned { output, .. } = outcome else {
            panic!("expected a returned call, got {outcome:?}");
        };
        u32::from_le_bytes(output.as_slice().try_into().expect("a 4-byte counter"))
    }

    /// The only boundary a [`FunctionHost::tick`] ran for (USER, NAME),
    /// as (user, name, outcome); its fuel is checked separately.
    fn only_boundary(outcome: BoundaryOutcome) -> Vec<(String, String, BoundaryOutcome)> {
        vec![(USER.to_owned(), NAME.to_owned(), outcome)]
    }

    /// What a [`FunctionHost::tick`] did, without the boundaries' fuel.
    fn outcomes(boundaries: Vec<BindingBoundary>) -> Vec<(String, String, BoundaryOutcome)> {
        boundaries
            .into_iter()
            .map(|boundary| (boundary.user, boundary.name, boundary.outcome))
            .collect()
    }

    #[test]
    fn first_publish_activates_without_restore() {
        // Oracle: design #5964 §3.1, §3.3 — the candidate is instantiated
        // fresh and its init runs at publish; it becomes active at the next
        // tick boundary, and a first activation has no old instance and so
        // no state restore.
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        let accepted = host
            .publish(USER, NAME, &artifact(v1, counter(1, Fault::Healthy)), 5)
            .unwrap();
        assert_eq!(accepted.version, 1);
        assert!(host.pending_instance(USER, NAME).is_some());
        assert!(host.active_instance(USER, NAME).is_none());
        assert!(host.registry().resolve(USER, NAME).is_none());
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 1,
                previous: None
            }
        );
        assert!(host.pending_instance(USER, NAME).is_none());
        let active = host.active_instance(USER, NAME).unwrap();
        assert_eq!(active.metrics().get(GuestCall::Init).calls, 1);
        assert_eq!(active.metrics().get(GuestCall::Restore).calls, 0);
        assert_eq!(state(&mut host), 5);
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::NothingPending
        );
    }

    #[test]
    fn call_requires_an_active_instance_and_returns_its_view() {
        // Oracle: design #5964 §1.1 and §3.1 — calls go to the active
        // mapping, and a published candidate is invisible until the tick
        // boundary. The guest adds its one-byte input to its state and the
        // host returns the guest's rendered state.
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        assert_eq!(host.call(USER, NAME, b"A"), CallOutcome::NotPublished);
        host.publish(
            USER,
            NAME,
            &artifact(v1, counter(1, Fault::UseInputByte)),
            7,
        )
        .unwrap();
        assert_eq!(host.call(USER, NAME, b"A"), CallOutcome::NotPublished);
        assert!(matches!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated { version: 1, .. }
        ));
        assert_eq!(returned(&host.call(USER, NAME, b"A")), 73);
    }

    #[test]
    fn trapping_call_is_contained_to_its_user_instance() {
        // Oracle: design #5964 §4 — a trapping function loses its call and
        // only its own instance; another user's active instance still
        // answers calls, and the crashed one waits for its recovery.
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        host.set_expectation("bob", FunctionBinding::expecting(&v1));
        host.publish(
            USER,
            NAME,
            &artifact(v1.clone(), counter(1, Fault::UpdateTraps)),
            3,
        )
        .unwrap();
        host.publish("bob", NAME, &artifact(v1, counter(1, Fault::Healthy)), 3)
            .unwrap();
        assert!(matches!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated { .. }
        ));
        assert!(matches!(
            host.tick_boundary("bob", NAME),
            BoundaryOutcome::Activated { .. }
        ));

        let outcome = host.call(USER, NAME, b"event");
        let CallOutcome::Trapped {
            version: 1,
            message,
        } = &outcome
        else {
            panic!("expected a trap, got {outcome:?}");
        };
        assert!(message.contains("plaza_update"), "{message}");
        assert_eq!(returned(&host.call("bob", NAME, b"event")), 4);
        assert_eq!(
            host.call(USER, NAME, b"event"),
            CallOutcome::AwaitingRecovery { version: 1 }
        );
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(host.registry().resolve("bob", NAME).unwrap().version, 1);
    }

    #[test]
    fn new_version_carries_state_across_the_boundary() {
        // Oracle: design #5964 §3.3 — for a new version of the same
        // function the host snapshots the old instance's state and
        // restores it into the fresh instance; from the boundary on the
        // mapping resolves to the new version's instance.
        let mut host = running(3);
        let v1 = interface("counter-u32");
        let accepted = host
            .publish(USER, NAME, &artifact(v1, counter(10, Fault::Healthy)), 0)
            .unwrap();
        assert_eq!(accepted.version, 2);
        // Before the boundary the old instance keeps serving its state.
        assert_eq!(state(&mut host), 3);
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 2,
                previous: Some(1)
            }
        );
        assert_eq!(
            host.active_instance(USER, NAME)
                .unwrap()
                .metrics()
                .get(GuestCall::Restore)
                .calls,
            1
        );
        assert_eq!(state(&mut host), 3);
        // The new version's code runs on the carried state.
        bump(&mut host, 1);
        assert_eq!(state(&mut host), 13);
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 2);
        assert!(host.pending_instance(USER, NAME).is_none());
    }

    #[test]
    fn init_trap_is_rejected_and_nothing_changes() {
        // Oracle: design #5964 §3.1 step 3, §4 — an instantiation or init
        // trap discards the candidate, the previously published version
        // keeps running with its state, and the rejection is recorded.
        let mut host = running(2);
        let v1 = interface("counter-u32");
        let reason = host
            .publish(USER, NAME, &artifact(v1, counter(10, Fault::InitTraps)), 0)
            .unwrap_err();
        let RejectionReason::InitTrap { message } = &reason else {
            panic!("expected an init trap, got {reason:?}");
        };
        assert!(message.contains("plaza_init"), "{message}");
        assert!(host.pending_instance(USER, NAME).is_none());
        assert!(host.registry().pending(USER, NAME).is_none());
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(host.registry().rejections(USER, NAME).len(), 1);
        assert_eq!(state(&mut host), 2);
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::NothingPending
        );
        assert_eq!(state(&mut host), 2);
    }

    #[test]
    fn failed_restore_rejects_the_swap_and_keeps_the_old_instance() {
        // Oracle: design #5964 §3.3 — a failed restore rejects the swap:
        // the old version continues with its state intact, and the
        // rejection is recorded.
        let mut host = running(4);
        let v1 = interface("counter-u32");
        let accepted = host
            .publish(
                USER,
                NAME,
                &artifact(v1, counter(10, Fault::RestoreTraps)),
                0,
            )
            .unwrap();
        assert_eq!(accepted.version, 2);
        let outcome = host.tick_boundary(USER, NAME);
        let BoundaryOutcome::Rejected {
            version: 2,
            reason: RejectionReason::RestoreFailed { message },
        } = &outcome
        else {
            panic!("expected a rejected swap, got {outcome:?}");
        };
        assert!(message.contains("plaza_restore"), "{message}");
        assert!(host.pending_instance(USER, NAME).is_none());
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(host.registry().rejections(USER, NAME)[0].version, Some(2));
        // The old instance still holds its state and still runs.
        assert_eq!(state(&mut host), 4);
        bump(&mut host, 1);
        assert_eq!(state(&mut host), 5);
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::NothingPending
        );
    }

    #[test]
    fn interface_mismatch_is_refused_and_never_instantiated() {
        // Oracle: design #5964 §1.3, §3.1 — a candidate whose interface
        // hash differs from the binding expectation is not activated and
        // the published version keeps running; the refusal comes before
        // any instance exists.
        let mut host = running(1);
        let v1 = interface("counter-u32");
        let v2 = interface("counter-u64");
        // Init would trap if the module were ever instantiated.
        let reason = host
            .publish(
                USER,
                NAME,
                &artifact(v2.clone(), counter(10, Fault::InitTraps)),
                0,
            )
            .unwrap_err();
        assert_eq!(
            reason,
            RejectionReason::Refused(ActivationRefusal::InterfaceMismatch {
                function: NAME.to_owned(),
                expected: v1.interface_hash(),
                candidate: v2.interface_hash(),
            })
        );
        assert!(host.pending_instance(USER, NAME).is_none());
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(state(&mut host), 1);
        // With no expectation at all, nothing is instantiated either.
        let mut empty = FunctionHost::new(SandboxLimits::default());
        let reason = empty
            .publish(USER, NAME, &artifact(v1, counter(1, Fault::Healthy)), 0)
            .unwrap_err();
        assert!(matches!(reason, RejectionReason::NoExpectation { .. }));
        assert!(empty.pending_instance(USER, NAME).is_none());
    }

    #[test]
    fn superseded_and_stale_candidates_drop_their_instances() {
        // Oracle: design #5964 §1.3, §3.1 — only one candidate waits for
        // the boundary, and a new expectation that no longer admits the
        // pending candidate drops it; a dropped candidate's instance goes
        // with it and never activates.
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        host.publish(
            USER,
            NAME,
            &artifact(v1.clone(), counter(1, Fault::Healthy)),
            1,
        )
        .unwrap();
        let accepted = host
            .publish(
                USER,
                NAME,
                &artifact(v1.clone(), counter(2, Fault::Healthy)),
                2,
            )
            .unwrap();
        assert_eq!(accepted.superseded, Some(1));
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 2,
                previous: None
            }
        );
        assert_eq!(state(&mut host), 2);
        host.publish(USER, NAME, &artifact(v1, counter(3, Fault::Healthy)), 0)
            .unwrap();
        assert!(host.pending_instance(USER, NAME).is_some());
        let v2 = interface("counter-u64");
        assert_eq!(
            host.set_expectation(USER, FunctionBinding::expecting(&v2)),
            2
        );
        assert!(host.pending_instance(USER, NAME).is_none());
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::NothingPending
        );
        assert_eq!(state(&mut host), 2);
    }

    #[test]
    fn call_returns_output_and_advances_state() {
        // Oracle: design #5964 §3.2, §4 — (user, name) resolves to the
        // active version's instance, the call runs on it under its own
        // fuel, and the fuel it spent is charged to the function and to the
        // world for this tick.
        let mut host = FunctionHost::new(SandboxLimits::default());
        deploy(&mut host, NAME, counter(1, Fault::Healthy));
        let first = host.call(USER, NAME, b"tick");
        assert_eq!(returned(&first), 1);
        let CallOutcome::Returned {
            version: 1,
            fuel: first_fuel,
            ..
        } = &first
        else {
            panic!("expected version 1 to return, got {first:?}");
        };
        let first_fuel = *first_fuel;
        assert!(first_fuel > 0 && first_fuel <= host.call_allowance());
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        let active = host.active_instance(USER, NAME).unwrap();
        assert_eq!(active.metrics().get(GuestCall::Update).calls, 2);
        assert_eq!(active.metrics().get(GuestCall::View).calls, 2);
        assert_eq!(active.metrics().get(GuestCall::Snapshot).calls, 2);
        assert!(host.tick_fuel(USER, NAME) > first_fuel);
        assert_eq!(host.world_tick_fuel(), host.tick_fuel(USER, NAME));
        // An input the sandbox refuses never reaches the guest: no crash,
        // no state change, no fuel.
        let spent = host.world_tick_fuel();
        let oversized = vec![0; SandboxLimits::default().message_bytes + 1];
        let outcome = host.call(USER, NAME, &oversized);
        assert!(
            matches!(outcome, CallOutcome::Refused { version: 1, .. }),
            "{outcome:?}"
        );
        assert_eq!(host.crashes(USER, NAME), []);
        assert!(!host.awaiting_recovery(USER, NAME));
        assert_eq!(host.world_tick_fuel(), spent);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 3);
        assert_eq!(state(&mut host), 3);
    }

    #[test]
    fn trapping_call_is_recorded_and_next_tick_restores_last_good_state() {
        // Oracle: design #5964 §4 — a trapping call loses its turn; the
        // instance is poisoned and discarded; the world continues; the next
        // tick re-instantiates the last good version and restores its last
        // good state snapshot.
        let mut host = FunctionHost::new(SandboxLimits::default());
        deploy(&mut host, NAME, counter(1, Fault::UpdateTrapsOnEmpty));
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        // The trap comes after the guest already wrote 3 into its memory.
        let outcome = host.call(USER, NAME, b"");
        let CallOutcome::Trapped {
            version: 1,
            message,
        } = &outcome
        else {
            panic!("expected a trap, got {outcome:?}");
        };
        assert!(message.contains("plaza_update"), "{message}");
        let crashes = host.crashes(USER, NAME);
        assert_eq!(crashes.len(), 1);
        assert_eq!(crashes[0].version, 1);
        assert_eq!(crashes[0].call, GuestCall::Update);
        assert_eq!(crashes[0].kind, CrashKind::Trap);
        assert!(host.awaiting_recovery(USER, NAME));
        assert!(host.active_instance(USER, NAME).is_none());
        // Until the next tick the function loses its turns; the mapping
        // never moved.
        assert_eq!(
            host.call(USER, NAME, b"tick"),
            CallOutcome::AwaitingRecovery { version: 1 }
        );
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(host.recoveries(USER, NAME), []);
        assert_eq!(
            outcomes(host.tick()),
            only_boundary(BoundaryOutcome::NothingPending)
        );
        assert_eq!(
            host.recoveries(USER, NAME).to_vec(),
            vec![Recovery {
                version: 1,
                outcome: RecoveryOutcome::Recovered { restored: true },
            }]
        );
        assert!(!host.awaiting_recovery(USER, NAME));
        let fresh = host.active_instance(USER, NAME).unwrap();
        assert_eq!(fresh.metrics().get(GuestCall::Init).calls, 1);
        assert_eq!(fresh.metrics().get(GuestCall::Restore).calls, 1);
        assert_eq!(fresh.metrics().get(GuestCall::Update).calls, 0);
        // The trapping call lost its turn: the state is the one before it.
        assert_eq!(state(&mut host), 2);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 3);
        assert_eq!(host.crashes(USER, NAME).len(), 1);
        assert_eq!(host.registry().resolve(USER, NAME).unwrap().version, 1);
    }

    #[test]
    fn crashed_version_hands_its_last_good_state_to_a_new_version() {
        // Oracle: design #5964 §3.3, §4 — a crash never drops state: the
        // boundary recovers the crashed version from its last good snapshot
        // first, and a new version then receives that state.
        let mut host = FunctionHost::new(SandboxLimits::default());
        deploy(&mut host, NAME, counter(1, Fault::UpdateTrapsOnEmpty));
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        let outcome = host.call(USER, NAME, b"");
        assert!(
            matches!(outcome, CallOutcome::Trapped { version: 1, .. }),
            "{outcome:?}"
        );
        let accepted = host
            .publish(
                USER,
                NAME,
                &artifact(interface("counter-u32"), counter(10, Fault::Healthy)),
                0,
            )
            .unwrap();
        assert_eq!(accepted.version, 2);
        assert_eq!(
            outcomes(host.tick()),
            only_boundary(BoundaryOutcome::Activated {
                version: 2,
                previous: Some(1)
            })
        );
        assert_eq!(
            host.recoveries(USER, NAME).to_vec(),
            vec![Recovery {
                version: 1,
                outcome: RecoveryOutcome::Recovered { restored: true },
            }]
        );
        assert_eq!(state(&mut host), 2);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 12);
        let outcome = host.call(USER, NAME, b"");
        assert!(
            matches!(outcome, CallOutcome::Returned { version: 2, .. }),
            "{outcome:?}"
        );
    }

    #[test]
    fn fuel_exhaustion_is_a_crash_that_spares_other_functions() {
        // Oracle: design #5964 §4 — a hang is bounded by the function's own
        // fuel budget; fuel exhaustion is a trap-class event handled like a
        // crash, and a function cannot consume another function's budget.
        const FUEL: u64 = 100_000;
        let mut host = FunctionHost::new(SandboxLimits {
            fuel: FUEL,
            ..SandboxLimits::default()
        });
        deploy(&mut host, NAME, counter(1, Fault::Healthy));
        deploy(&mut host, SPIN, wat::parse_str(SPINNER).unwrap());
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        let outcome = host.call(USER, SPIN, b"go");
        assert!(
            matches!(outcome, CallOutcome::FuelExhausted { version: 1, .. }),
            "{outcome:?}"
        );
        let crashes = host.crashes(USER, SPIN);
        assert_eq!(crashes.len(), 1);
        assert_eq!(crashes[0].kind, CrashKind::FuelExhausted);
        assert_eq!(crashes[0].call, GuestCall::Update);
        assert_eq!(crashes[0].fuel, FUEL);
        assert_eq!(host.tick_fuel(USER, SPIN), FUEL);
        // The counter keeps its own budget and its own state.
        let counter_fuel = host.tick_fuel(USER, NAME);
        assert!(counter_fuel > 0 && counter_fuel < FUEL, "{counter_fuel}");
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        assert_eq!(host.crashes(USER, NAME), []);
        assert_eq!(host.world_tick_fuel(), FUEL + host.tick_fuel(USER, NAME));
        assert_eq!(
            host.call(USER, SPIN, b"go"),
            CallOutcome::AwaitingRecovery { version: 1 }
        );
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 3);
        // The next tick re-instantiates the spinner (it has no state to
        // restore) and resets the accounting.
        host.tick();
        assert_eq!(
            host.recoveries(USER, SPIN).to_vec(),
            vec![Recovery {
                version: 1,
                outcome: RecoveryOutcome::Recovered { restored: false },
            }]
        );
        assert_eq!(host.recoveries(USER, NAME), []);
        // The new tick starts with only the spinner's recovery (its init)
        // charged, to the spinner alone.
        let recovery = host.boundary_fuel(USER, SPIN);
        assert!(recovery > 0, "{recovery}");
        assert_eq!(host.tick_fuel(USER, SPIN), recovery);
        assert_eq!(host.tick_fuel(USER, NAME), 0);
        assert_eq!(host.world_tick_fuel(), recovery);
        let outcome = host.call(USER, SPIN, b"go");
        assert!(
            matches!(outcome, CallOutcome::FuelExhausted { version: 1, .. }),
            "{outcome:?}"
        );
        assert_eq!(host.crashes(USER, SPIN).len(), 2);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 4);
    }

    #[test]
    fn world_tick_ceiling_refuses_once_spent_and_resets_next_tick() {
        // Oracle: design #5964 §4 — the world's per-tick budget is a ceiling
        // over per-function budgets: a call is admitted only while its own
        // whole budget fits in what remains of the world's, and the next
        // tick starts afresh.
        let mut host = FunctionHost::new(SandboxLimits::default());
        let allowance = host.call_allowance();
        assert_eq!(
            allowance,
            SandboxLimits::default().fuel * GUEST_CALLS_PER_CALL
        );
        host.set_tick_budget(TickBudget {
            world: allowance,
            per_function: u64::MAX,
        });
        deploy(&mut host, NAME, counter(1, Fault::Healthy));
        deploy(&mut host, OTHER, counter(1, Fault::Healthy));
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        let spent = host.world_tick_fuel();
        assert!(spent > 0 && spent < allowance, "{spent}");
        let refused = CallOutcome::TickBudgetExhausted {
            scope: BudgetScope::World,
            needed: allowance,
            remaining: allowance - spent,
        };
        assert_eq!(host.call(USER, NAME, b"tick"), refused);
        assert_eq!(host.call(USER, OTHER, b"tick"), refused);
        // A refused call runs nothing and is charged nothing.
        assert_eq!(host.world_tick_fuel(), spent);
        assert_eq!(host.tick_fuel(USER, OTHER), 0);
        assert_eq!(state(&mut host), 1);
        host.tick();
        assert_eq!(host.world_tick_fuel(), 0);
        assert_eq!(returned(&host.call(USER, OTHER, b"tick")), 1);
        let spent = host.world_tick_fuel();
        assert_eq!(
            host.call(USER, NAME, b"tick"),
            CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::World,
                needed: allowance,
                remaining: allowance - spent,
            }
        );
        host.tick();
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
    }

    #[test]
    fn function_tick_budget_bounds_one_function_without_touching_another() {
        // Oracle: design #5964 §4 — no common pot: a function that spent its
        // own per-tick budget is refused while another function's calls
        // still run on theirs.
        let mut host = FunctionHost::new(SandboxLimits::default());
        let allowance = host.call_allowance();
        host.set_tick_budget(TickBudget {
            world: u64::MAX,
            per_function: allowance,
        });
        assert_eq!(host.tick_budget().per_function, allowance);
        deploy(&mut host, NAME, counter(1, Fault::Healthy));
        deploy(&mut host, OTHER, counter(1, Fault::Healthy));
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        let spent = host.tick_fuel(USER, NAME);
        assert_eq!(
            host.call(USER, NAME, b"tick"),
            CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::Function,
                needed: allowance,
                remaining: allowance - spent,
            }
        );
        assert_eq!(returned(&host.call(USER, OTHER, b"tick")), 1);
        assert_eq!(host.world_tick_fuel(), spent + host.tick_fuel(USER, OTHER));
        host.tick();
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
    }

    #[test]
    fn boundary_work_is_charged_to_the_tick_that_follows() {
        // Oracle: design #5964 §4 — no work escapes the per-tick budget:
        // a swap's snapshot and restore are charged to the binding and to
        // the world in the tick the boundary opens, and calls that no
        // longer fit are refused.
        let mut host = running(3);
        let allowance = host.call_allowance();
        let v1 = interface("counter-u32");
        host.publish(USER, NAME, &artifact(v1, counter(10, Fault::Healthy)), 0)
            .unwrap();
        let boundaries = host.tick();
        let swap = boundaries[0].fuel;
        assert_eq!(
            outcomes(boundaries),
            only_boundary(BoundaryOutcome::Activated {
                version: 2,
                previous: Some(1)
            })
        );
        assert!(swap > 0, "{swap}");
        assert_eq!(host.boundary_fuel(USER, NAME), swap);
        assert_eq!(host.tick_fuel(USER, NAME), swap);
        assert_eq!(host.world_tick_fuel(), swap);
        // A per-function budget of one call's allowance no longer fits a
        // call once the swap has spent from it.
        host.set_function_budget(USER, NAME, Some(allowance));
        assert_eq!(host.function_budget(USER, NAME), allowance);
        assert_eq!(
            host.call(USER, NAME, b"tick"),
            CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::Function,
                needed: allowance,
                remaining: allowance - swap,
            }
        );
        // A boundary with no work charges nothing, and the call fits again.
        let boundaries = host.tick();
        assert_eq!(boundaries[0].fuel, 0);
        assert_eq!(host.world_tick_fuel(), 0);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 13);
    }

    #[test]
    fn a_function_budget_overrides_the_shared_per_function_budget() {
        // Oracle: design #5964 §4 — per-function fuel budgets inside the
        // world's ceiling: one binding can be given its own budget without
        // changing any other binding's.
        let mut host = FunctionHost::new(SandboxLimits::default());
        let allowance = host.call_allowance();
        host.set_tick_budget(TickBudget {
            world: u64::MAX,
            per_function: allowance,
        });
        deploy(&mut host, NAME, counter(1, Fault::Healthy));
        deploy(&mut host, OTHER, counter(1, Fault::Healthy));
        host.set_function_budget(USER, OTHER, Some(allowance * 3));
        assert_eq!(host.function_budget(USER, NAME), allowance);
        assert_eq!(host.function_budget(USER, OTHER), allowance * 3);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        assert!(matches!(
            host.call(USER, NAME, b"tick"),
            CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::Function,
                ..
            }
        ));
        assert_eq!(returned(&host.call(USER, OTHER, b"tick")), 1);
        assert_eq!(returned(&host.call(USER, OTHER, b"tick")), 2);
        // Clearing the override puts OTHER back on the shared budget.
        host.set_function_budget(USER, OTHER, None);
        assert_eq!(host.function_budget(USER, OTHER), allowance);
        assert!(matches!(
            host.call(USER, OTHER, b"tick"),
            CallOutcome::TickBudgetExhausted {
                scope: BudgetScope::Function,
                ..
            }
        ));
    }

    /// A memo-enabled copy of the `running(0)` counter host over the
    /// shared memo root, certified pure for (USER, NAME).
    fn memo_host(root: &std::path::Path) -> FunctionHost {
        let mut host = running(0);
        host.enable_memo(
            PureCallMemo::open(
                root.to_path_buf(),
                crate::world_memo::DEFAULT_MEMO_LRU_BYTES,
            )
            .unwrap(),
            "engine-test-v1".to_owned(),
            "hw-test".to_owned(),
            CacheScope::Author,
        );
        host.certify_memo_pure(USER, NAME);
        host
    }

    #[test]
    fn a_certified_pure_call_is_served_from_the_memo_without_running_the_guest() {
        // Oracle: #18747 criterion 1 — host A runs the call from its
        // init state and stores (output, next snapshot); host B,
        // fresh at the same init state over the shared memo, is
        // served the stored pair. B's instance is first bumped to 3
        // behind the host's back, so a real run would answer 4: the
        // memo answer is 1, and B's state afterwards is the stored
        // next snapshot (1), restored — its update never ran.
        let dir = tempfile::tempdir().unwrap();
        let mut host_a = memo_host(dir.path());
        assert_eq!(returned(&host_a.call(USER, NAME, b"tick")), 1);
        assert_eq!(host_a.memo_stats().map(|stats| stats.stores), Some(1));

        let mut host_b = memo_host(dir.path());
        bump(&mut host_b, 3);
        assert_eq!(state(&mut host_b), 3);
        assert_eq!(returned(&host_b.call(USER, NAME, b"tick")), 1);
        assert_eq!(state(&mut host_b), 1);
        assert_eq!(host_b.memo_stats().map(|stats| stats.hits), Some(1));
    }

    #[test]
    fn a_granted_function_is_never_memoised_by_the_host() {
        // Oracle: #18747 criterion 2 at the host — a binding whose
        // interface grants a capability is not stored and not served,
        // even when a caller attested its scan as certified pure.
        let dir = tempfile::tempdir().unwrap();
        let granted = FunctionInterface::new(
            NAME.to_owned(),
            FunctionShape {
                input: "Str".to_owned(),
                output: "U32".to_owned(),
                state_schema: "counter-u32".to_owned(),
            },
            vec!["Clock".to_owned()],
        );
        let mut host = host_expecting(&granted);
        host.publish(
            USER,
            NAME,
            &artifact(granted, counter(1, Fault::Healthy)),
            0,
        )
        .unwrap();
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 1,
                previous: None
            }
        );
        host.enable_memo(
            PureCallMemo::open(
                dir.path().to_path_buf(),
                crate::world_memo::DEFAULT_MEMO_LRU_BYTES,
            )
            .unwrap(),
            "engine-test-v1".to_owned(),
            "hw-test".to_owned(),
            CacheScope::Author,
        );
        host.certify_memo_pure(USER, NAME);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        let stats = host.memo_stats().expect("memo enabled");
        assert_eq!(stats.stores, 0);
        assert_eq!(stats.hits, 0);
    }

    #[test]
    fn calling_an_unpublished_function_returns_not_published() {
        // Oracle: design #5964 §1.2, §3.2 — calls resolve through the
        // mapping to the active version only: a binding with no active
        // version, or with only a pending candidate, has nothing to call.
        let v1 = interface("counter-u32");
        let mut host = host_expecting(&v1);
        assert_eq!(host.call(USER, NAME, b"tick"), CallOutcome::NotPublished);
        host.publish(USER, NAME, &artifact(v1, counter(1, Fault::Healthy)), 0)
            .unwrap();
        assert!(host.pending_instance(USER, NAME).is_some());
        assert_eq!(host.call(USER, NAME, b"tick"), CallOutcome::NotPublished);
        assert_eq!(host.call("bob", NAME, b"tick"), CallOutcome::NotPublished);
        assert_eq!(host.call(USER, OTHER, b"tick"), CallOutcome::NotPublished);
        assert_eq!(host.world_tick_fuel(), 0);
        assert!(!host.awaiting_recovery(USER, NAME));
        assert_eq!(
            host.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 1,
                previous: None
            }
        );
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
    }

    /// Every module `modules` names, keyed by its content hash.
    fn module_store(modules: &[Vec<u8>]) -> BTreeMap<String, Vec<u8>> {
        modules
            .iter()
            .map(|module| (crate::world_cache::artifact_hash(module), module.clone()))
            .collect()
    }

    /// Checkpoint `host` through JSON and rebuild it from `store`.
    fn reopened(
        host: &FunctionHost,
        store: &BTreeMap<String, Vec<u8>>,
    ) -> Result<FunctionHost, CheckpointError> {
        let json = serde_json::to_string(&host.checkpoint()).unwrap();
        let checkpoint: FunctionHostCheckpoint = serde_json::from_str(&json).unwrap();
        assert_eq!(checkpoint, host.checkpoint());
        FunctionHost::from_checkpoint(host.limits(), checkpoint, |hash| store.get(hash).cloned())
    }

    #[test]
    fn a_checkpoint_restores_state_versions_budgets_and_logs() {
        // Oracle: design #5964 §3.2, §4 — a restored host continues from
        // each version's last good state, with the mapping, budgets and the
        // crash and recovery logs as they were.
        let module = counter(1, Fault::UpdateTrapsOnEmpty);
        let mut host = FunctionHost::new(SandboxLimits::default());
        host.set_tick_budget(TickBudget {
            world: u64::MAX - 1,
            per_function: u64::MAX - 2,
        });
        deploy(&mut host, NAME, module.clone());
        host.set_function_budget(USER, NAME, Some(u64::MAX - 3));
        for expected in 1..=3 {
            assert_eq!(returned(&host.call(USER, NAME, b"tick")), expected);
        }
        assert!(matches!(
            host.call(USER, NAME, b""),
            CallOutcome::Trapped { version: 1, .. }
        ));
        let _ = host.tick();
        assert_eq!(host.recoveries(USER, NAME).len(), 1);

        let mut restored = reopened(&host, &module_store(&[module])).unwrap();
        assert_eq!(restored.registry().resolve(USER, NAME).unwrap().version, 1);
        assert_eq!(restored.tick_budget(), host.tick_budget());
        assert_eq!(restored.function_budget(USER, NAME), u64::MAX - 3);
        assert_eq!(restored.crashes(USER, NAME), host.crashes(USER, NAME));
        assert_eq!(restored.recoveries(USER, NAME), host.recoveries(USER, NAME));
        assert!(!restored.awaiting_recovery(USER, NAME));
        assert_eq!(restored.world_tick_fuel(), 0);
        assert_eq!(state(&mut restored), 3);
        assert_eq!(returned(&restored.call(USER, NAME, b"tick")), 4);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 4);
    }

    #[test]
    fn a_crashed_version_comes_back_awaiting_recovery() {
        // Oracle: design #5964 §4 — a version checkpointed after a crash
        // loses no state: the next tick boundary recovers its last good
        // state and logs the attempt, exactly as without the restart.
        let module = counter(1, Fault::UpdateTrapsOnEmpty);
        let mut host = FunctionHost::new(SandboxLimits::default());
        deploy(&mut host, NAME, module.clone());
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        let _ = host.call(USER, NAME, b"");
        assert!(host.awaiting_recovery(USER, NAME));

        let mut restored = reopened(&host, &module_store(&[module])).unwrap();
        assert!(restored.awaiting_recovery(USER, NAME));
        assert_eq!(
            restored.call(USER, NAME, b"tick"),
            CallOutcome::AwaitingRecovery { version: 1 }
        );
        let _ = restored.tick();
        assert_eq!(
            restored.recoveries(USER, NAME).to_vec(),
            vec![Recovery {
                version: 1,
                outcome: RecoveryOutcome::Recovered { restored: true },
            }]
        );
        assert_eq!(returned(&restored.call(USER, NAME, b"tick")), 3);
    }

    #[test]
    fn a_pending_candidate_still_swaps_in_after_a_restore() {
        // Oracle: design #5964 §3.2, §3.3 — a candidate published before
        // the checkpoint activates at the restored host's next boundary
        // and takes over the active version's state.
        let v1 = interface("counter-u32");
        let first = counter(1, Fault::Healthy);
        let second = counter(10, Fault::Healthy);
        let mut host = host_expecting(&v1);
        host.publish(USER, NAME, &artifact(v1.clone(), first.clone()), 0)
            .unwrap();
        let _ = host.tick_boundary(USER, NAME);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 1);
        assert_eq!(returned(&host.call(USER, NAME, b"tick")), 2);
        let accepted = host
            .publish(USER, NAME, &artifact(v1, second.clone()), 0)
            .unwrap();
        assert_eq!(accepted.version, 2);

        let mut restored = reopened(&host, &module_store(&[first, second])).unwrap();
        assert!(restored.pending_instance(USER, NAME).is_some());
        assert_eq!(
            restored.tick_boundary(USER, NAME),
            BoundaryOutcome::Activated {
                version: 2,
                previous: Some(1)
            }
        );
        assert_eq!(returned(&restored.call(USER, NAME, b"tick")), 12);
    }

    #[test]
    fn a_checkpoint_refuses_missing_or_altered_modules() {
        // Oracle: modules are content-addressed, so a restore must get
        // exactly the bytes each held version was published with.
        let module = counter(1, Fault::Healthy);
        let hash = crate::world_cache::artifact_hash(&module);
        let mut host = FunctionHost::new(SandboxLimits::default());
        deploy(&mut host, NAME, module);

        assert_eq!(
            reopened(&host, &BTreeMap::new()).unwrap_err(),
            CheckpointError::MissingModule {
                module_hash: hash.clone()
            }
        );
        let altered = counter(2, Fault::Healthy);
        let mut store = BTreeMap::new();
        store.insert(hash.clone(), altered.clone());
        assert_eq!(
            reopened(&host, &store).unwrap_err(),
            CheckpointError::ModuleHashMismatch {
                expected: hash,
                actual: crate::world_cache::artifact_hash(&altered),
            }
        );
    }
}
