//! Minimal, capability-free Wasm runner for world state transitions.
//!
//! The guest ABI follows `examples/roc-world/ABI.md` (Plaza ABI v1, 16
//! allowlisted `plaza_*` exports plus linear `memory` and an optional trio
//! of compiler stack globals):
//! - Required core exports: `memory`, `plaza_alloc(i32) -> i32`,
//!   `plaza_free(i32, i32)`, `plaza_init(i64) -> i32`,
//!   `plaza_update(i32, i32, i32, i32) -> i32` (model, participant, ptr, len),
//!   `plaza_view(i32) -> i32`, and `plaza_out_len() -> i32`.
//! - Optional version/profile getters (validated before `plaza_init`):
//!   `plaza_abi_version() -> i32` (must return `1` when present; absent is
//!   admitted as legacy v1) and the paired `plaza_compiler_dialect_version()
//!   -> i32` + `plaza_state_codec_version() -> i32` getters (both or neither;
//!   both must return `1`).
//! - Optional projections and persistence: `plaza_layout(i32, i64, i64) ->
//!   i32` (falls back to `plaza_view`), `plaza_records(i32) -> i32`,
//!   `plaza_wants(i32) -> i32` (omitted by `platform-pure.roc`), paired
//!   `plaza_snapshot(i32) -> i32` + `plaza_restore(i32, i32) -> i32` (both or
//!   neither), and crash diagnostics `plaza_error_ptr() -> i32` +
//!   `plaza_error_len() -> i32` (up to 4096 bytes).
//!
//! Each world owns one persistent Wasmtime instance; the model pointer stays
//! inside its guest linear memory. The guest receives no imports: no WASI,
//! filesystem, sockets, clocks, or random source. This byte ABI is
//! deliberately separate from Roc's internal ABI; a versioned Roc platform
//! adapter must compile to this boundary.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use wasmtime::{
    Config, Engine, Instance, InstancePre, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TypedFunc,
};

/// Resource bounds applied to each guest invocation.
///
/// The definition lives in `id-core`'s `world_limits` since the Phase 1
/// crate split (#3447); re-exported here at its historical path.
pub use crate::world_limits::SandboxLimits;

/// Why an explicit guest ABI getter was refused before `plaza_init`.
///
/// Returned through [`Sandbox::instantiate`]'s `anyhow::Error`; callers can
/// downcast to this type without parsing Wasmtime diagnostics.
#[derive(Debug, thiserror::Error)]
pub enum AbiRefusal {
    /// The getter did not have the required function signature.
    #[error("guest `plaza_abi_version` must be `() -> i32`: {0}")]
    MalformedGetter(String),
    /// The getter trapped or exhausted the shared startup fuel budget.
    #[error("guest `plaza_abi_version` failed (trap or fuel exhausted): {0}")]
    GetterFailed(String),
    /// The getter returned an ABI version this runner does not support.
    #[error("unsupported guest ABI version {version}; this runner supports v{supported} only")]
    UnsupportedVersion {
        /// Version returned by the guest, including negative values.
        version: i32,
        /// The runner's supported ABI version.
        supported: u32,
    },
}

/// Why an explicit guest compiler-dialect or state-codec getter was refused
/// before `plaza_init`.
#[derive(Debug, thiserror::Error)]
pub enum GuestProfileRefusal {
    /// The guest exported only one half of the profile getter pair.
    #[error(
        "guest profile getters must be exported together; `{present}` is present but `{missing}` is absent"
    )]
    IncompletePair {
        /// The getter that was exported.
        present: &'static str,
        /// The getter that was absent.
        missing: &'static str,
    },
    /// A present getter did not have the required function signature.
    #[error("guest `{getter}` must be `() -> i32`: {diagnostic}")]
    MalformedGetter {
        /// The rejected getter name.
        getter: &'static str,
        /// Wasmtime's type diagnostic.
        diagnostic: String,
    },
    /// A present getter trapped or exhausted startup fuel.
    #[error("guest `{getter}` failed (trap or fuel exhausted): {diagnostic}")]
    GetterFailed {
        /// The getter that failed.
        getter: &'static str,
        /// The runtime diagnostic.
        diagnostic: String,
    },
    /// A getter returned a profile version this host does not support.
    #[error(
        "unsupported guest `{getter}` version {version}; this runner supports v{supported} only"
    )]
    UnsupportedVersion {
        /// The rejected getter name.
        getter: &'static str,
        /// Version returned by the guest, including negative values.
        version: i32,
        /// The runner's supported version.
        supported: u32,
    },
}

/// One kind of guest invocation, as counted by [`CallMetrics`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GuestCall {
    /// Module start and ABI/profile negotiation plus `plaza_init` for a new world.
    /// A hibernation wake records start/profile setup under the carried context
    /// and restores the model without rerunning `plaza_init`.
    Init,
    /// `plaza_update`, including the input allocation and free around it.
    Update,
    /// `plaza_view`; also the fallback of [`WorldInstance::layout_at`] when
    /// the guest exports no `plaza_layout`.
    View,
    /// `plaza_layout`.
    Layout,
    /// `plaza_records`.
    Records,
    /// `plaza_wants`.
    Wants,
    /// `plaza_snapshot`.
    Snapshot,
    /// `plaza_restore`, including the snapshot allocation and free around it.
    Restore,
}

impl GuestCall {
    /// Every call kind, in the order metrics are reported.
    pub const ALL: [Self; 8] = [
        Self::Init,
        Self::Update,
        Self::View,
        Self::Layout,
        Self::Records,
        Self::Wants,
        Self::Snapshot,
        Self::Restore,
    ];

    /// Stable lowercase name used in reports.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Update => "update",
            Self::View => "view",
            Self::Layout => "layout",
            Self::Records => "records",
            Self::Wants => "wants",
            Self::Snapshot => "snapshot",
            Self::Restore => "restore",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Init => 0,
            Self::Update => 1,
            Self::View => 2,
            Self::Layout => 3,
            Self::Records => 4,
            Self::Wants => 5,
            Self::Snapshot => 6,
            Self::Restore => 7,
        }
    }
}

/// Fuel spent by one kind of guest call over a world instance's lifetime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallStats {
    /// Calls made, including ones that trapped.
    pub calls: u64,
    /// Fuel spent across all calls.
    pub fuel_total: u64,
    /// Most fuel any single call spent.
    pub fuel_max: u64,
    /// Fuel the most recent call spent.
    pub fuel_last: u64,
}

/// Per-call-kind fuel statistics for one [`WorldInstance`].
///
/// A fixed array indexed by [`GuestCall`]: recording a call allocates and
/// locks nothing. In-memory only; never journaled, sent, or snapshotted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallMetrics {
    stats: [CallStats; GuestCall::ALL.len()],
}

impl CallMetrics {
    /// Statistics for `call`; all zero if it was never made.
    pub const fn get(&self, call: GuestCall) -> CallStats {
        self.stats[call.index()]
    }

    /// Every call kind with its statistics, in [`GuestCall::ALL`] order.
    pub fn iter(&self) -> impl Iterator<Item = (GuestCall, CallStats)> + '_ {
        GuestCall::ALL
            .into_iter()
            .map(|call| (call, self.get(call)))
    }

    fn record(&mut self, call: GuestCall, fuel: u64) {
        let stats = &mut self.stats[call.index()];
        stats.calls = stats.calls.saturating_add(1);
        stats.fuel_total = stats.fuel_total.saturating_add(fuel);
        stats.fuel_max = stats.fuel_max.max(fuel);
        stats.fuel_last = fuel;
    }

    /// Merge an earlier lifetime's totals before recording wake-time calls.
    fn include_prior(&mut self, prior: Self) {
        for call in GuestCall::ALL {
            let previous = prior.get(call);
            let current = &mut self.stats[call.index()];
            let current_calls = current.calls;
            current.calls = current.calls.saturating_add(previous.calls);
            current.fuel_total = current.fuel_total.saturating_add(previous.fuel_total);
            current.fuel_max = current.fuel_max.max(previous.fuel_max);
            if current_calls == 0 {
                current.fuel_last = previous.fuel_last;
            }
        }
    }
}

/// How many compiled guest modules [`compiled_module`] keeps. Unit
/// tests compile many modules on parallel threads; they keep more so
/// that one test's second compile is not evicted by its neighbours.
const COMPILED_MODULES_KEPT: usize = if cfg!(test) { 256 } else { 4 };

/// Recently compiled guest modules, keyed by runtime profile and the
/// BLAKE3 hash of their bytes, newest last (#13941). One dev-loop edit used to compile the
/// same candidate three times (the compiler's output validation, the
/// fixture gate and the candidate launch), and a Wasm compile is the
/// costliest step of each. Only the compiled code is shared: every
/// [`Sandbox::compile`] still applies its own limits and export
/// policy, and every instance gets its own store, fuel and memory.
static COMPILED_MODULES: std::sync::Mutex<Vec<((RuntimeProfile, [u8; 32]), Engine, Module)>> =
    std::sync::Mutex::new(Vec::new());

/// Engine and compilation-cache identity. Profiles are explicit: existing
/// callers keep legacy semantics. Only `StrictV1` is replay-certified.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuntimeProfile {
    /// Existing on-demand sandbox configuration (not replay-certified).
    #[default]
    LegacyV1,
    /// Bounded, CoW-initialized hub pool. Hosts must opt in explicitly.
    PooledHubV1,
    /// Replay-certified engine (IDEA-0616): on top of the legacy
    /// determinism pins it refuses relaxed SIMD and threads outright
    /// and initializes memory by copy rather than copy-on-write, so a
    /// certified compute phase cannot depend on any of them.
    StrictV1,
}

/// The determinism settings a [`RuntimeProfile::StrictV1`] engine
/// pins, in the shape a replay record states them (`id-pcap`'s
/// runtime profile carries the same four fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrictPins {
    /// NaN canonicalization is on.
    pub nan_canonicalization: bool,
    /// Relaxed SIMD is enabled.
    pub relaxed_simd: bool,
    /// Memory initialization is copy-on-write.
    pub memory_init_cow: bool,
    /// Wasm threads are enabled.
    pub wasm_threads: bool,
}

impl RuntimeProfile {
    /// Stable identity for hosts that key their own runtime caches.
    pub const fn runtime_profile_id(self) -> &'static str {
        match self {
            Self::LegacyV1 => "legacy-v1",
            Self::PooledHubV1 => "pooled-hub-v1",
            Self::StrictV1 => "strict-v1",
        }
    }

    /// The settings this profile pins for certified replay, or `None`
    /// for a profile that is not replay-certified.
    pub const fn strict_pins(self) -> Option<StrictPins> {
        match self {
            Self::StrictV1 => Some(StrictPins {
                nan_canonicalization: true,
                relaxed_simd: false,
                memory_init_cow: false,
                wasm_threads: false,
            }),
            Self::LegacyV1 | Self::PooledHubV1 => None,
        }
    }

    const fn cache_salt(self) -> &'static str {
        match self {
            Self::LegacyV1 => MODULE_CACHE_SALT,
            Self::PooledHubV1 => "cfg3-pooled-hub-v1",
            Self::StrictV1 => "cfg3-strict-v1",
        }
    }
}

const POOLED_HUB_SLOTS: u32 = 128;
const POOLED_HUB_MEMORY_BYTES: usize = 16 * 1024 * 1024;

fn profile_engine(profile: RuntimeProfile) -> Result<Engine> {
    // Share the allocator across ALL modules; a pool per module would
    // multiply the host's slot budget. Initialization failure is stable.
    static POOLED: std::sync::OnceLock<std::result::Result<Engine, String>> =
        std::sync::OnceLock::new();
    static STRICT: std::sync::OnceLock<std::result::Result<Engine, String>> =
        std::sync::OnceLock::new();
    let (cell, slots) = match profile {
        RuntimeProfile::LegacyV1 => return sandbox_engine(),
        RuntimeProfile::PooledHubV1 => (&POOLED, POOLED_HUB_SLOTS),
        RuntimeProfile::StrictV1 => (&STRICT, 0),
    };
    cell.get_or_init(|| new_sandbox_engine(profile, slots).map_err(|e| e.to_string()))
        .clone()
        .map_err(anyhow::Error::msg)
}

/// The engine every guest module is compiled under. This config is
/// identical on every call (the limits are applied per store at
/// instantiation), which is what makes both module caches sound:
/// codegen is a pure function of the module bytes under this fixed
/// config (see [`MODULE_CACHE_SALT`]).
fn sandbox_engine() -> Result<Engine> {
    new_sandbox_engine(RuntimeProfile::LegacyV1, POOLED_HUB_SLOTS)
}

fn new_sandbox_engine(profile: RuntimeProfile, slots: u32) -> Result<Engine> {
    let mut config = Config::new();
    if profile == RuntimeProfile::PooledHubV1 {
        let mut pool = wasmtime::PoolingAllocationConfig::default();
        pool.total_core_instances(slots)
            .total_memories(slots)
            .total_tables(slots)
            .max_memories_per_module(1)
            .max_tables_per_module(1)
            .max_memory_size(POOLED_HUB_MEMORY_BYTES);
        config.allocation_strategy(wasmtime::InstanceAllocationStrategy::Pooling(pool));
        config.memory_init_cow(true);
        config.memory_reservation(POOLED_HUB_MEMORY_BYTES as u64);
        config.memory_guard_size(32 * 1024 * 1024);
    }
    config.consume_fuel(true);
    // Quantum boundaries for the burn scheduler (#15577): see
    // [`GUEST_QUANTUM`]. Epoch checks spend no fuel, so a guest's
    // results and fuel accounting are the same with them as without.
    config.epoch_interruption(true);
    // Replay contract (#18745): a world is a deterministic fold over
    // its module hash, seed and journal, so guest execution must be
    // bit-identical on any hardware. Canonicalize every NaN to the
    // single canonical value and force the deterministic behaviour
    // of the relaxed-SIMD instructions, per Wasmtime's deterministic
    // execution guide — otherwise float-using guests can observe
    // platform-specific NaN payloads / relaxed-SIMD results and a
    // replayed journal can diverge from the live run. The NaN pass
    // only inserts checks around float operations, so the fuel
    // accounting of integer guests (every existing fixture) is
    // unchanged.
    config.cranelift_nan_canonicalization(true);
    config.relaxed_simd_deterministic(true);
    if let Some(pins) = profile.strict_pins() {
        config.cranelift_nan_canonicalization(pins.nan_canonicalization);
        config.wasm_relaxed_simd(pins.relaxed_simd);
        config.memory_init_cow(pins.memory_init_cow);
        // `pins.wasm_threads` is false by construction: this crate builds
        // wasmtime without its `threads` feature, so shared memory never
        // validates. The strict refusal test pins that.
    }
    config.max_wasm_stack(512 * 1024);
    config.wasm_multi_memory(false);
    config.wasm_memory64(false);
    let engine =
        Engine::new(&config).map_err(|e| anyhow::anyhow!("create Wasmtime engine: {e}"))?;
    tick_quanta(&engine);
    Ok(engine)
}

/// The burn scheduler's epoch-check interval (#15577). Long guest
/// calls reach the fuel-slice check at least this often; short calls
/// below `SHORT_GUEST_CALL_FUEL` finish without a permit queue round trip.
const GUEST_QUANTUM: std::time::Duration = std::time::Duration::from_micros(125);

/// Advance the epoch of `engine`, and of every other live sandbox
/// engine, once per [`GUEST_QUANTUM`], from one background thread
/// started with the first engine. Engines are held weakly, so a
/// dropped engine leaves the list at the next tick. If the thread
/// cannot be started, guest calls run to completion without
/// boundaries, as they did before quanta existed.
fn tick_quanta(engine: &Engine) {
    static ENGINES: std::sync::Mutex<Vec<wasmtime::EngineWeak>> = std::sync::Mutex::new(Vec::new());
    static TICKER: std::sync::Once = std::sync::Once::new();
    let lock = || {
        ENGINES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    lock().push(engine.weak());
    TICKER.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("id-guest-quantum".to_owned())
            .spawn(move || {
                loop {
                    std::thread::sleep(GUEST_QUANTUM);
                    lock().retain(|weak| {
                        weak.upgrade()
                            .map(|engine| engine.increment_epoch())
                            .is_some()
                    });
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "guest quantum ticker not started; guest calls run unsliced");
        }
    });
}

/// A store's guest call, as its quantum boundaries see it: the burn
/// permit the call holds, if it holds one (#15577).
type GuestTurn = std::sync::Arc<std::sync::Mutex<Option<crate::guest_burn::GuestBurnPermit>>>;

/// Accounting identity for the Wasm start and ABI setup that execute while
/// creating a store for a hibernation wake.
struct GuestInitAccounting {
    budget: std::sync::Arc<crate::guest_burn::GuestBurnBudget>,
    key: String,
    account: String,
}

fn acquire_init_permit(turn: &GuestTurn, accounting: GuestInitAccounting, fuel_limit: u64) {
    let acquire = || {
        accounting
            .budget
            .acquire_charged(&accounting.key, &accounting.account, fuel_limit)
    };
    let permit = if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(acquire)
    } else {
        acquire()
    };
    *lock_turn(turn) = Some(permit);
}

fn lock_turn(
    turn: &std::sync::Mutex<Option<crate::guest_burn::GuestBurnPermit>>,
) -> std::sync::MutexGuard<'_, Option<crate::guest_burn::GuestBurnPermit>> {
    turn.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Arm `store`'s quantum boundaries. A call that runs through an epoch
/// offers its permit at that time slice; calls that finish sooner have
/// no scheduler round trip. The guest's state and fuel are untouched.
fn arm_quanta<T: Send + 'static>(store: &mut Store<T>, turn: GuestTurn, fuel_limit: u64) {
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |context| {
        if let Some(permit) = lock_turn(&turn).as_mut() {
            let spent = fuel_limit.saturating_sub(context.get_fuel().unwrap_or(fuel_limit));
            permit.yield_turn_at_epoch(spent);
        }
        Ok(wasmtime::UpdateDeadline::Continue(1))
    });
}

/// The compiled module for `wasm` under [`sandbox_engine`]. With
/// `keep`, a module kept from an earlier compile of the same bytes in
/// this process is returned as is, and a new one is kept; otherwise,
/// and on a miss, it comes from [`load_or_compile_module`]. A failed
/// compile is not kept.
fn compiled_module(
    wasm: &[u8],
    cache_dir: Option<&Path>,
    keep: bool,
    profile: RuntimeProfile,
) -> Result<(Engine, Module)> {
    if !keep {
        let engine = profile_engine(profile)?;
        let module = load_or_compile_module(&engine, wasm, cache_dir, profile)?;
        return Ok((engine, module));
    }
    let key = (profile, *blake3::hash(wasm).as_bytes());
    // A poisoned lock only means another compile panicked while it
    // held the list; the entries in it are still whole.
    {
        let mut kept = COMPILED_MODULES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = kept.iter().position(|(hash, ..)| *hash == key) {
            let entry = kept.remove(index);
            let found = (entry.1.clone(), entry.2.clone());
            kept.push(entry);
            return Ok(found);
        }
    }
    let engine = profile_engine(profile)?;
    let module = load_or_compile_module(&engine, wasm, cache_dir, profile)?;
    let mut kept = COMPILED_MODULES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Two first compiles of the same bytes can race past the lookup
    // above. The one that inserts second takes the entry already kept,
    // so every caller of one key shares one compiled module.
    if let Some((_, kept_engine, kept_module)) = kept.iter().find(|(hash, ..)| *hash == key) {
        return Ok((kept_engine.clone(), kept_module.clone()));
    }
    if kept.len() >= COMPILED_MODULES_KEPT {
        kept.remove(0);
    }
    kept.push((key, engine.clone(), module.clone()));
    Ok((engine, module))
}

/// Validated, compiled, import-free Wasm module.
#[derive(Clone)]
pub struct Sandbox {
    engine: Engine,
    module: Module,
    pooled_pre: Option<std::sync::Arc<InstancePre<StoreLimits>>>,
    limits: SandboxLimits,
    profile: RuntimeProfile,
}

impl std::fmt::Debug for Sandbox {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Sandbox")
            .field("engine", &self.engine)
            .field("module", &self.module)
            .field("has_pooled_pre", &self.pooled_pre.is_some())
            .field("limits", &self.limits)
            .field("profile", &self.profile)
            .finish()
    }
}

/// Environment variable naming the guest-module compilation cache
/// directory. Unset (or empty): a per-machine directory under the OS
/// temp dir. `off`: the cache is disabled. Any other value: that
/// directory — hosts that want the cache to survive reboots point it
/// at a durable per-machine directory.
const MODULE_CACHE_ENV: &str = "ID_WORLDS_MODULE_CACHE_DIR";

/// Salt in every cache file name. It stands for the `Config` built in
/// [`sandbox_engine`] (fuel on, 512 KiB max stack, no multi-memory,
/// no memory64, NaN canonicalization and deterministic relaxed SIMD
/// on): any change to that config must bump this value. The wasmtime
/// version needs no representation here — [`Module::deserialize`]
/// refuses bytes precompiled for an incompatible engine or wasmtime
/// version, and such an entry is simply recompiled.
///
/// `cfg3`: the determinism options of #18745 join the config, so no
/// module compiled under the pre-determinism configuration is
/// reused. `cfg2`: entries are bound to the module bytes they were
/// built from (#15334 follow-up). `cfg1` entries could hold another
/// module's code (see [`store_cached_module`]), so none is read.
const MODULE_CACHE_SALT: &str = "cfg3";

/// Total size bound for the cache directory. When a new entry would
/// push the directory past the bound, oldest entries are evicted
/// until it fits. Best-effort: eviction failure never fails a write,
/// and a write failure never fails a compile.
const MODULE_CACHE_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// The compilation cache directory for [`Sandbox::compile`], or
/// `None` when the cache is disabled (see [`MODULE_CACHE_ENV`]).
fn module_cache_dir() -> Option<PathBuf> {
    match std::env::var_os(MODULE_CACHE_ENV) {
        None => Some(std::env::temp_dir().join("id-worlds-module-cache")),
        Some(value) => {
            if value.is_empty() {
                Some(std::env::temp_dir().join("id-worlds-module-cache"))
            } else if value == "off" {
                None
            } else {
                Some(PathBuf::from(value))
            }
        }
    }
}

/// Cache file name for `wasm`: the salt plus the hex SHA-256 of the
/// module bytes. Compilation under [`Sandbox::compile_with_cache`]'s
/// fixed config is a pure function of the bytes, so the digest is
/// the whole key.
#[cfg(test)]
fn module_cache_key(wasm: &[u8]) -> String {
    module_cache_key_for_profile(wasm, RuntimeProfile::LegacyV1)
}

fn module_cache_key_for_profile(wasm: &[u8], profile: RuntimeProfile) -> String {
    use sha2::Digest as _;
    use std::fmt::Write as _;
    let digest = sha2::Sha256::digest(wasm);
    let salt = profile.cache_salt();
    let mut key = String::with_capacity(salt.len() + 1 + digest.len() * 2 + 6);
    key.push_str(salt);
    key.push('-');
    for byte in digest {
        let _ = write!(key, "{byte:02x}");
    }
    key.push_str(".cwasm");
    key
}

/// Load the precompiled form of `wasm` from the cache entry at
/// `path`, or `None` on any doubt: unreadable file, truncated or
/// corrupt contents (the stored SHA-256 of the payload must match),
/// an entry built from other module bytes (the stored SHA-256 of the
/// source module must be `wasm`'s), or bytes [`Module::deserialize`]
/// rejects as incompatible with `engine`. `None` always means
/// "compile fresh", never an error.
#[allow(unsafe_code)]
fn load_cached_module(engine: &Engine, wasm: &[u8], path: &Path) -> Option<Module> {
    use sha2::Digest as _;
    let raw = std::fs::read(path).ok()?;
    let (source, rest) = raw.split_at_checked(32)?;
    let (checksum, payload) = rest.split_at_checked(32)?;
    if sha2::Sha256::digest(wasm).as_slice() != source
        || sha2::Sha256::digest(payload).as_slice() != checksum
    {
        return None;
    }
    // Safety: the payload comes from our own cache directory and is
    // integrity-checked against the checksum stored with it above,
    // so it is bytes this process (or a sibling on the same machine)
    // wrote from `Engine::precompile_module`. `deserialize` itself
    // validates that the bytes are a precompiled module compatible
    // with this engine and wasmtime version and errors otherwise;
    // any error is treated as a cache miss by the caller.
    unsafe { Module::deserialize(engine, payload) }.ok()
}

/// Best-effort write of `payload`, the precompiled form of `wasm`, to
/// the cache entry at `path`, framed as the SHA-256 of `wasm`, the
/// SHA-256 of the payload, then the payload. Every failure is ignored:
/// the cache is an optimisation, and a compile that succeeded must not
/// fail because its cache write did.
///
/// Each write stages under a name no other write shares, in this
/// process or any other. A staging name shared by the threads of one
/// process let two concurrent compiles of different modules swap
/// payloads: one entry then held the other module's code under a
/// valid checksum, and a later hit ran the wrong guest.
fn store_cached_module(wasm: &[u8], payload: &[u8], path: &Path) {
    use sha2::Digest as _;
    static STAGING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut framed = Vec::with_capacity(64 + payload.len());
    framed.extend_from_slice(&sha2::Sha256::digest(wasm));
    framed.extend_from_slice(&sha2::Sha256::digest(payload));
    framed.extend_from_slice(payload);
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    evict_cache_to_fit(dir, framed.len() as u64);
    // Write beside the entry and rename over it, so a concurrent
    // reader never sees a partial file.
    let staging = dir.join(format!(
        ".staging-{}-{}",
        std::process::id(),
        STAGING.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if std::fs::write(&staging, &framed).is_ok() && std::fs::rename(&staging, path).is_err() {
        let _ = std::fs::remove_file(&staging);
    }
}

/// Remove oldest cache entries in `dir` until a new entry of
/// `incoming` bytes fits under [`MODULE_CACHE_MAX_BYTES`].
/// Best-effort throughout.
fn evict_cache_to_fit(dir: &Path, incoming: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "cwasm") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        total += metadata.len();
        let modified = metadata
            .modified()
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        files.push((modified, metadata.len(), path));
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total + incoming <= MODULE_CACHE_MAX_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

/// Obtain the compiled module for `wasm`: a cache hit when
/// `cache_dir` names an entry that loads, otherwise a fresh compile
/// whose precompiled form is then cached best-effort. The fresh
/// compile runs once: with a cache, the module is loaded from the
/// very bytes that are cached, rather than compiled a second time to
/// produce them (#13941).
#[allow(unsafe_code)]
fn load_or_compile_module(
    engine: &Engine,
    wasm: &[u8],
    cache_dir: Option<&Path>,
    profile: RuntimeProfile,
) -> Result<Module> {
    fn compile_error(e: impl std::fmt::Display) -> anyhow::Error {
        anyhow::anyhow!("compile Wasm module: {e}")
    }
    let Some(entry) = cache_dir.map(|dir| dir.join(module_cache_key_for_profile(wasm, profile)))
    else {
        return Module::new(engine, wasm).map_err(compile_error);
    };
    if let Some(module) = load_cached_module(engine, wasm, &entry) {
        return Ok(module);
    }
    let payload = engine.precompile_module(wasm).map_err(compile_error)?;
    // Safety: `payload` was produced just above by
    // `Engine::precompile_module` on this same engine and has not left
    // this process's memory, so it is exactly the precompiled form
    // `deserialize` expects.
    let module = unsafe { Module::deserialize(engine, &payload) }.map_err(compile_error)?;
    store_cached_module(wasm, &payload, &entry);
    Ok(module)
}

impl Sandbox {
    /// Compile and validate a guest module against the no-import policy.
    pub fn compile(wasm: &[u8], limits: SandboxLimits) -> Result<Self> {
        Self::compile_with_profile(wasm, limits, RuntimeProfile::LegacyV1)
    }

    /// Compile under an explicit runtime profile. PooledHubV1 has a
    /// process-wide budget of 128 resident instances, each at most 16 MiB.
    /// Pool exhaustion is an instantiation error; hibernation is host-owned.
    pub fn compile_with_profile(
        wasm: &[u8],
        limits: SandboxLimits,
        profile: RuntimeProfile,
    ) -> Result<Self> {
        Self::compile_kept(wasm, limits, module_cache_dir().as_deref(), true, profile)
    }

    /// Profile identity, including when this sandbox came from a cache hit.
    pub fn runtime_profile(&self) -> RuntimeProfile {
        self.profile
    }

    /// [`Sandbox::compile`] over an explicit compilation cache
    /// directory (`None` disables the cache). The seam exists for
    /// tests, which must not share cache state through the
    /// process-wide environment or temp dir.
    #[cfg(test)]
    fn compile_with_cache(
        wasm: &[u8],
        limits: SandboxLimits,
        cache_dir: Option<&Path>,
    ) -> Result<Self> {
        Self::compile_kept(wasm, limits, cache_dir, false, RuntimeProfile::LegacyV1)
    }

    /// The body of [`Sandbox::compile`]. `keep` puts the compiled
    /// module in the in-process list [`compiled_module`] serves from;
    /// the test-only `compile_with_cache` leaves it out so that its tests
    /// see the on-disk cache alone.
    fn compile_kept(
        wasm: &[u8],
        limits: SandboxLimits,
        cache_dir: Option<&Path>,
        keep: bool,
        profile: RuntimeProfile,
    ) -> Result<Self> {
        ensure!(
            wasm.len() <= limits.module_bytes,
            "guest module exceeds {} bytes",
            limits.module_bytes
        );
        ensure!(limits.fuel > 0, "sandbox fuel must be nonzero");
        ensure!(
            limits.memory_bytes >= 64 * 1024,
            "sandbox memory limit must be at least one Wasm page"
        );
        ensure!(
            limits.message_bytes > 0,
            "sandbox message limit must be nonzero"
        );

        // A kept or cached module is the identical compiled code; the
        // ABI validation below runs on it exactly as on a fresh compile.
        let (engine, module) = compiled_module(wasm, cache_dir, keep, profile)?;
        let imports: Vec<_> = module
            .imports()
            .map(|i| format!("{}::{}", i.module(), i.name()))
            .collect();
        ensure!(
            imports.is_empty(),
            "guest imports are not allowed: {}",
            imports.join(", ")
        );
        let mut exports = std::collections::HashSet::new();
        // Roc's default Wasm32 linker exports these together. Validate even
        // on cache hits and never use guest stack values for host bounds.
        let mut stack_globals = 0;
        for export in module.exports() {
            let name = export.name();
            if matches!(name, "__stack_pointer" | "__stack_low" | "__stack_high") {
                ensure!(
                    matches!(
                        export.ty(),
                        wasmtime::ExternType::Global(ty)
                            if ty.content().is_i32()
                                && ty.mutability().is_var() == (name == "__stack_pointer")
                    ),
                    "invalid Roc stack global `{name}`"
                );
                stack_globals += 1;
                continue;
            }
            ensure!(
                matches!(
                    export.name(),
                    "memory"
                        | "plaza_abi_version"
                        | "plaza_compiler_dialect_version"
                        | "plaza_state_codec_version"
                        | "plaza_alloc"
                        | "plaza_init"
                        | "plaza_update"
                        | "plaza_free"
                        | "plaza_view"
                        | "plaza_layout"
                        | "plaza_records"
                        | "plaza_wants"
                        | "plaza_snapshot"
                        | "plaza_restore"
                        | "plaza_out_len"
                        | "plaza_error_ptr"
                        | "plaza_error_len"
                ),
                "guest export `{}` is not in the ABI allowlist",
                export.name()
            );
            exports.insert(export.name());
        }
        // Wasm validation guarantees unique export names.
        ensure!(
            matches!(stack_globals, 0 | 3),
            "incomplete Roc stack globals"
        );
        for required in [
            "memory",
            "plaza_alloc",
            "plaza_free",
            "plaza_init",
            "plaza_update",
            "plaza_view",
            "plaza_out_len",
        ] {
            ensure!(
                exports.contains(required),
                "guest module is missing required export `{required}`"
            );
        }
        // Checkpointing needs both halves of the pair.
        ensure!(
            exports.contains("plaza_snapshot") == exports.contains("plaza_restore"),
            "guest must export both `plaza_snapshot` and `plaza_restore`, or neither"
        );
        let pooled_pre = if profile == RuntimeProfile::PooledHubV1 {
            Some(Self::prepare_pooled(&engine, &module)?)
        } else {
            None
        };
        Ok(Self {
            engine,
            module,
            pooled_pre,
            limits,
            profile,
        })
    }

    fn prepare_pooled(
        engine: &Engine,
        module: &Module,
    ) -> Result<std::sync::Arc<InstancePre<StoreLimits>>> {
        // Keep the linker empty: it must not close over host imports or
        // anything tied to one world's store.
        Linker::<StoreLimits>::new(engine)
            .instantiate_pre(module)
            .map(std::sync::Arc::new)
            .map_err(|e| anyhow::anyhow!("prepare import-free pooled guest: {e}"))
    }

    /// Create an isolated, long-lived guest instance for a new world.
    pub fn instantiate(&self, seed: u64) -> Result<WorldInstance> {
        self.instantiate_with_mode(seed, true, None)
    }

    /// Create a fresh store for a snapshot restore without running the
    /// guest's initial-state constructor again. Start/ABI setup uses the
    /// carried burn/account identity; `plaza_restore` runs later under the
    /// restored per-world context.
    fn instantiate_for_restore(
        &self,
        seed: u64,
        init_accounting: GuestInitAccounting,
    ) -> Result<WorldInstance> {
        self.instantiate_with_mode(seed, false, Some(init_accounting))
    }

    fn instantiate_with_mode(
        &self,
        seed: u64,
        initialize: bool,
        init_accounting: Option<GuestInitAccounting>,
    ) -> Result<WorldInstance> {
        let state = StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes)
            .table_elements(10_000)
            .instances(1)
            .tables(1)
            .memories(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&self.engine, state);
        store.limiter(|limits| limits);
        store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("set guest fuel: {e}"))?;
        let turn = GuestTurn::default();
        arm_quanta(&mut store, std::sync::Arc::clone(&turn), self.limits.fuel);
        let has_init_permit = init_accounting.is_some();
        if let Some(accounting) = init_accounting {
            acquire_init_permit(&turn, accounting, self.limits.fuel);
        }

        let instance = match &self.pooled_pre {
            Some(prepared) => prepared.instantiate(&mut store),
            None => Instance::new(&mut store, &self.module, &[]),
        }
        .map_err(|e| {
            anyhow::anyhow!("instantiate guest (start functions are fuel-limited): {e}")
        })?;
        // Missing getter means legacy v1. Check export presence, not just
        // get_func: a non-function export must fail rather than opt out.
        if instance
            .get_export(&mut store, "plaza_abi_version")
            .is_some()
        {
            let getter = instance
                .get_typed_func::<(), i32>(&mut store, "plaza_abi_version")
                .map_err(|e| AbiRefusal::MalformedGetter(e.to_string()))?;
            let version = getter
                .call(&mut store, ())
                .map_err(|e| AbiRefusal::GetterFailed(e.to_string()))?;
            if version != crate::program_bundle::PLAZA_ABI_VERSION as i32 {
                return Err(AbiRefusal::UnsupportedVersion {
                    version,
                    supported: crate::program_bundle::PLAZA_ABI_VERSION,
                }
                .into());
            }
        }
        validate_guest_profile(&mut store, &instance)?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| anyhow::anyhow!("guest must export linear memory as `memory`"))?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "plaza_alloc")
            .map_err(|e| anyhow::anyhow!("guest must export `plaza_alloc(i32) -> i32`: {e}"))?;
        let free = instance
            .get_typed_func::<(i32, i32), ()>(&mut store, "plaza_free")
            .map_err(|e| anyhow::anyhow!("guest must export `plaza_free(i32, i32)`: {e}"))?;
        let init = instance
            .get_typed_func::<i64, i32>(&mut store, "plaza_init")
            .map_err(|e| anyhow::anyhow!("guest must export `plaza_init(i64) -> i32`: {e}"))?;
        let update = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&mut store, "plaza_update")
            .map_err(|e| {
                anyhow::anyhow!("guest must export `plaza_update(i32, i32, i32, i32) -> i32`: {e}")
            })?;
        let view = instance
            .get_typed_func::<i32, i32>(&mut store, "plaza_view")
            .map_err(|e| anyhow::anyhow!("guest must export `plaza_view(i32) -> i32`: {e}"))?;
        // Optional: lay the presentation out for a connection's viewport.
        let layout = if instance.get_func(&mut store, "plaza_layout").is_some() {
            Some(
                instance
                    .get_typed_func::<(i32, i64, i64), i32>(&mut store, "plaza_layout")
                    .map_err(|e| {
                        anyhow::anyhow!(
                            "guest `plaza_layout` must be `(i32, i64, i64) -> i32`: {e}"
                        )
                    })?,
            )
        } else {
            None
        };
        let out_len = instance
            .get_typed_func::<(), i32>(&mut store, "plaza_out_len")
            .map_err(|e| anyhow::anyhow!("guest must export `plaza_out_len() -> i32`: {e}"))?;
        // Optional: a pure projection of the model into structured records.
        let records = if instance.get_func(&mut store, "plaza_records").is_some() {
            Some(
                instance
                    .get_typed_func::<i32, i32>(&mut store, "plaza_records")
                    .map_err(|e| {
                        anyhow::anyhow!("guest `plaza_records` must be `(i32) -> i32`: {e}")
                    })?,
            )
        } else {
            None
        };
        // Optional: what the program wants from the server (see world_caps).
        let wants = if instance.get_func(&mut store, "plaza_wants").is_some() {
            Some(
                instance
                    .get_typed_func::<i32, i32>(&mut store, "plaza_wants")
                    .map_err(|e| {
                        anyhow::anyhow!("guest `plaza_wants` must be `(i32) -> i32`: {e}")
                    })?,
            )
        } else {
            None
        };
        // Optional pair: serialize the model, and rebuild it from that text.
        let (snapshot, restore) = if instance.get_func(&mut store, "plaza_snapshot").is_some() {
            let snapshot = instance
                .get_typed_func::<i32, i32>(&mut store, "plaza_snapshot")
                .map_err(|e| {
                    anyhow::anyhow!("guest `plaza_snapshot` must be `(i32) -> i32`: {e}")
                })?;
            let restore = instance
                .get_typed_func::<(i32, i32), i32>(&mut store, "plaza_restore")
                .map_err(|e| {
                    anyhow::anyhow!("guest `plaza_restore` must be `(i32, i32) -> i32`: {e}")
                })?;
            (Some(snapshot), Some(restore))
        } else {
            (None, None)
        };
        let error_ptr = if instance.get_func(&mut store, "plaza_error_ptr").is_some() {
            Some(
                instance
                    .get_typed_func::<(), i32>(&mut store, "plaza_error_ptr")
                    .map_err(|e| {
                        anyhow::anyhow!("guest `plaza_error_ptr` has invalid signature: {e}")
                    })?,
            )
        } else {
            None
        };
        let error_len = if instance.get_func(&mut store, "plaza_error_len").is_some() {
            Some(
                instance
                    .get_typed_func::<(), i32>(&mut store, "plaza_error_len")
                    .map_err(|e| {
                        anyhow::anyhow!("guest `plaza_error_len` has invalid signature: {e}")
                    })?,
            )
        } else {
            None
        };

        let model = if initialize {
            init.call(&mut store, seed.cast_signed()).map_err(|e| {
                anyhow::anyhow!("guest `plaza_init` failed (trap or fuel exhausted): {e}")
            })?
        } else {
            // A snapshot restore replaces the model. Running `plaza_init`
            // would execute guest code outside the carried world accounting
            // context and could reset non-model state before restore.
            0
        };
        // Start and ABI/profile negotiation always run in the fresh store;
        // new worlds additionally run `plaza_init`. Restore-only setup uses
        // its carried burn permit and records fuel without rerunning init.
        let mut metrics = CallMetrics::default();
        let init_fuel = fuel_spent(&store, self.limits.fuel);
        if !has_init_permit && (initialize || init_fuel > 0) {
            metrics.record(GuestCall::Init, init_fuel);
        }
        let mut world = WorldInstance {
            runner: self.clone(),
            seed,
            limits: self.limits,
            metrics,
            fuel_rate: None,
            #[cfg(test)]
            fuel_now: None,
            trap_fuel: None,
            burn_budget: crate::guest_burn::GuestBurnBudget::shared(),
            charge_key: next_guest_charge_key(),
            charge_config: crate::account_charge::WorldChargeConfig::default(),
            account_registry: None,
            creator_account: None,
            caller_account: None,
            active_permit: turn,
            store,
            memory,
            alloc,
            free,
            update,
            view,
            layout,
            records,
            wants,
            snapshot,
            restore,
            out_len,
            error_ptr,
            error_len,
            model,
            poisoned: false,
        };
        if has_init_permit {
            if initialize || init_fuel > 0 {
                world.settle(GuestCall::Init);
            } else if let Some(permit) = lock_turn(&world.active_permit).take() {
                // No start or ABI code ran, so there is no call to count.
                permit.settle(0);
            }
        }
        Ok(world)
    }
}

fn validate_guest_profile(store: &mut Store<StoreLimits>, instance: &Instance) -> Result<()> {
    const DIALECT: &str = "plaza_compiler_dialect_version";
    const CODEC: &str = "plaza_state_codec_version";
    let has_dialect = instance.get_export(&mut *store, DIALECT).is_some();
    let has_codec = instance.get_export(&mut *store, CODEC).is_some();
    match (has_dialect, has_codec) {
        (false, false) => return Ok(()), // Legacy guest profile.
        (true, false) => {
            return Err(GuestProfileRefusal::IncompletePair {
                present: DIALECT,
                missing: CODEC,
            }
            .into());
        }
        (false, true) => {
            return Err(GuestProfileRefusal::IncompletePair {
                present: CODEC,
                missing: DIALECT,
            }
            .into());
        }
        (true, true) => {}
    }

    for (getter_name, supported) in [
        (
            DIALECT,
            crate::program_bundle::PLAZA_COMPILER_DIALECT_VERSION,
        ),
        (CODEC, crate::program_bundle::PLAZA_STATE_CODEC_VERSION),
    ] {
        let getter = instance
            .get_typed_func::<(), i32>(&mut *store, getter_name)
            .map_err(|error| GuestProfileRefusal::MalformedGetter {
                getter: getter_name,
                diagnostic: error.to_string(),
            })?;
        let version =
            getter
                .call(&mut *store, ())
                .map_err(|error| GuestProfileRefusal::GetterFailed {
                    getter: getter_name,
                    diagnostic: error.to_string(),
                })?;
        if version != supported as i32 {
            return Err(GuestProfileRefusal::UnsupportedVersion {
                getter: getter_name,
                version,
                supported,
            }
            .into());
        }
    }
    Ok(())
}

/// Persistent guest state for a single authoritative world.
pub struct WorldInstance {
    /// The compiled module, so a snapshot can be proven on a probe instance.
    runner: Sandbox,
    seed: u64,
    limits: SandboxLimits,
    metrics: CallMetrics,
    /// The owning account's fuel-rate budget (#1067, F12.10), when the
    /// host installed one for this world. Every [`Self::update`]
    /// admission charges it the invocation's fuel allowance; `None` —
    /// every host that has not wired account quotas yet — leaves
    /// invocation admission exactly as it was before F12.10.
    fuel_rate: Option<id_caps::account_quota::FuelRateBudget>,
    /// Test-only admission clock (#1067): when set,
    /// [`Self::charge_fuel_rate`] charges at this instant instead of
    /// `Instant::now()`, so admission tests can pin the budget's
    /// window — or step it by hand — instead of racing the wall
    /// clock. `None` everywhere except tests that set it.
    #[cfg(test)]
    fuel_now: Option<std::time::Instant>,
    /// Fuel a trapped call had spent, captured before the diagnostic getters
    /// refill the store; taken by [`Self::settle`].
    trap_fuel: Option<u64>,
    /// The burn budget this guest's calls are admitted against
    /// (#1067): the process-wide shared budget unless the
    /// composition layer substitutes a dedicated one.
    burn_budget: std::sync::Arc<crate::guest_burn::GuestBurnBudget>,
    /// The key this guest's burns are charged to: the world id where
    /// the composition layer knows it, else a unique per-instance
    /// label (a live world has exactly one live instance, so the
    /// two coincide while the world is live).
    charge_key: String,
    /// The world's local charge configuration (#1067 quotas): its
    /// charging mode and explicit account, used unless the account
    /// registry has an entry for this world. See
    /// [`crate::account_charge`].
    charge_config: crate::account_charge::WorldChargeConfig,
    /// The admin world→account registry the composition layer
    /// installed, where it installed one.
    account_registry: Option<std::sync::Arc<crate::account_charge::WorldAccountRegistry>>,
    /// The world's recorded creator account, where it carries one.
    creator_account: Option<String>,
    /// The calling account this guest's calls are charged to under
    /// the default mode, where the composition layer knows it.
    caller_account: Option<String>,
    /// The permit of the call currently inside
    /// [`Self::run_guest_call`]; taken and settled by
    /// [`Self::settle`] with the call's measured fuel spend, the
    /// same shape as `trap_fuel`. Shared with the store's quantum
    /// boundaries, which yield it mid-call (#15577).
    active_permit: GuestTurn,
    store: Store<StoreLimits>,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    free: TypedFunc<(i32, i32), ()>,
    update: TypedFunc<(i32, i32, i32, i32), i32>,
    view: TypedFunc<i32, i32>,
    layout: Option<TypedFunc<(i32, i64, i64), i32>>,
    records: Option<TypedFunc<i32, i32>>,
    wants: Option<TypedFunc<i32, i32>>,
    snapshot: Option<TypedFunc<i32, i32>>,
    restore: Option<TypedFunc<(i32, i32), i32>>,
    out_len: TypedFunc<(), i32>,
    error_ptr: Option<TypedFunc<(), i32>>,
    error_len: Option<TypedFunc<(), i32>>,
    model: i32,
    poisoned: bool,
}

impl std::fmt::Debug for WorldInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorldInstance")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// Why a live guest could not be hibernated. The refused instance is kept
/// inside [`HibernationRefusal`] so the caller can continue serving it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HibernationRefusalReason {
    /// Only the explicitly pooled profile releases a reusable slot.
    NotPooledHub,
    /// Failed guests cannot safely yield their current state.
    Poisoned,
    /// The guest did not export both `plaza_snapshot` and `plaza_restore`.
    NoSnapshotRestore,
    /// A guest call still owns its turn permit.
    GuestCallInProgress,
    /// Snapshot execution failed; the original instance is returned.
    SnapshotFailed(String),
}

impl std::fmt::Display for HibernationRefusalReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPooledHub => f.write_str("hibernation requires PooledHubV1"),
            Self::Poisoned => f.write_str("poisoned guest cannot be hibernated"),
            Self::NoSnapshotRestore => {
                f.write_str("guest must export both plaza_snapshot and plaza_restore")
            }
            Self::GuestCallInProgress => f.write_str("guest call is still in progress"),
            Self::SnapshotFailed(reason) => write!(f, "guest snapshot failed: {reason}"),
        }
    }
}

/// A hibernation refusal that retains the original instance for the caller's
/// recovery path. A snapshot trap can leave that instance poisoned.
#[must_use = "recover the retained instance with into_world"]
pub struct HibernationRefusal {
    world: WorldInstance,
    reason: HibernationRefusalReason,
}

impl std::fmt::Debug for HibernationRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HibernationRefusal")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

impl HibernationRefusal {
    /// The refusal reason.
    pub const fn reason(&self) -> &HibernationRefusalReason {
        &self.reason
    }

    /// Recover the retained instance. When `reason()` is `SnapshotFailed`,
    /// its poisoned state requires the normal journal/recovery path.
    pub fn into_world(self) -> WorldInstance {
        self.world
    }
}

impl std::fmt::Display for HibernationRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.reason)
    }
}

impl std::error::Error for HibernationRefusal {}

/// Guest and accounting state with no live Wasmtime `Store` or linear memory.
/// It is an in-memory turn-boundary value, not a durable journal checkpoint.
#[must_use = "a hibernated world must be retained to wake it later"]
pub struct HibernatedWorld {
    runner: Sandbox,
    seed: u64,
    snapshot: Vec<u8>,
    metrics: CallMetrics,
    fuel_rate: Option<id_caps::account_quota::FuelRateBudget>,
    #[cfg(test)]
    fuel_now: Option<std::time::Instant>,
    burn_budget: std::sync::Arc<crate::guest_burn::GuestBurnBudget>,
    charge_key: String,
    charge_config: crate::account_charge::WorldChargeConfig,
    account_registry: Option<std::sync::Arc<crate::account_charge::WorldAccountRegistry>>,
    creator_account: Option<String>,
    caller_account: Option<String>,
}

impl std::fmt::Debug for HibernatedWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HibernatedWorld")
            .field("profile", &self.runner.runtime_profile())
            .field("snapshot_bytes", &self.snapshot.len())
            .finish_non_exhaustive()
    }
}

impl HibernatedWorld {
    /// Current guest snapshot size, for bounded-memory accounting.
    pub fn snapshot_bytes(&self) -> usize {
        self.snapshot.len()
    }

    /// Rebuild this guest in a fresh pooled slot and restore its state.
    ///
    /// On a full pool or guest restore error, the failure returns the
    /// hibernated value so the caller can retry without losing the snapshot.
    pub fn wake(mut self) -> std::result::Result<WorldInstance, HibernationWakeFailure> {
        let charge_config = self
            .account_registry
            .as_deref()
            .and_then(|registry| registry.config_for(&self.charge_key))
            .cloned()
            .unwrap_or_else(|| self.charge_config.clone());
        let account = match crate::account_charge::resolve_charge_account(
            &self.charge_key,
            &charge_config,
            self.creator_account.as_deref(),
            self.caller_account.as_deref(),
        ) {
            Ok(account) => account,
            Err(error) => {
                return Err(HibernationWakeFailure {
                    hibernated: self,
                    reason: error.to_string(),
                });
            }
        };
        let init_accounting = GuestInitAccounting {
            budget: std::sync::Arc::clone(&self.burn_budget),
            key: self.charge_key.clone(),
            account,
        };
        let mut world = match self
            .runner
            .instantiate_for_restore(self.seed, init_accounting)
        {
            Ok(world) => world,
            Err(error) => {
                return Err(HibernationWakeFailure {
                    hibernated: self,
                    reason: error.to_string(),
                });
            }
        };
        // Keep setup fuel from this wake and all prior guest-call totals.
        // Snapshot restore runs below under the carried world context.
        world.metrics.include_prior(self.metrics);
        world.fuel_rate = self.fuel_rate.clone();
        #[cfg(test)]
        {
            world.fuel_now = self.fuel_now;
        }
        world.burn_budget = std::sync::Arc::clone(&self.burn_budget);
        world.charge_key.clone_from(&self.charge_key);
        world.charge_config.clone_from(&self.charge_config);
        world.account_registry.clone_from(&self.account_registry);
        world.creator_account.clone_from(&self.creator_account);
        world.caller_account.clone_from(&self.caller_account);

        if let Err(error) = world.restore(&self.snapshot) {
            let snapshot = std::mem::take(&mut self.snapshot);
            return Err(HibernationWakeFailure {
                hibernated: world.into_hibernated(snapshot),
                reason: error.to_string(),
            });
        }
        Ok(world)
    }
}

/// A failed wake retains the snapshot payload so the caller can retry or
/// report the failure without losing the hibernated world.
#[must_use = "retry or report the preserved hibernated world"]
pub struct HibernationWakeFailure {
    hibernated: HibernatedWorld,
    reason: String,
}

impl std::fmt::Debug for HibernationWakeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HibernationWakeFailure")
            .field("reason", &self.reason)
            .field("hibernated", &self.hibernated)
            .finish()
    }
}

impl HibernationWakeFailure {
    /// Why the active pooled slot could not be reacquired/restored.
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Recover the snapshot for a later retry.
    pub fn into_hibernated(self) -> HibernatedWorld {
        self.hibernated
    }
}

impl std::fmt::Display for HibernationWakeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "could not wake pooled guest: {}", self.reason)
    }
}

impl std::error::Error for HibernationWakeFailure {}

/// Fuel the store has spent since it was last set to `limit`. A call that
/// exhausted its fuel leaves the store at zero, which reads as the full limit.
fn fuel_spent(store: &Store<StoreLimits>, limit: u64) -> u64 {
    limit.saturating_sub(store.get_fuel().unwrap_or(limit))
}

/// Unique default charge key for a guest instance whose composition
/// layer did not name one (see [`WorldInstance::set_charge_key`]).
fn next_guest_charge_key() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "guest-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

impl WorldInstance {
    /// Fuel statistics per guest call kind since this instance was created.
    /// In-memory only: never journaled, sent on the wire, or snapshotted.
    pub const fn metrics(&self) -> &CallMetrics {
        &self.metrics
    }

    /// Install the owning account's fuel-rate budget (#1067, F12.10).
    ///
    /// From the next [`Self::update`] on, every invocation admission
    /// charges this budget the invocation's fuel allowance, and an
    /// account at its rate has its updates refused until the budget's
    /// window rolls. Installing replaces any budget already installed;
    /// the replaced budget's accounting is discarded with it. Hosts
    /// that never call this leave the instance uncharged, exactly as
    /// before F12.10.
    pub fn set_fuel_rate_budget(&mut self, budget: id_caps::account_quota::FuelRateBudget) {
        self.fuel_rate = Some(budget);
    }

    /// The installed fuel-rate budget, if any (#1067). For reporting:
    /// its counters say what the account was charged at admission,
    /// which is deliberately not the metered consumption in
    /// [`Self::metrics`].
    pub const fn fuel_rate_budget(&self) -> Option<&id_caps::account_quota::FuelRateBudget> {
        self.fuel_rate.as_ref()
    }

    /// Charge this invocation's fuel allowance against the owning
    /// account's rate budget (#1067), when one is installed.
    ///
    /// Admission control, priced at the allowance: the store is about
    /// to be handed `limits.fuel`, so that is what the account is
    /// charged — before the guest runs, so a refusal means the
    /// invocation never happens and nothing is metered. A refusal is
    /// recoverable: it does not poison the instance, and the same
    /// call can succeed once the budget's window rolls.
    ///
    /// # Errors
    ///
    /// The budget's
    /// [`FuelRateRefusal`](id_caps::account_quota::FuelRateRefusal)
    /// when the account is at its rate for the current window.
    fn charge_fuel_rate(&mut self) -> Result<()> {
        if let Some(budget) = &mut self.fuel_rate {
            // Tests pin `fuel_now` (#1067); production always reads
            // the wall clock.
            #[cfg(test)]
            let now = self.fuel_now.unwrap_or_else(std::time::Instant::now);
            #[cfg(not(test))]
            let now = std::time::Instant::now();
            budget.try_charge(now, self.limits.fuel)?;
        }
        Ok(())
    }

    /// Name the key this guest's burns are charged to (the world id,
    /// where the composition layer knows it). See
    /// [`crate::guest_burn`] for how the charge is used.
    pub fn set_charge_key(&mut self, key: String) {
        self.charge_key = key;
    }

    /// Substitute the burn budget this guest's calls are admitted
    /// against, replacing the process-wide shared default.
    pub fn set_burn_budget(&mut self, budget: std::sync::Arc<crate::guest_burn::GuestBurnBudget>) {
        self.burn_budget = budget;
    }

    /// The burn budget this guest's calls are admitted against.
    #[cfg(test)]
    pub(crate) fn burn_budget(&self) -> &std::sync::Arc<crate::guest_burn::GuestBurnBudget> {
        &self.burn_budget
    }

    /// Whether an account registry is installed for charge resolution.
    #[cfg(test)]
    pub(crate) fn has_account_registry(&self) -> bool {
        self.account_registry.is_some()
    }

    /// Install the world's local charge configuration (#1067
    /// quotas): its charging mode and explicit account. A registry
    /// entry for this world replaces it; see
    /// [`crate::account_charge`].
    pub fn set_charge_config(&mut self, config: crate::account_charge::WorldChargeConfig) {
        self.charge_config = config;
    }

    /// Install the admin world→account registry this guest's
    /// charges resolve against.
    pub fn set_account_registry(
        &mut self,
        registry: std::sync::Arc<crate::account_charge::WorldAccountRegistry>,
    ) {
        self.account_registry = Some(registry);
    }

    /// Record the world's creator account, where the world carries
    /// one, for creator-principal charging.
    pub fn set_creator_account(&mut self, creator: Option<String>) {
        self.creator_account = creator;
    }

    /// Record the calling account this guest's calls are charged
    /// to under the default (caller) mode, where the composition
    /// layer knows it.
    pub fn set_caller_account(&mut self, caller: Option<String>) {
        self.caller_account = caller;
    }

    /// Run one guest call under burn admission (#1067), without
    /// parking a shared Tokio worker for its duration: on a
    /// multi-thread runtime the call runs under `block_in_place`, so
    /// the runtime hands this worker's other tasks to a replacement
    /// thread while the guest executes. Everywhere else (plain
    /// threads, `spawn_blocking`, current-thread test runtimes) the
    /// call is direct. A guest call may burn its whole fuel budget —
    /// the default is 10,000,000 — in one synchronous execution;
    /// without this, one spinning world monopolizes a hub worker for
    /// that whole span and every other world's actor sharing the
    /// runtime waits behind it (#1067, F12.10). Same guard as
    /// `world_store::recv_writer_reply` (#557). Fuel, ordering, and
    /// poisoning semantics are unchanged: the same call runs, just
    /// in blocking context.
    ///
    /// Admission is acquired inside the blocking context, so a call
    /// waiting for a burn permit parks a blocking thread, never a
    /// shared worker. The permit is settled by [`Self::settle`] with
    /// the call's measured fuel spend.
    ///
    /// Before admission, the call's charge account is resolved
    /// (#1067 quotas; [`Self::resolve_guest_charge`]).
    ///
    /// # Errors
    ///
    /// The charge account cannot be resolved — the world is
    /// configured for creator-principal charging and carries no
    /// recorded creator. The call does not run and nothing is
    /// charged; see [`crate::account_charge`].
    fn run_guest_call<T>(
        &mut self,
        call_kind: GuestCall,
        call: impl FnOnce(&mut Self) -> T,
    ) -> Result<T> {
        let account = self.resolve_guest_charge()?;
        let budget = std::sync::Arc::clone(&self.burn_budget);
        let key = self.charge_key.clone();
        let allowance = self.limits.fuel;
        let admitted = |instance: &mut Self| {
            let permit = budget.acquire_charged_with_classification(
                &key,
                &account,
                allowance,
                call_kind == GuestCall::Update,
            );
            // Held where the call's quantum boundaries can yield it.
            *lock_turn(&instance.active_permit) = Some(permit);
            // The engine ticks while this store is idle or waiting for admission.
            // A stale deadline would yield the fresh permit at guest entry and
            // classify even a tiny update as a long call before it ran.
            instance.store.set_epoch_deadline(1);
            call(instance)
        };
        let result = if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
            handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
        }) {
            tokio::task::block_in_place(|| admitted(self))
        } else {
            admitted(self)
        };
        Ok(result)
    }

    /// Resolve the account this guest's calls are charged to, in
    /// the ownership decision's precedence (registry, then
    /// creator-principal configuration, then the caller). The
    /// registry entry for this world, where it has one, is the
    /// effective configuration; otherwise the locally installed
    /// charge configuration applies.
    ///
    /// # Errors
    ///
    /// The world is configured for creator-principal charging and
    /// carries no recorded creator. The failure is logged and
    /// returned rather than silently charging the caller — the
    /// caller's money was never this world's to spend by default
    /// once its admin chose creator charging.
    fn resolve_guest_charge(&self) -> Result<String> {
        let config = self
            .account_registry
            .as_deref()
            .and_then(|registry| registry.config_for(&self.charge_key))
            .cloned()
            .unwrap_or_else(|| self.charge_config.clone());
        crate::account_charge::resolve_charge_account(
            &self.charge_key,
            &config,
            self.creator_account.as_deref(),
            self.caller_account.as_deref(),
        )
        .map_err(|error| {
            tracing::warn!(
                world = %self.charge_key,
                %error,
                "guest call refused: charge account cannot be resolved"
            );
            anyhow::Error::from(error)
        })
    }

    /// Fuel the most recent `call` spent; zero if it has not run.
    pub const fn last_fuel(&self, call: GuestCall) -> u64 {
        self.metrics.get(call).fuel_last
    }

    /// Record the fuel the call that just finished spent. Runs after every
    /// call that reached the guest, whether it succeeded or trapped.
    /// Also settles the call's burn permit with the same measured
    /// spend, so the budget's per-key charge is the actual burn,
    /// not the allowance the admission decision priced in (#1067).
    fn settle(&mut self, call: GuestCall) {
        let spent = self
            .trap_fuel
            .take()
            .unwrap_or_else(|| fuel_spent(&self.store, self.limits.fuel));
        self.metrics.record(call, spent);
        let permit = lock_turn(&self.active_permit).take();
        if let Some(permit) = permit {
            permit.settle(spent);
        }
    }

    /// Apply one event from `participant`. The model pointer is committed
    /// only if guest update succeeds. When the owning account has a
    /// fuel-rate budget installed (#1067), admission charges it and a
    /// refusal runs nothing — but only after the message-size check:
    /// an oversized event never runs, so it must not consume the
    /// account's execution budget.
    pub fn update(&mut self, participant: u64, event: &[u8]) -> Result<()> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        self.check_message_size(event)?;
        self.charge_fuel_rate()?;
        // The world's participant limit keeps IDs far below i32::MAX; clamp
        // defensively so a hostile caller can never wrap the guest argument.
        let participant = i32::try_from(participant).unwrap_or(i32::MAX);
        let result = self.run_guest_call(GuestCall::Update, |instance| {
            instance.update_inner(participant, event)
        })?;
        self.settle(GuestCall::Update);
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }

    fn update_inner(&mut self, participant: i32, event: &[u8]) -> Result<()> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let GuestBuffer {
            ptr,
            len,
            allocation_len,
        } = self.copy_input(event)?;
        let result = self
            .update
            .call(&mut self.store, (self.model, participant, ptr, len));
        let model = match result {
            Ok(model) => model,
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "guest `plaza_update` failed (trap or fuel exhausted): {e}{}",
                    self.guest_error_suffix()
                ));
            }
        };
        self.free_input(ptr, allocation_len)
            .map_err(|e| anyhow::anyhow!("free guest event buffer: {e}"))?;
        self.model = model;
        Ok(())
    }

    /// Render this world's current state.
    pub fn view(&mut self) -> Result<Vec<u8>> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let result = self.run_guest_call(GuestCall::View, |instance| instance.view_inner())?;
        self.settle(GuestCall::View);
        // A trapped view does not poison the instance: rendering never changes
        // the model, so the next event retries against intact state (F11.17).
        result
    }

    fn view_inner(&mut self) -> Result<Vec<u8>> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let rendered = self.view.call(&mut self.store, self.model);
        let output_ptr = match rendered {
            Ok(ptr) => ptr,
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "guest `plaza_view` failed (trap or fuel exhausted): {e}{}",
                    self.guest_error_suffix()
                ));
            }
        };
        self.read_output(output_ptr)
    }

    /// Render this world at a viewport. Uses the guest's `plaza_layout` when it
    /// exports one, and otherwise the fixed [`Self::view`]. Rendering never
    /// changes the model or the journal.
    pub fn layout_at(&mut self, width: u16, height: u16) -> Result<Vec<u8>> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let Some(layout) = self.layout.clone() else {
            return self.view();
        };
        let result = self.run_guest_call(GuestCall::Layout, |instance| {
            instance.layout_inner(&layout, width, height)
        })?;
        self.settle(GuestCall::Layout);
        // As with `view`, a trapped layout does not poison the instance.
        result
    }

    fn layout_inner(
        &mut self,
        layout: &TypedFunc<(i32, i64, i64), i32>,
        width: u16,
        height: u16,
    ) -> Result<Vec<u8>> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let model = self.model;
        let rendered = layout.call(
            &mut self.store,
            (model, i64::from(width), i64::from(height)),
        );
        let output_ptr = match rendered {
            Ok(ptr) => ptr,
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "guest `plaza_layout` failed (trap or fuel exhausted): {e}{}",
                    self.guest_error_suffix()
                ));
            }
        };
        self.read_output(output_ptr)
    }

    /// The guest's structured records, or `None` if it does not export them.
    pub fn records(&mut self) -> Result<Option<Vec<u8>>> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let Some(records) = self.records.clone() else {
            return Ok(None);
        };
        let result = self.run_guest_call(GuestCall::Records, |instance| {
            instance.records_inner(&records)
        })?;
        self.settle(GuestCall::Records);
        if result.is_err() {
            self.poisoned = true;
        }
        result.map(Some)
    }

    fn records_inner(&mut self, records: &TypedFunc<i32, i32>) -> Result<Vec<u8>> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let output_ptr = records.call(&mut self.store, self.model).map_err(|e| {
            anyhow::anyhow!(
                "guest `plaza_records` failed (trap or fuel exhausted): {e}{}",
                self.guest_error_suffix()
            )
        })?;
        self.read_output(output_ptr)
    }

    /// The guest's current `wants` document, or `None` if it exports none.
    pub fn wants(&mut self) -> Result<Option<Vec<u8>>> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let Some(wants) = self.wants.clone() else {
            return Ok(None);
        };
        let result =
            self.run_guest_call(GuestCall::Wants, |instance| instance.wants_inner(&wants))?;
        self.settle(GuestCall::Wants);
        if result.is_err() {
            self.poisoned = true;
        }
        result.map(Some)
    }

    fn wants_inner(&mut self, wants: &TypedFunc<i32, i32>) -> Result<Vec<u8>> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let output_ptr = wants.call(&mut self.store, self.model).map_err(|e| {
            anyhow::anyhow!(
                "guest `plaza_wants` failed (trap or fuel exhausted): {e}{}",
                self.guest_error_suffix()
            )
        })?;
        self.read_output(output_ptr)
    }

    /// Snapshot this instance and release its pooled Wasmtime store at a
    /// turn boundary. Refusal returns the still-owned live instance.
    ///
    /// This is an in-memory capacity operation, not a journal checkpoint.
    /// The caller must use it only for guests with an established snapshot /
    /// restore contract; a second probe instance is deliberately not allocated
    /// because a full pool must still be able to release one of its slots.
    pub fn try_hibernate(mut self) -> std::result::Result<HibernatedWorld, HibernationRefusal> {
        let refusal = |world, reason| HibernationRefusal { world, reason };
        if self.runner.runtime_profile() != RuntimeProfile::PooledHubV1 {
            return Err(refusal(self, HibernationRefusalReason::NotPooledHub));
        }
        if self.poisoned {
            return Err(refusal(self, HibernationRefusalReason::Poisoned));
        }
        if lock_turn(&self.active_permit).is_some() {
            return Err(refusal(self, HibernationRefusalReason::GuestCallInProgress));
        }
        if self.snapshot.is_none() || self.restore.is_none() {
            return Err(refusal(self, HibernationRefusalReason::NoSnapshotRestore));
        }
        let snapshot = match WorldInstance::snapshot(&mut self) {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => return Err(refusal(self, HibernationRefusalReason::NoSnapshotRestore)),
            Err(error) => {
                return Err(refusal(
                    self,
                    HibernationRefusalReason::SnapshotFailed(error.to_string()),
                ));
            }
        };
        if lock_turn(&self.active_permit).is_some() {
            return Err(refusal(self, HibernationRefusalReason::GuestCallInProgress));
        }
        Ok(self.into_hibernated(snapshot))
    }

    fn into_hibernated(self, snapshot: Vec<u8>) -> HibernatedWorld {
        let WorldInstance {
            runner,
            seed,
            metrics,
            fuel_rate,
            #[cfg(test)]
            fuel_now,
            burn_budget,
            charge_key,
            charge_config,
            account_registry,
            creator_account,
            caller_account,
            ..
        } = self;
        HibernatedWorld {
            runner,
            seed,
            snapshot,
            metrics,
            fuel_rate,
            #[cfg(test)]
            fuel_now,
            burn_budget,
            charge_key,
            charge_config,
            account_registry,
            creator_account,
            caller_account,
        }
    }

    /// The guest's serialized model, or `None` if it exports no
    /// snapshot/restore pair.
    pub fn snapshot(&mut self) -> Result<Option<Vec<u8>>> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let Some(snapshot) = self.snapshot.clone() else {
            return Ok(None);
        };
        let result = self.run_guest_call(GuestCall::Snapshot, |instance| {
            instance.snapshot_inner(&snapshot)
        })?;
        self.settle(GuestCall::Snapshot);
        if result.is_err() {
            self.poisoned = true;
        }
        result.map(Some)
    }

    fn snapshot_inner(&mut self, snapshot: &TypedFunc<i32, i32>) -> Result<Vec<u8>> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let output_ptr = snapshot.call(&mut self.store, self.model).map_err(|e| {
            anyhow::anyhow!(
                "guest `plaza_snapshot` failed (trap or fuel exhausted): {e}{}",
                self.guest_error_suffix()
            )
        })?;
        self.read_output(output_ptr)
    }

    /// Replace the model with one rebuilt from `snapshot`.
    ///
    /// Intended for a freshly instantiated guest; the model it replaces is
    /// simply abandoned inside the guest's memory.
    pub fn restore(&mut self, snapshot: &[u8]) -> Result<()> {
        ensure!(
            !self.poisoned,
            "world guest is poisoned after a previous failure"
        );
        let Some(restore) = self.restore.clone() else {
            anyhow::bail!("guest exports no `plaza_restore`");
        };
        self.check_message_size(snapshot)?;
        let result = self.run_guest_call(GuestCall::Restore, |instance| {
            instance.restore_inner(&restore, snapshot)
        })?;
        self.settle(GuestCall::Restore);
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }

    fn restore_inner(
        &mut self,
        restore: &TypedFunc<(i32, i32), i32>,
        snapshot: &[u8],
    ) -> Result<()> {
        self.store
            .set_fuel(self.limits.fuel)
            .map_err(|e| anyhow::anyhow!("reset guest fuel: {e}"))?;
        let GuestBuffer {
            ptr,
            len,
            allocation_len,
        } = self.copy_input(snapshot)?;
        let model = restore.call(&mut self.store, (ptr, len)).map_err(|e| {
            anyhow::anyhow!(
                "guest `plaza_restore` failed (trap or fuel exhausted): {e}{}",
                self.guest_error_suffix()
            )
        })?;
        self.free_input(ptr, allocation_len)
            .map_err(|e| anyhow::anyhow!("free guest snapshot buffer: {e}"))?;
        self.model = model;
        Ok(())
    }

    /// Copy the guest's current output buffer (`plaza_out_len` bytes at
    /// `output_ptr`) out of linear memory, bounds-checked.
    fn read_output(&mut self, output_ptr: i32) -> Result<Vec<u8>> {
        let output_len = self
            .out_len
            .call(&mut self.store, ())
            .map_err(|e| anyhow::anyhow!("guest `plaza_out_len` failed: {e}"))?;
        ensure!(output_len >= 0, "guest returned a negative output length");
        let output_len =
            usize::try_from(output_len).context("guest output length does not fit host usize")?;
        ensure!(
            output_len <= self.limits.message_bytes,
            "guest output exceeds {} bytes",
            self.limits.message_bytes
        );
        let output_ptr = output_ptr.cast_unsigned() as usize;
        let end = output_ptr
            .checked_add(output_len)
            .context("guest output range overflow")?;
        ensure!(
            end <= self.memory.data_size(&self.store),
            "guest returned output outside linear memory"
        );
        let mut output = vec![0; output_len];
        self.memory
            .read(&self.store, output_ptr, &mut output)
            .map_err(|e| anyhow::anyhow!("read guest output: {e}"))?;
        Ok(output)
    }

    fn check_message_size(&self, message: &[u8]) -> Result<()> {
        ensure!(
            message.len() <= self.limits.message_bytes,
            "guest message exceeds {} bytes",
            self.limits.message_bytes
        );
        Ok(())
    }

    fn copy_input(&mut self, input: &[u8]) -> Result<GuestBuffer> {
        let len = i32::try_from(input.len()).context("guest input does not fit wasm32 ABI")?;
        // Roc's Str adapter requires a valid pointer even for the empty string.
        // Allocate one byte but pass the logical length (zero) to the guest.
        let allocation_len = len.max(1);
        let ptr = self
            .alloc
            .call(&mut self.store, allocation_len)
            .map_err(|e| anyhow::anyhow!("guest allocation failed: {e}"))?;
        if !input.is_empty() {
            self.memory
                .write(&mut self.store, ptr.cast_unsigned() as usize, input)
                .map_err(|e| {
                    anyhow::anyhow!(
                        "write guest input at {:#x} ({} bytes, memory {}): {e}",
                        ptr.cast_unsigned(),
                        input.len(),
                        self.memory.data_size(&self.store)
                    )
                })?;
        }
        Ok(GuestBuffer {
            ptr,
            len,
            allocation_len,
        })
    }

    fn free_input(&mut self, ptr: i32, len: i32) -> Result<()> {
        self.free
            .call(&mut self.store, (ptr, len))
            .map_err(|e| anyhow::anyhow!("free guest input buffer: {e}"))
    }

    /// Read optional diagnostic exports after a guest trap. This invokes only
    /// no-argument, guest-local getters; no host capability is introduced.
    fn guest_error_suffix(&mut self) -> String {
        // The trap left its fuel in the store; read it before the refill below.
        self.trap_fuel = Some(fuel_spent(&self.store, self.limits.fuel));
        let (Some(ptr_fn), Some(len_fn)) = (&self.error_ptr, &self.error_len) else {
            return String::new();
        };
        if self.store.set_fuel(10_000).is_err() {
            return String::new();
        }
        let (Ok(ptr), Ok(len)) = (
            ptr_fn.call(&mut self.store, ()),
            len_fn.call(&mut self.store, ()),
        ) else {
            return String::new();
        };
        let Ok(len) = usize::try_from(len) else {
            return String::new();
        };
        if len == 0 || len > 4096 {
            return String::new();
        }
        let ptr = ptr.cast_unsigned() as usize;
        let Some(end) = ptr.checked_add(len) else {
            return String::new();
        };
        if end > self.memory.data_size(&self.store) {
            return String::new();
        }
        let mut message = vec![0; len];
        if self.memory.read(&self.store, ptr, &mut message).is_err() {
            return String::new();
        }
        format!("; guest diagnostic: {}", String::from_utf8_lossy(&message))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
impl WorldInstance {
    fn snapshot_via_trait(&mut self) -> Option<String> {
        crate::world::WorldProgram::snapshot(self).unwrap()
    }

    /// Pin the admission clock (#1067): [`Self::charge_fuel_rate`]
    /// charges at `now` until this is called again, so a test can
    /// hold the budget's window still — or step it past a rollover —
    /// without sleeping or racing the wall clock.
    pub fn set_fuel_now_for_test(&mut self, now: std::time::Instant) {
        self.fuel_now = Some(now);
    }
}

impl crate::world::WorldProgram for WorldInstance {
    fn replace_caller_account(&mut self, account: Option<&str>) -> Option<String> {
        std::mem::replace(&mut self.caller_account, account.map(str::to_owned))
    }

    fn update(&mut self, event: &crate::world::WorldEvent) -> Result<()> {
        match &event.kind {
            crate::world::WorldEventKind::Input(bytes) => {
                std::str::from_utf8(bytes).context("Roc world input must be valid UTF-8")?;
                Self::update(self, event.participant_id, bytes)
            }
            // Entity-addressed input (#3870) delivers its opaque bytes to
            // the program exactly like unscoped input; the entity scoping
            // is a host-side fencing concern, not a program concern.
            crate::world::WorldEventKind::EntityInput { input, .. } => {
                std::str::from_utf8(input).context("Roc world input must be valid UTF-8")?;
                Self::update(self, event.participant_id, input)
            }
            // Host events (capability results, ticks, presence) are JSON
            // text delivered as participant 0; the program updates on them
            // like any other event.
            crate::world::WorldEventKind::System { event } => {
                Self::update(self, 0, event.as_bytes())
            }
            // A notification is addressed to the world's users, not
            // to the program that originated it (#1062).
            crate::world::WorldEventKind::Chat(_)
            | crate::world::WorldEventKind::ProgramInstalled { .. }
            | crate::world::WorldEventKind::Notification { .. } => Ok(()),
        }
    }

    fn view(&mut self, _viewer: &crate::world::Participant) -> Result<Option<String>> {
        let output = Self::view(self)?;
        String::from_utf8(output)
            .map(Some)
            .context("Roc world view must return valid UTF-8")
    }

    fn layout(
        &mut self,
        _viewer: &crate::world::Participant,
        width: u16,
        height: u16,
    ) -> Result<Option<String>> {
        let output = Self::layout_at(self, width, height)?;
        String::from_utf8(output)
            .map(Some)
            .context("Roc world layout must return valid UTF-8")
    }

    fn records(&mut self) -> Result<Option<String>> {
        Self::records(self)?
            .map(|bytes| String::from_utf8(bytes).context("Roc world records must be valid UTF-8"))
            .transpose()
    }

    fn wants(&mut self) -> Result<Option<String>> {
        Self::wants(self)?
            .map(|bytes| String::from_utf8(bytes).context("Roc world wants must be valid UTF-8"))
            .transpose()
    }

    /// Serialize the model, but only hand it out after proving it round-trips
    /// on a probe instance: restoring it must reproduce the same snapshot.
    /// Records can include transient feedback that is deliberately not part
    /// of a snapshot, so snapshot stability is the state-preservation oracle.
    fn snapshot(&mut self) -> Result<Option<String>> {
        let Some(bytes) = Self::snapshot(self)? else {
            return Ok(None);
        };
        let mut probe = self.runner.instantiate(self.seed)?;
        probe.restore(&bytes).context("verify snapshot: restore")?;
        let again = probe
            .snapshot()
            .context("verify snapshot: re-snapshot")?
            .context("verify snapshot: probe lost its snapshot export")?;
        ensure!(again == bytes, "snapshot is not stable under restore");
        String::from_utf8(bytes)
            .map(Some)
            .context("Roc world snapshot must be valid UTF-8")
    }

    /// Start this freshly instantiated guest from a carried state (#8546).
    /// A guest without a `plaza_restore` export, or one that rejects the
    /// state, refuses; the caller discards it.
    fn restore_state(&mut self, snapshot: &str) -> Result<()> {
        Self::restore(self, snapshot.as_bytes())
    }
}

struct GuestBuffer {
    ptr: i32,
    len: i32,
    allocation_len: i32,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const ECHO: &str = r#"
        (module
          (memory (export "memory") 1 1)
          (data (i32.const 32) "hello")
          (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
          (func (export "plaza_free") (param i32 i32))
          (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
          (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
            local.get 0)
          (func (export "plaza_view") (param i32) (result i32)
            (i32.const 32))
          (func (export "plaza_out_len") (result i32) (i32.const 5)))
    "#;

    /// A guest whose update never returns: only fuel exhaustion ends
    /// the call. Same fixture shape as the `fuel_spin_isolation`
    /// benchmark in `pkgs/id/benches/world_bench.rs`.
    const SPIN: &str = r#"
        (module
          (memory (export "memory") 1 1)
          (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
          (func (export "plaza_free") (param i32 i32))
          (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
          (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
            (i32.const 0)
            (loop $again (br $again)))
          (func (export "plaza_view") (param i32) (result i32) (i32.const 0))
          (func (export "plaza_out_len") (result i32) (i32.const 0)))
    "#;

    /// A guest whose view is the bit pattern of an arithmetic NaN
    /// with a non-canonical payload (#18745): the f32 at view time is
    /// `0x7fa00001 + 0.0`, reinterpreted back to bits.
    const NAN_GUEST: &str = r#"
        (module
          (memory (export "memory") 1 1)
          (func (export "plaza_alloc") (param i32) (result i32) (i32.const 512))
          (func (export "plaza_free") (param i32 i32))
          (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
          (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
            local.get 0)
          (func (export "plaza_view") (param i32) (result i32)
            (i32.store (i32.const 32)
              (i32.reinterpret_f32
                (f32.add
                  (f32.reinterpret_i32 (i32.const 2147221505))
                  (f32.const 0))))
            (i32.const 32))
          (func (export "plaza_out_len") (result i32) (i32.const 4)))
    "#;

    /// A guest whose model is one i32 counter at address 0: each
    /// update adds the event's first byte, and snapshot/restore move
    /// the counter's four bytes verbatim (#18745 replay oracle).
    const JOURNAL_GUEST: &str = r#"
        (module
          (memory (export "memory") 1 1)
          (global $out (mut i32) (i32.const 0))
          (func (export "plaza_alloc") (param i32) (result i32) (i32.const 512))
          (func (export "plaza_free") (param i32 i32))
          (func (export "plaza_init") (param i64) (result i32)
            (i32.store (i32.const 0) (i32.const 0))
            (i32.const 0))
          (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
            (i32.store (i32.const 0)
              (i32.add (i32.load (i32.const 0)) (i32.load8_u (local.get 2))))
            (local.get 0))
          (func (export "plaza_view") (param i32) (result i32)
            (global.set $out (i32.const 4))
            (i32.const 0))
          (func (export "plaza_snapshot") (param i32) (result i32)
            (global.set $out (i32.const 4))
            (i32.const 0))
          (func (export "plaza_restore") (param i32 i32) (result i32)
            (i32.store (i32.const 0) (i32.load (local.get 0)))
            (i32.const 0))
          (func (export "plaza_out_len") (result i32) (global.get $out)))
    "#;

    fn compile(wat: &str, limits: SandboxLimits) -> Result<Sandbox> {
        let wasm = wat::parse_str(wat)?;
        Sandbox::compile(&wasm, limits)
    }

    fn hibernated_guest_with_account(
        wat: &str,
        key: &str,
        account: &str,
    ) -> (
        HibernatedWorld,
        std::sync::Arc<crate::guest_burn::GuestBurnBudget>,
    ) {
        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 1).unwrap();
        let wasm = wat::parse_str(wat).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let runner = Sandbox {
            pooled_pre: Some(Sandbox::prepare_pooled(&engine, &module).unwrap()),
            module,
            engine,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::PooledHubV1,
        };
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        let mut registry = crate::account_charge::WorldAccountRegistry::new();
        registry.insert(
            key,
            crate::account_charge::WorldChargeConfig {
                account: Some(account.to_owned()),
                ..Default::default()
            },
        );
        (
            HibernatedWorld {
                runner,
                seed: 7,
                snapshot: vec![0; 4],
                metrics: CallMetrics::default(),
                fuel_rate: None,
                #[cfg(test)]
                fuel_now: None,
                burn_budget: std::sync::Arc::clone(&budget),
                charge_key: key.to_owned(),
                charge_config: Default::default(),
                account_registry: Some(std::sync::Arc::new(registry)),
                creator_account: None,
                caller_account: None,
            },
            budget,
        )
    }

    // Oracle: a permit is admitted under the saved world/account identity
    // before Wasm start or ABI setup executes. Both traps return the snapshot.
    #[test]
    fn hibernation_wake_installs_saved_accounting_before_start_and_abi() {
        let start_trap = JOURNAL_GUEST.replacen(
            "(module",
            r#"(module
          (func $start unreachable)
          (start $start)"#,
            1,
        );
        let (hibernated, start_budget) =
            hibernated_guest_with_account(&start_trap, "start-world", "start-account");
        let start_failure = hibernated.wake().unwrap_err();
        let start_counts = start_budget.snapshot();
        assert_eq!(start_counts.keys["start-world"].admitted, 1);
        assert_eq!(start_counts.accounts["start-account"].admitted, 1);
        assert_eq!(start_failure.into_hibernated().snapshot_bytes(), 4);

        let abi_trap = JOURNAL_GUEST.replacen(
            "(module",
            r#"(module
          (func $start nop)
          (start $start)
          (func (export "plaza_abi_version") (result i32) unreachable)"#,
            1,
        );
        let (hibernated, abi_budget) =
            hibernated_guest_with_account(&abi_trap, "abi-world", "abi-account");
        let abi_failure = hibernated.wake().unwrap_err();
        let abi_counts = abi_budget.snapshot();
        assert_eq!(abi_counts.keys["abi-world"].admitted, 1);
        assert_eq!(abi_counts.accounts["abi-account"].admitted, 1);
        assert_eq!(abi_failure.into_hibernated().snapshot_bytes(), 4);
    }

    // Oracle for ABI negotiation tests: roc-world/ABI.md version policy.
    // Add an export to a complete legacy-v1 guest without a binary fixture.
    fn abi_guest(export: &str) -> String {
        ECHO.replacen("(module", &format!("(module {export}"), 1)
    }

    // Oracle: ABI.md permits all three correctly typed linker globals or none.
    #[test]
    fn roc_stack_globals_are_optional_and_do_not_change_the_guest_abi() {
        let guest = abi_guest(
            r#"(global (export "__stack_pointer") (mut i32) (i32.const 4096))
               (global (export "__stack_low") i32 (i32.const 128))
               (global (export "__stack_high") i32 (i32.const 4096))"#,
        );
        for module in [ECHO, guest.as_str()] {
            let mut world = compile(module, SandboxLimits::default())
                .unwrap()
                .instantiate(7)
                .unwrap();
            assert_eq!(world.view().unwrap(), b"hello");
        }
    }

    #[test]
    fn roc_stack_metadata_requires_exact_types_and_a_complete_set() {
        // Oracle: reject malformed exports at admission, before instantiation.
        for export in [
            r#"(func (export "__stack_pointer") (result i32) (i32.const 0))"#,
            r#"(global (export "__stack_pointer") i32 (i32.const 0))"#,
            r#"(global (export "__stack_pointer") (mut i64) (i64.const 0))"#,
            r#"(global (export "__stack_low") (mut i32) (i32.const 0))"#,
            r#"(global (export "__stack_high") i64 (i64.const 0))"#,
        ] {
            let err = compile(&abi_guest(export), SandboxLimits::default()).unwrap_err();
            assert!(
                err.to_string().contains("invalid Roc stack global"),
                "{err}"
            );
        }
        let partial = abi_guest(
            r#"(global (export "__stack_low") i32 (i32.const 0))
               (global (export "__stack_high") i32 (i32.const 4096))"#,
        );
        let err = compile(&partial, SandboxLimits::default()).unwrap_err();
        assert!(err.to_string().contains("incomplete Roc stack globals"));
    }

    // Oracle for IDEA-0010's named-profile getters: the Roc platform ABI
    // records dialect roc-v1 and state codec utf8-text-v1 as version 1.
    fn profile_guest(exports: &str) -> String {
        abi_guest(exports)
    }

    #[test]
    fn test_guest_profile_negotiation_absent_pair_is_legacy() {
        let mut world = compile(ECHO, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn test_guest_profile_negotiation_v1_pair_runs_once_before_init() {
        let guest = profile_guest(
            r#"(global $dialect_called (mut i32) (i32.const 0))
               (global $codec_called (mut i32) (i32.const 0))
               (func (export "plaza_compiler_dialect_version") (result i32)
                 (if (global.get $dialect_called) (then unreachable))
                 (global.set $dialect_called (i32.const 1))
                 (i32.const 1))
               (func (export "plaza_state_codec_version") (result i32)
                 (if (global.get $codec_called) (then unreachable))
                 (global.set $codec_called (i32.const 1))
                 (i32.const 1))"#,
        )
        .replace(
            r#"(func (export "plaza_init") (param i64) (result i32) (i32.const 0))"#,
            r#"(func (export "plaza_init") (param i64) (result i32)
                 (if (i32.ne (global.get $dialect_called) (i32.const 1)) (then unreachable))
                 (if (i32.ne (global.get $codec_called) (i32.const 1)) (then unreachable))
                 (i32.const 0))"#,
        );
        let mut world = compile(&guest, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn test_guest_profile_negotiation_refusals_are_classified() {
        for (getter, supported) in [
            ("plaza_compiler_dialect_version", 1),
            ("plaza_state_codec_version", 1),
        ] {
            let guest = profile_guest(&format!(
                r#"(func (export "{getter}") (result i32) (i32.const 2))
                   (func (export "{}") (result i32) (i32.const 1))"#,
                if getter == "plaza_compiler_dialect_version" {
                    "plaza_state_codec_version"
                } else {
                    "plaza_compiler_dialect_version"
                }
            ));
            let error = compile(&guest, SandboxLimits::default())
                .unwrap()
                .instantiate(7)
                .unwrap_err();
            assert!(
                matches!(
                    error.downcast_ref::<GuestProfileRefusal>(),
                    Some(GuestProfileRefusal::UnsupportedVersion {
                        getter: actual,
                        version: 2,
                        supported: expected,
                    }) if *actual == getter && *expected == supported
                ),
                "{error:#}"
            );
        }

        let incomplete = profile_guest(
            r#"(func (export "plaza_compiler_dialect_version") (result i32) (i32.const 1))"#,
        );
        let error = compile(&incomplete, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<GuestProfileRefusal>(),
                Some(GuestProfileRefusal::IncompletePair {
                    present: "plaza_compiler_dialect_version",
                    missing: "plaza_state_codec_version",
                })
            ),
            "{error:#}"
        );

        let malformed = profile_guest(
            r#"(global (export "plaza_compiler_dialect_version") i32 (i32.const 1))
               (func (export "plaza_state_codec_version") (result i32) (i32.const 1))"#,
        );
        let error = compile(&malformed, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<GuestProfileRefusal>(),
                Some(GuestProfileRefusal::MalformedGetter {
                    getter: "plaza_compiler_dialect_version",
                    ..
                })
            ),
            "{error:#}"
        );

        let trapped = profile_guest(
            r#"(func (export "plaza_compiler_dialect_version") (result i32) unreachable)
               (func (export "plaza_state_codec_version") (result i32) (i32.const 1))"#,
        );
        let error = compile(&trapped, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<GuestProfileRefusal>(),
                Some(GuestProfileRefusal::GetterFailed {
                    getter: "plaza_compiler_dialect_version",
                    ..
                })
            ),
            "{error:#}"
        );
    }

    mod guest_profile_negotiation_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            // Oracle: only the pair named in the profile contract (1, 1) is admitted.
            #[test]
            fn test_guest_profile_versions_match_v1_model(dialect in any::<i32>(), codec in any::<i32>()) {
                let guest = profile_guest(&format!(
                    r#"(func (export "plaza_compiler_dialect_version") (result i32) (i32.const {dialect}))
                       (func (export "plaza_state_codec_version") (result i32) (i32.const {codec}))"#
                ));
                let result = compile(&guest, SandboxLimits::default())
                    .unwrap()
                    .instantiate(7);
                prop_assert_eq!(result.is_ok(), dialect == 1 && codec == 1);
            }
        }
    }

    #[test]
    fn test_abi_negotiation_absent_is_legacy_v1() {
        let mut world = compile(ECHO, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn test_abi_negotiation_one_runs_once_before_init() {
        let guest = abi_guest(
            r#"(global $negotiated (mut i32) (i32.const 0))
               (func (export "plaza_abi_version") (result i32)
                 (if (global.get $negotiated) (then unreachable))
                 (global.set $negotiated (i32.const 1))
                 (i32.const 1))"#,
        )
        .replace(
            r#"(func (export "plaza_init") (param i64) (result i32) (i32.const 0))"#,
            r#"(func (export "plaza_init") (param i64) (result i32)
                 (if (i32.ne (global.get $negotiated) (i32.const 1)) (then unreachable))
                 (global.set $negotiated (i32.const 2))
                 (i32.const 0))"#,
        );
        let mut world = compile(&guest, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn test_abi_negotiation_refusals_are_classified() {
        // Oracle: ABI.md admits only explicit v1 with exactly () -> i32;
        // each rejected benign fixture must expose its reason by type.
        let error = compile(
            &abi_guest(r#"(func (export "plaza_abi_version") (result i32) (i32.const 2))"#),
            SandboxLimits::default(),
        )
        .unwrap()
        .instantiate(7)
        .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<AbiRefusal>(),
                Some(AbiRefusal::UnsupportedVersion {
                    version: 2,
                    supported: 1,
                })
            ),
            "{error:#}"
        );

        for export in [
            r#"(global (export "plaza_abi_version") i32 (i32.const 1))"#,
            r#"(func (export "plaza_abi_version") (result i64) (i64.const 1))"#,
            r#"(func (export "plaza_abi_version") (param i32) (result i32) (i32.const 1))"#,
        ] {
            let error = compile(&abi_guest(export), SandboxLimits::default())
                .unwrap()
                .instantiate(7)
                .unwrap_err();
            assert!(
                matches!(
                    error.downcast_ref::<AbiRefusal>(),
                    Some(AbiRefusal::MalformedGetter(_))
                ),
                "{error:#}"
            );
        }

        let error = compile(
            &abi_guest(r#"(func (export "plaza_abi_version") (result i32) unreachable)"#),
            SandboxLimits::default(),
        )
        .unwrap()
        .instantiate(7)
        .unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<AbiRefusal>(),
                Some(AbiRefusal::GetterFailed(_))
            ),
            "{error:#}"
        );
    }

    #[test]
    fn test_abi_negotiation_rejects_unsupported_values_before_init() {
        for version in [i32::MIN, -1, 0, 2, i32::MAX] {
            let guest = abi_guest(&format!(
                r#"(func (export "plaza_abi_version") (result i32) (i32.const {version}))"#,
            ));
            assert_abi_rejected_before_init(&guest, "unsupported guest ABI version");
        }
    }

    mod abi_negotiation_properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            // Oracle: the only admitted explicit version is JSON ABI v1.
            #[test]
            fn test_abi_negotiation_version_matches_v1_model(version in any::<i32>()) {
                let guest = abi_guest(&format!(
                    r#"(func (export "plaza_abi_version") (result i32) (i32.const {version}))"#,
                ));
                let result = compile(&guest, SandboxLimits::default())
                    .unwrap()
                    .instantiate(7);
                prop_assert_eq!(result.is_ok(), version == 1);
            }
        }
    }

    fn assert_abi_rejected_before_init(guest: &str, expected: &str) {
        // If init is reached first, its trap produces the wrong error.
        let guest = guest.replace(
            r#"(func (export "plaza_init") (param i64) (result i32) (i32.const 0))"#,
            r#"(func (export "plaza_init") (param i64) (result i32) unreachable)"#,
        );
        let error = compile(&guest, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
        assert!(!error.to_string().contains("`plaza_init`"), "{error:#}");
    }

    #[test]
    fn test_abi_negotiation_rejects_malformed_exports_before_init() {
        for export in [
            r#"(global (export "plaza_abi_version") i32 (i32.const 1))"#,
            r#"(func (export "plaza_abi_version") (param i32) (result i32) (i32.const 1))"#,
            r#"(func (export "plaza_abi_version") (result i64) (i64.const 1))"#,
            r#"(func (export "plaza_abi_version"))"#,
            r#"(func (export "plaza_abi_version") (result i32 i32) (i32.const 1) (i32.const 1))"#,
        ] {
            assert_abi_rejected_before_init(
                &abi_guest(export),
                "guest `plaza_abi_version` must be `() -> i32`",
            );
        }
    }

    #[test]
    fn test_abi_negotiation_rejects_traps_and_fuel_exhaustion_before_init() {
        for body in ["unreachable", "(loop $spin (br $spin)) unreachable"] {
            let guest = abi_guest(&format!(
                r#"(func (export "plaza_abi_version") (result i32) {body})"#,
            ));
            assert_abi_rejected_before_init(
                &guest,
                "guest `plaza_abi_version` failed (trap or fuel exhausted)",
            );
        }
    }

    #[test]
    fn test_abi_negotiation_shares_startup_fuel_and_metrics_with_init() {
        let guest = abi_guest(
            r#"(func $start nop nop)
               (start $start)
               (func (export "plaza_abi_version") (result i32) nop nop (i32.const 1))"#,
        );
        let world = compile(&guest, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        let spent = world.last_fuel(GuestCall::Init);
        assert!(spent > 1);
        // One less than measured startup fuel cannot complete init. A refill
        // between start, negotiation and init would incorrectly admit it.
        let error = compile(
            &guest,
            SandboxLimits {
                fuel: spent - 1,
                ..SandboxLimits::default()
            },
        )
        .unwrap()
        .instantiate(7)
        .unwrap_err();
        assert!(
            error.to_string().contains("guest `plaza_init` failed"),
            "{error:#}"
        );
    }

    #[test]
    fn pooled_profile_separates_compilation_caches() {
        // Oracle: profile identity partitions both caches; only identical
        // bytes AND profiles share code. Legacy remains the default.
        let wasm = wat::parse_str(ECHO).unwrap();
        let legacy = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        let pooled = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::PooledHubV1,
        )
        .unwrap();
        let again = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::PooledHubV1,
        )
        .unwrap();
        assert!(!Module::same(&legacy.module, &pooled.module));
        assert!(Module::same(&pooled.module, &again.module));
        assert_eq!(legacy.runtime_profile(), RuntimeProfile::LegacyV1);
        let dir = tempfile::tempdir().unwrap();
        for profile in [RuntimeProfile::LegacyV1, RuntimeProfile::PooledHubV1] {
            Sandbox::compile_kept(
                &wasm,
                SandboxLimits::default(),
                Some(dir.path()),
                false,
                profile,
            )
            .unwrap();
            assert!(
                dir.path()
                    .join(module_cache_key_for_profile(&wasm, profile))
                    .exists()
            );
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn strict_profile_has_its_own_engine_and_caches() {
        // Oracle (IDEA-0616): StrictV1 compiles under its own engine and
        // cache salt, so no legacy or pooled code is ever reused for a
        // certified phase.
        let wasm = wat::parse_str(ECHO).unwrap();
        let legacy = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        let strict = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::StrictV1,
        )
        .unwrap();
        let again = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::StrictV1,
        )
        .unwrap();
        assert!(!Module::same(&legacy.module, &strict.module));
        assert!(Module::same(&strict.module, &again.module));
        assert_eq!(strict.runtime_profile().runtime_profile_id(), "strict-v1");
        assert_ne!(
            module_cache_key_for_profile(&wasm, RuntimeProfile::StrictV1),
            module_cache_key_for_profile(&wasm, RuntimeProfile::LegacyV1)
        );
        assert_eq!(RuntimeProfile::LegacyV1.strict_pins(), None);
        let pins = RuntimeProfile::StrictV1.strict_pins().unwrap();
        assert!(pins.nan_canonicalization);
        assert!(!pins.relaxed_simd && !pins.memory_init_cow && !pins.wasm_threads);
    }

    #[test]
    fn strict_profile_refuses_relaxed_simd_and_threads() {
        // Oracle: the legacy engine runs relaxed SIMD deterministically;
        // the strict engine does not accept it at all, and refuses shared
        // memory, so a certified module cannot depend on either.
        let relaxed = wat::parse_str(
            r#"(module (func (export "f") (param v128 v128 v128) (result v128)
                 (f32x4.relaxed_madd (local.get 0) (local.get 1) (local.get 2))))"#,
        )
        .unwrap();
        let shared = wat::parse_str("(module (memory 1 1 shared))").unwrap();
        let legacy = sandbox_engine().unwrap();
        let strict = profile_engine(RuntimeProfile::StrictV1).unwrap();
        assert!(Module::new(&legacy, &relaxed).is_ok());
        assert!(Module::new(&strict, &relaxed).is_err());
        assert!(Module::new(&strict, &shared).is_err());
    }

    #[test]
    fn strict_profile_keeps_the_canonical_nan_and_the_legacy_output() {
        // Oracle: a strict run of the NaN guest observes only the
        // canonical NaN, byte for byte what the legacy engine gives.
        let wasm = wat::parse_str(NAN_GUEST).unwrap();
        let mut strict = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::StrictV1,
        )
        .unwrap()
        .instantiate(1)
        .unwrap();
        let mut legacy = Sandbox::compile(&wasm, SandboxLimits::default())
            .unwrap()
            .instantiate(1)
            .unwrap();
        let view = strict.view().unwrap();
        assert_eq!(view, 0x7fc0_0000_u32.to_le_bytes());
        assert_eq!(view, legacy.view().unwrap());
    }

    #[test]
    fn pooled_slots_are_bounded_released_and_reset() {
        // Oracle: two resident core instances exhaust a two-slot pool;
        // dropping one releases admission and its bytes do not survive.
        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 2).unwrap();
        let wasm = wat::parse_str(ECHO).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let runner = Sandbox {
            pooled_pre: Some(Sandbox::prepare_pooled(&engine, &module).unwrap()),
            module,
            engine,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::PooledHubV1,
        };
        let mut first = runner.instantiate(7).unwrap();
        // ECHO's init only touches its greeting; this tail region is not
        // overwritten by initialization, so it observes allocator reset.
        first
            .memory
            .write(&mut first.store, 60_000, &[0xa5; 32])
            .unwrap();
        let second = runner.instantiate(9).unwrap();
        assert!(runner.instantiate(11).is_err());
        drop(first);
        let replacement = runner.instantiate(11).unwrap();
        let mut tail = [0xff; 32];
        replacement
            .memory
            .read(&replacement.store, 60_000, &mut tail)
            .unwrap();
        assert_eq!(tail, [0; 32]);
        drop(second);
    }

    #[test]
    fn pooled_hibernation_releases_slot_then_wakes_with_byte_identical_view() {
        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 1).unwrap();
        let wasm = wat::parse_str(JOURNAL_GUEST).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let runner = Sandbox {
            pooled_pre: Some(Sandbox::prepare_pooled(&engine, &module).unwrap()),
            module,
            engine,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::PooledHubV1,
        };

        let mut live = runner.instantiate(7).unwrap();
        let burn_budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        live.set_burn_budget(std::sync::Arc::clone(&burn_budget));
        live.set_charge_key("world-hibernate".to_owned());
        live.set_charge_config(crate::account_charge::WorldChargeConfig {
            account: Some("owner-account".to_owned()),
            ..Default::default()
        });
        let mut account_registry = crate::account_charge::WorldAccountRegistry::new();
        account_registry.insert(
            "world-hibernate",
            crate::account_charge::WorldChargeConfig {
                account: Some("registry-account".to_owned()),
                ..Default::default()
            },
        );
        live.set_account_registry(std::sync::Arc::new(account_registry));
        live.set_creator_account(Some("creator-account".to_owned()));
        live.caller_account = Some("caller-account".to_owned());
        live.set_fuel_rate_budget(id_caps::account_quota::FuelRateBudget::new(20_000_000));
        live.update(1, &[7]).unwrap();
        let expected_view = live.view().unwrap();
        let initial_init_metrics = live.metrics().get(GuestCall::Init);
        assert!(initial_init_metrics.fuel_total > 0);
        let hibernated = live.try_hibernate().unwrap();
        assert_eq!(hibernated.snapshot_bytes(), 4);

        // Oracle: the one resident Wasmtime slot is available while this
        // guest is asleep, and wake cannot lose the snapshot if the slot is
        // temporarily occupied.
        let mut occupant = runner.instantiate(9).unwrap();
        assert_eq!(occupant.view().unwrap(), vec![0; 4]);
        let failure = hibernated.wake().unwrap_err();
        let hibernated = failure.into_hibernated();
        drop(occupant);

        let mut resumed = hibernated.wake().unwrap();
        assert_eq!(resumed.view().unwrap(), expected_view);
        assert_eq!(resumed.metrics().get(GuestCall::Update).calls, 1);
        assert_eq!(resumed.metrics().get(GuestCall::Snapshot).calls, 1);
        assert_eq!(resumed.metrics().get(GuestCall::Restore).calls, 1);
        let init_metrics = resumed.metrics().get(GuestCall::Init);
        assert_eq!(init_metrics.calls, initial_init_metrics.calls);
        assert_eq!(init_metrics.fuel_total, initial_init_metrics.fuel_total);
        assert_eq!(init_metrics.fuel_last, initial_init_metrics.fuel_last);
        assert!(std::sync::Arc::ptr_eq(resumed.burn_budget(), &burn_budget));
        assert_eq!(resumed.charge_key, "world-hibernate");
        assert_eq!(
            resumed.charge_config.account.as_deref(),
            Some("owner-account")
        );
        assert_eq!(
            resumed
                .account_registry
                .as_deref()
                .unwrap()
                .account_for("world-hibernate"),
            Some("registry-account")
        );
        assert_eq!(resumed.creator_account.as_deref(), Some("creator-account"));
        assert_eq!(resumed.caller_account.as_deref(), Some("caller-account"));
        assert_eq!(
            resumed.fuel_rate_budget().unwrap().total_charged(),
            10_000_000
        );
        let burn_snapshot = burn_budget.snapshot();
        assert_eq!(
            burn_snapshot.keys.get("world-hibernate").unwrap().admitted,
            7,
            "setup, restore and turns must use the carried world burn key"
        );
        assert_eq!(
            burn_snapshot
                .accounts
                .get("registry-account")
                .unwrap()
                .admitted,
            7,
            "setup, restore and turns must use the carried account registry"
        );
    }

    #[test]
    fn hibernation_refusal_returns_the_live_legacy_or_unsnapshotable_world() {
        let mut legacy = compile(ECHO, SandboxLimits::default())
            .unwrap()
            .instantiate(7)
            .unwrap();
        let refusal = legacy.try_hibernate().unwrap_err();
        assert_eq!(refusal.reason(), &HibernationRefusalReason::NotPooledHub);
        legacy = refusal.into_world();
        assert_eq!(legacy.view().unwrap(), b"hello");

        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 1).unwrap();
        let wasm = wat::parse_str(ECHO).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let runner = Sandbox {
            pooled_pre: Some(Sandbox::prepare_pooled(&engine, &module).unwrap()),
            module,
            engine,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::PooledHubV1,
        };
        let mut pooled = runner.instantiate(9).unwrap();
        let refusal = pooled.try_hibernate().unwrap_err();
        assert_eq!(
            refusal.reason(),
            &HibernationRefusalReason::NoSnapshotRestore
        );
        pooled = refusal.into_world();
        assert_eq!(pooled.view().unwrap(), b"hello");
        assert!(runner.instantiate(11).is_err());
        drop(pooled);
        assert!(runner.instantiate(11).is_ok());
    }

    #[test]
    fn legacy_worlds_open_while_pooled_slots_are_exhausted() {
        let wasm = wat::parse_str(ECHO).unwrap();
        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 1).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let pooled = Sandbox {
            pooled_pre: Some(Sandbox::prepare_pooled(&engine, &module).unwrap()),
            module,
            engine,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::PooledHubV1,
        };
        let legacy = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::LegacyV1,
        )
        .unwrap();

        let mut occupied = pooled.instantiate(1).unwrap();
        assert!(pooled.instantiate(2).is_err());
        let mut independent = legacy.instantiate(2).unwrap();
        assert_eq!(independent.view().unwrap(), b"hello");
        assert_eq!(occupied.view().unwrap(), b"hello");
        assert!(pooled.instantiate(3).is_err());

        drop(occupied);
        let mut reopened = pooled.instantiate(3).unwrap();
        assert_eq!(reopened.view().unwrap(), b"hello");
        assert!(pooled.instantiate(4).is_err());
        let mut second_independent = legacy.instantiate(4).unwrap();
        assert_eq!(second_independent.view().unwrap(), b"hello");
        assert_eq!(independent.view().unwrap(), b"hello");
    }

    #[test]
    fn pooled_memory_growth_respects_pool_and_store_ceilings() {
        // Oracle: growth succeeds through the lower of the per-store
        // limit and 16 MiB pool ceiling, then fails without growing.
        let engine = new_sandbox_engine(RuntimeProfile::PooledHubV1, 2).unwrap();
        let wasm = wat::parse_str(ECHO.replace("1 1)", "1 512)")).unwrap();
        let module = Module::new(&engine, &wasm).unwrap();
        let pooled_pre = Sandbox::prepare_pooled(&engine, &module).unwrap();
        for ceiling in [8 * 1024 * 1024, 32 * 1024 * 1024] {
            let runner = Sandbox {
                engine: engine.clone(),
                module: module.clone(),
                pooled_pre: Some(pooled_pre.clone()),
                limits: SandboxLimits {
                    memory_bytes: ceiling,
                    ..SandboxLimits::default()
                },
                profile: RuntimeProfile::PooledHubV1,
            };
            let mut world = runner.instantiate(1).unwrap();
            let pages = (ceiling.min(POOLED_HUB_MEMORY_BYTES) / 65536) as u64;
            assert_eq!(world.memory.grow(&mut world.store, pages - 1).unwrap(), 1);
            assert!(world.memory.grow(&mut world.store, 1).is_err());
            assert_eq!(world.memory.size(&world.store), pages);
        }
    }

    #[test]
    fn pooled_handle_reuses_preparation_but_world_stores_remain_distinct() {
        let wasm = wat::parse_str(ECHO).unwrap();
        let legacy = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        assert!(legacy.pooled_pre.is_none());

        let pooled = Sandbox::compile_with_profile(
            &wasm,
            SandboxLimits::default(),
            RuntimeProfile::PooledHubV1,
        )
        .unwrap();
        let clone = pooled.clone();
        assert!(std::sync::Arc::ptr_eq(
            pooled.pooled_pre.as_ref().unwrap(),
            clone.pooled_pre.as_ref().unwrap(),
        ));

        let mut first = pooled.instantiate(7).unwrap();
        let second = clone.instantiate(9).unwrap();
        first
            .memory
            .write(&mut first.store, 60_000, &[0xa5; 32])
            .unwrap();
        let mut tail = [0xff; 32];
        second
            .memory
            .read(&second.store, 60_000, &mut tail)
            .unwrap();
        assert_eq!(tail, [0; 32]);
    }

    #[test]
    #[ignore = "opt-in low-count startup measurement"]
    fn matched_profile_open_and_reopen_measurement() {
        // Deliberately a tiny deterministic guest. This measures host open
        // and release cost, not gameplay, throughput or a production ceiling.
        let wasm = wat::parse_str(ECHO).unwrap();
        for profile in [RuntimeProfile::LegacyV1, RuntimeProfile::PooledHubV1] {
            let sandbox =
                Sandbox::compile_with_profile(&wasm, SandboxLimits::default(), profile).unwrap();
            for width in [1_u64, 8, 32] {
                let mut batches = Vec::with_capacity(2);
                for _ in 0..2 {
                    let mut open = Vec::with_capacity(width as usize);
                    let started = std::time::Instant::now();
                    for seed in 0..width {
                        open.push(sandbox.instantiate(seed).unwrap());
                    }
                    let open_ns = started.elapsed().as_nanos();
                    assert_eq!(open.len(), width as usize);
                    for guest in &mut open {
                        assert_eq!(guest.view().unwrap(), b"hello");
                    }
                    let released = std::time::Instant::now();
                    drop(open);
                    let drop_ns = released.elapsed().as_nanos();
                    batches.push((open_ns, drop_ns));
                }
                let [(open, release), (reopen, rerelease)] = batches.as_slice() else {
                    panic!("two matched batches required");
                };
                eprintln!(
                    "MATCHED_PROFILE_OPEN_OK profile={profile:?} stores={width} open_ns={open} release_ns={release} reopen_ns={reopen} rerelease_ns={rerelease}"
                );
            }
        }
    }

    #[test]
    fn pooled_modules_share_one_engine() {
        // Oracle: different module hashes use the same global pool,
        // rather than each compilation creating another 128 slots.
        let a = Sandbox::compile_with_profile(
            &wat::parse_str(ECHO).unwrap(),
            SandboxLimits::default(),
            RuntimeProfile::PooledHubV1,
        )
        .unwrap();
        let b = Sandbox::compile_with_profile(
            &wat::parse_str(JOURNAL_GUEST).unwrap(),
            SandboxLimits::default(),
            RuntimeProfile::PooledHubV1,
        )
        .unwrap();
        assert!(Engine::same(&a.engine, &b.engine));
    }

    proptest::proptest! {
        #[test]
        fn pooled_disk_keys_are_profile_separated(wasm in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..1024)) {
            // Oracle: distinct profile prefixes partition every source digest.
            proptest::prop_assert_ne!(
                module_cache_key_for_profile(&wasm, RuntimeProfile::LegacyV1),
                module_cache_key_for_profile(&wasm, RuntimeProfile::PooledHubV1)
            );
            proptest::prop_assert_eq!(module_cache_key(&wasm), module_cache_key_for_profile(&wasm, RuntimeProfile::LegacyV1));
        }
    }

    #[test]
    fn nan_guest_output_is_the_canonical_nan() {
        // Oracle (#18745): without NaN canonicalization the guest's
        // arithmetic NaN keeps its platform payload (0x7fa00001 on
        // x86); under the replay contract the only observable NaN
        // bit pattern is the canonical one, 0x7fc00000.
        let mut world = compile(NAN_GUEST, SandboxLimits::default())
            .unwrap()
            .instantiate(1)
            .unwrap();
        assert_eq!(world.view().unwrap(), 0x7fc0_0000_u32.to_le_bytes());
    }

    // Matched one-word ABI peers. The operand is loaded from guest memory
    // initialized by the host, rather than a constant folded by the compiler.
    fn arithmetic_view_guest(expression: &str) -> String {
        format!(
            r#"(module
               (memory (export "memory") 1 1)
               (func (export "plaza_alloc") (param i32) (result i32) (i32.const 512))
               (func (export "plaza_free") (param i32 i32))
               (func (export "plaza_init") (param i64) (result i32)
                 (i32.store (i32.const 0) (i32.wrap_i64 (local.get 0)))
                 (i32.const 0))
               (func (export "plaza_update") (param i32 i32 i32 i32) (result i32) (local.get 0))
               (func (export "plaza_view") (param i32) (result i32)
                 (i32.store (i32.const 32) {expression})
                 (i32.const 32))
               (func (export "plaza_out_len") (result i32) (i32.const 4)))"#
        )
    }

    #[test]
    #[ignore = "diagnostic timing: synthetic sandbox view-call baseline"]
    fn bench_arithmetic_nan_view_baseline() {
        use std::hint::black_box;
        use std::time::Instant;

        const CALLS: u32 = 2_000;
        const REPS: usize = 5;
        const SEED: u64 = 0x7fa0_0001;
        let cases = [
            (
                "integer",
                "(i32.add (i32.load (i32.const 0)) (i32.const 1))",
                0x7fa0_0002_u32,
            ),
            (
                "arithmetic_nan",
                "(i32.reinterpret_f32 (f32.add (f32.load (i32.const 0)) (f32.const 1)))",
                0x7fc0_0000_u32,
            ),
        ];
        for (label, expression, expected) in cases {
            let runner = compile(&arithmetic_view_guest(expression), SandboxLimits::default())
                .expect("matched arithmetic guest compiles");
            let profile = runner.runtime_profile().runtime_profile_id();
            let mut guest = runner.instantiate(SEED).expect("guest initializes");
            let expected = expected.to_le_bytes();
            for _ in 0..128 {
                assert_eq!(guest.view().expect("warm view succeeds"), expected);
            }
            let mut samples = [0; REPS];
            for sample in &mut samples {
                let started = Instant::now();
                for _ in 0..CALLS {
                    black_box(guest.view().expect("view succeeds"));
                }
                *sample = started.elapsed().as_nanos() / u128::from(CALLS);
                assert_eq!(guest.view().expect("post-sample view succeeds"), expected);
            }
            samples.sort_unstable();
            println!(
                "profile arithmetic_view case={label} arch={} runtime={profile} calls_per_rep={CALLS} reps={REPS} median_ns={} min_ns={}",
                std::env::consts::ARCH,
                samples[REPS / 2],
                samples[0],
            );
        }
    }

    #[test]
    fn journal_replay_reproduces_the_live_snapshot_bytes() {
        // Oracle (#18745): a recorded journal replayed into a fresh
        // instance produces exactly the live run's snapshot bytes,
        // and restoring that snapshot reproduces them again.
        let runner = compile(JOURNAL_GUEST, SandboxLimits::default()).unwrap();
        let journal: [&[u8]; 3] = [b"\x03", b"\x04", b"\x0a"];
        let mut live = runner.instantiate(7).unwrap();
        for event in journal {
            live.update(1, event).unwrap();
        }
        let live_snapshot = live.snapshot().unwrap().unwrap();
        assert_eq!(live_snapshot, 17_u32.to_le_bytes());

        let mut replayed = runner.instantiate(7).unwrap();
        for event in journal {
            replayed.update(1, event).unwrap();
        }
        assert_eq!(replayed.snapshot().unwrap().unwrap(), live_snapshot);

        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&live_snapshot).unwrap();
        assert_eq!(restored.snapshot().unwrap().unwrap(), live_snapshot);
    }

    #[test]
    fn compiling_the_same_bytes_again_shares_the_code_not_the_limits() {
        // #13941: a dev-loop edit compiled one candidate three times.
        // The second compile of the same bytes reuses the compiled
        // code, but keeps the limits it was given and still yields
        // instances that share nothing.
        let wasm = wat::parse_str(ECHO).unwrap();
        let first = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        let tight = SandboxLimits {
            fuel: 1_000,
            ..SandboxLimits::default()
        };
        let second = Sandbox::compile(&wasm, tight).unwrap();
        assert!(Module::same(&first.module, &second.module));
        assert_eq!(second.limits.fuel, 1_000);
        assert_eq!(first.limits.fuel, SandboxLimits::default().fuel);
        let mut a = first.instantiate(1).unwrap();
        let mut b = second.instantiate(1).unwrap();
        assert_eq!(a.view().unwrap(), b"hello");
        assert_eq!(b.view().unwrap(), b"hello");
    }

    #[test]
    fn a_kept_module_still_answers_to_the_export_policy() {
        // The compiled code is kept even when the export policy then
        // refuses it; the next compile of the same bytes must be
        // refused the same way, not served past the check.
        let wasm =
            wat::parse_str(r#"(module (memory (export "memory") 1 1) (func (export "rogue")))"#)
                .unwrap();
        for _ in 0..2 {
            let refused = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap_err();
            assert!(
                refused.to_string().contains("not in the ABI allowlist"),
                "{refused:#}"
            );
        }
    }

    #[test]
    fn spinning_guest_does_not_monopolize_a_runtime_worker() {
        // Oracle (#1067, F12.10): guest calls execute inside world
        // actors that share one Tokio runtime. On a one-worker
        // multi-thread runtime, a guest call burning a large fuel
        // budget must not stop another world's guest call from
        // completing first: the call runs in blocking context, so the
        // runtime hands the worker to a replacement thread for the
        // call's duration. Without that, the victim call below can
        // only run after the spin has exhausted its whole budget, and
        // the `spin_done` assertion fails.
        const SPIN_FUEL: u64 = 4_000_000_000;
        let spin_runner = compile(
            SPIN,
            SandboxLimits {
                fuel: SPIN_FUEL,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        let mut spin_world = spin_runner.instantiate(1).unwrap();
        let echo_runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let mut echo_world = echo_runner.instantiate(2).unwrap();
        // This oracle is about worker placement, not burn admission
        // (#1067 slice 2): a dedicated budget of two admits both
        // calls, so what differs is where the spin executes. The
        // shared default budget might admit only one call at a time
        // on a small machine, which would serialize the calls and
        // measure admission instead.
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        spin_world.set_burn_budget(std::sync::Arc::clone(&budget));
        echo_world.set_burn_budget(budget);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let spin_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let spin_flag = spin_done.clone();
        runtime.block_on(async move {
            let spin = tokio::spawn(async move {
                let result = spin_world.update(1, b"spin until fuel is gone");
                spin_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                result
            });
            // Let the spin task enter its guest call before contending
            // with it. The sleep itself can only complete once a worker
            // is free to poll this task again, which is part of what
            // the oracle measures.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            echo_world.update(1, b"event").unwrap();
            assert_eq!(echo_world.view().unwrap(), b"hello");
            assert!(
                !spin_done.load(std::sync::atomic::Ordering::SeqCst),
                "victim guest call waited for the spinning guest's whole fuel budget"
            );
            let result = spin.await.unwrap();
            let message = format!("{:#}", result.unwrap_err());
            assert!(
                message.contains("fuel exhausted"),
                "spin ended without fuel exhaustion: {message}"
            );
        });
    }

    #[test]
    fn two_spinning_guests_sharing_a_budget_of_one_serialize_their_burns() {
        // Oracle (#1067, F12.10 slice 2): burn admission bounds how
        // many guests burn at once, charged per key. Two spinning
        // guests on one budget of a single permit must never burn
        // concurrently — the second burn runs only after the first
        // exhausts its fuel (the budget's in-flight high-water mark
        // is the direct evidence) — and each spin's full burn lands
        // on its own key's charge.
        const SPIN_FUEL: u64 = 200_000_000;
        let runner = compile(
            SPIN,
            SandboxLimits {
                fuel: SPIN_FUEL,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(1));
        let mut threads = Vec::new();
        for (seed, key) in [(1_u64, "spinner-a"), (2_u64, "spinner-b")] {
            let mut world = runner.clone().instantiate(seed).unwrap();
            world.set_charge_key(key.to_owned());
            world.set_burn_budget(std::sync::Arc::clone(&budget));
            threads.push(std::thread::spawn(move || {
                let result = world.update(1, b"spin until fuel is gone");
                let message = format!("{:#}", result.unwrap_err());
                assert!(
                    message.contains("fuel exhausted"),
                    "spin ended without fuel exhaustion: {message}"
                );
            }));
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight_max, 1);
        assert_eq!(snapshot.in_flight, 0);
        for key in ["spinner-a", "spinner-b"] {
            let charge = &snapshot.keys[key];
            assert_eq!(charge.admitted, 1, "{key} admitted once");
            assert_eq!(
                charge.settled_fuel, SPIN_FUEL,
                "{key} charged its full burn"
            );
        }
    }

    #[test]
    fn a_light_world_waits_a_quantum_not_a_spinners_whole_budget() {
        // Oracle (#15577): with one burn permit, a spinner that holds
        // it gives way at its next quantum boundary, so a light
        // world's call completes while the spinner is still burning,
        // instead of after the spinner's whole fuel budget. The
        // spinner then finishes with the same outcome and full charge.
        const SPIN_FUEL: u64 = 2_000_000_000;
        let spinner_runner = compile(
            SPIN,
            SandboxLimits {
                fuel: SPIN_FUEL,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        let victim_runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(1));
        let mut spinner = spinner_runner.instantiate(1).unwrap();
        spinner.set_charge_key("spinner".to_owned());
        spinner.set_burn_budget(std::sync::Arc::clone(&budget));
        let mut victim = victim_runner.instantiate(2).unwrap();
        victim.set_charge_key("victim".to_owned());
        victim.set_burn_budget(std::sync::Arc::clone(&budget));

        let started = std::time::Instant::now();
        let spinning = std::thread::spawn(move || {
            let message = format!("{:#}", spinner.update(1, b"spin").unwrap_err());
            assert!(message.contains("fuel exhausted"), "{message}");
            started.elapsed()
        });
        while budget
            .snapshot()
            .keys
            .get("spinner")
            .is_none_or(|charge| charge.in_flight == 0)
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let asked = std::time::Instant::now();
        victim.update(7, b"light").unwrap();
        let victim_wait = asked.elapsed();
        let spinner_still_burning = !spinning.is_finished();
        let spin_time = spinning.join().unwrap();
        println!(
            "quantum oracle (#15577): victim call {victim_wait:?} beside a spinner \
             burning {spin_time:?}"
        );
        assert!(
            spinner_still_burning,
            "the light call finished while the spinner held a turn"
        );
        assert!(
            victim_wait * 4 < spin_time,
            "victim waited {victim_wait:?}, spinner ran {spin_time:?}"
        );
        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight_max, 1, "the bound held throughout");
        assert!(snapshot.keys["spinner"].yields >= 1, "{snapshot:?}");
        assert_eq!(snapshot.keys["spinner"].settled_fuel, SPIN_FUEL);
        assert_eq!(snapshot.keys["spinner"].admitted, 1);
        assert_eq!(snapshot.keys["victim"].admitted, 1);
    }

    #[test]
    fn idle_epochs_do_not_consume_the_next_guest_turn() {
        // Drive epochs manually so no wall-clock tick can land inside ECHO.
        let mut config = Config::new();
        config.consume_fuel(true).epoch_interruption(true);
        let engine = Engine::new(&config).unwrap();
        let runner = Sandbox {
            module: Module::new(&engine, wat::parse_str(ECHO).unwrap()).unwrap(),
            engine,
            pooled_pre: None,
            limits: SandboxLimits::default(),
            profile: RuntimeProfile::LegacyV1,
        };
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(1));
        let mut world = runner.instantiate(1).unwrap();
        world.set_charge_key("idle".to_owned());
        world.set_burn_budget(std::sync::Arc::clone(&budget));

        runner.engine.increment_epoch();
        world.update(7, b"light").unwrap();
        runner.engine.increment_epoch();
        assert_eq!(world.view().unwrap(), b"hello");

        let snapshot = budget.snapshot();
        let key = &snapshot.keys["idle"];
        assert_eq!(key.admitted, 2);
        assert_eq!(key.turn_checks, 0, "{snapshot:?}");
        assert!(!key.long_call, "{snapshot:?}");
        assert!(key.settled_fuel > 0);
        assert_eq!(snapshot.in_flight, 0);
    }

    #[test]
    fn a_multithread_runtime_yields_to_a_queued_victim_before_spinner_fuel_exhausts() {
        // Oracle (#15577): the runtime path must give the queued light
        // account a permit at an epoch boundary while two long updates
        // occupy the shared burn budget. The direct permit tests do not
        // exercise Tokio's block_in_place/Wasmtime callback integration.
        const SPIN_FUEL: u64 = 4_000_000_000;
        let spinner_runner = compile(
            SPIN,
            SandboxLimits {
                fuel: SPIN_FUEL,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        let victim_runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        let mut spinners = Vec::new();
        for key in ["spinner-a", "spinner-b"] {
            let mut spinner = spinner_runner.clone().instantiate(1).unwrap();
            spinner.set_charge_key(key.to_owned());
            spinner.set_caller_account(Some("spinner-account".to_owned()));
            spinner.set_burn_budget(std::sync::Arc::clone(&budget));
            spinners.push(spinner);
        }
        let mut victim = victim_runner.instantiate(2).unwrap();
        victim.set_charge_key("victim".to_owned());
        victim.set_caller_account(Some("victim-account".to_owned()));
        victim.set_burn_budget(std::sync::Arc::clone(&budget));

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let mut spinner_tasks = Vec::new();
            for mut spinner in spinners {
                spinner_tasks.push(tokio::spawn(async move {
                    let message = format!("{:#}", spinner.update(1, b"spin").unwrap_err());
                    assert!(message.contains("fuel exhausted"), "{message}");
                }));
            }
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while budget.snapshot().in_flight < 2 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("both spinners entered the budget");

            // A Wasmtime epoch can grant the victim its permit before this
            // thread polls the queue. Time the whole request and verify its
            // durable wait counter after settlement instead of sampling depth.
            let started = std::time::Instant::now();
            let mut victim_task = tokio::spawn(async move {
                victim.update(7, b"light").unwrap();
                assert_eq!(victim.view().unwrap(), b"hello");
            });
            let completed_before_timeout = match tokio::time::timeout(
                std::time::Duration::from_millis(250),
                &mut victim_task,
            )
            .await
            {
                Ok(result) => {
                    result.expect("the victim completed without panicking");
                    true
                }
                Err(_) => false,
            };
            let victim_wait = started.elapsed();
            let spinner_still_burning = spinner_tasks.iter().any(|task| !task.is_finished());

            for task in spinner_tasks {
                task.await.unwrap();
            }
            if !completed_before_timeout {
                victim_task.await.expect("the timed-out victim eventually completed without panicking");
            }
            let turn_state = budget.snapshot();
            assert!(
                turn_state.keys["victim"].waits > 0,
                "victim never queued behind the two spinners: {turn_state:?}"
            );
            let yielded = turn_state.keys["spinner-a"].yields
                + turn_state.keys["spinner-b"].yields;

            assert!(
                completed_before_timeout,
                "queued victim waited {:?} instead of receiving an epoch turn; spinner_yields={}, snapshot={:?}",
                victim_wait,
                yielded,
                turn_state
            );
            assert!(
                spinner_still_burning,
                "victim completed only after both spinners exhausted their fuel"
            );
            assert!(yielded > 0, "no spinner yielded its permit to the queued victim");
            assert_eq!(turn_state.in_flight, 0, "all permits settled: {turn_state:?}");
            for key in ["spinner-a", "spinner-b"] {
                assert_eq!(
                    turn_state.keys[key].settled_fuel,
                    SPIN_FUEL,
                    "{key} remains charged its actual full fuel: {turn_state:?}"
                );
            }
            assert_eq!(
                turn_state.accounts["spinner-account"].settled_fuel,
                SPIN_FUEL * 2,
                "account billing remains exact across yielded turns: {turn_state:?}"
            );
        });
    }

    #[test]
    fn a_registry_entry_charges_the_registry_account() {
        // Oracle (#1067 per-account quotas): a world with an admin
        // registry entry is charged to the registry's account, not
        // to its caller and not to its own bucket — the entry wins
        // resolution at the charge path itself.
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        let mut world = runner.instantiate(3).unwrap();
        world.set_charge_key("world-registered".to_owned());
        world.set_burn_budget(std::sync::Arc::clone(&budget));
        world.set_caller_account(Some("acct-caller".to_owned()));
        let mut registry = crate::account_charge::WorldAccountRegistry::new();
        registry.insert(
            "world-registered",
            crate::account_charge::WorldChargeConfig {
                account: Some("acct-registry".to_owned()),
                mode: crate::account_charge::ChargeMode::Caller,
            },
        );
        world.set_account_registry(std::sync::Arc::new(registry));

        world.update(1, b"event").unwrap();

        let snapshot = budget.snapshot();
        let account = &snapshot.accounts["acct-registry"];
        assert_eq!(account.admitted, 1);
        assert_eq!(
            account.settled_fuel,
            world.last_fuel(GuestCall::Update),
            "the account is charged the call's actual fuel"
        );
        assert!(!snapshot.accounts.contains_key("acct-caller"));
        assert_eq!(snapshot.keys["world-registered"].admitted, 1);
    }

    #[test]
    fn a_creator_mode_guest_charges_its_creator_and_a_caller_mode_guest_its_caller() {
        // Oracle (#1067): the (a) and (d) modes at the funnel —
        // creator-configured worlds charge the recorded creator;
        // default worlds charge the installed caller.
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(4));

        let mut created = runner.instantiate(4).unwrap();
        created.set_charge_key("world-created".to_owned());
        created.set_burn_budget(std::sync::Arc::clone(&budget));
        created.set_charge_config(crate::account_charge::WorldChargeConfig {
            account: None,
            mode: crate::account_charge::ChargeMode::Creator,
        });
        created.set_creator_account(Some("acct-creator".to_owned()));
        created.set_caller_account(Some("acct-caller".to_owned()));
        created.update(1, b"event").unwrap();

        let mut called = runner.instantiate(5).unwrap();
        called.set_charge_key("world-called".to_owned());
        called.set_burn_budget(std::sync::Arc::clone(&budget));
        called.set_caller_account(Some("acct-caller".to_owned()));
        called.update(1, b"event").unwrap();

        let snapshot = budget.snapshot();
        assert_eq!(snapshot.accounts["acct-creator"].admitted, 1);
        assert_eq!(snapshot.accounts["acct-caller"].admitted, 1);
        assert!(
            !snapshot.accounts.contains_key("world-created"),
            "the creator-mode world never lands in its own bucket"
        );
        assert!(
            !snapshot.accounts.contains_key("world-called"),
            "the caller-mode world never lands in its own bucket"
        );
    }

    #[test]
    fn a_creator_mode_guest_without_a_creator_fails_visibly_and_charges_nothing() {
        // Oracle (#1067): a world configured for creator-principal
        // charging with no recorded creator must not quietly charge
        // its caller instead — the call fails with the reason, no
        // permit is taken, and the failure repeats identically (the
        // instance is not poisoned into a different message).
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let budget = std::sync::Arc::new(crate::guest_burn::GuestBurnBudget::new(2));
        let mut world = runner.instantiate(6).unwrap();
        world.set_charge_key("world-creatorless".to_owned());
        world.set_burn_budget(std::sync::Arc::clone(&budget));
        world.set_charge_config(crate::account_charge::WorldChargeConfig {
            account: None,
            mode: crate::account_charge::ChargeMode::Creator,
        });
        world.set_caller_account(Some("acct-caller".to_owned()));

        let error = world.update(1, b"event").unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("world-creatorless") && message.contains("no recorded creator"),
            "the failure names the world and the reason: {message}"
        );
        let view_error = world.view().unwrap_err();
        assert!(
            format!("{view_error:#}").contains("no recorded creator"),
            "the failure is the resolution error, not a poisoned-guest message: {view_error:#}"
        );

        let snapshot = budget.snapshot();
        assert_eq!(snapshot.in_flight, 0);
        assert!(
            snapshot.keys.is_empty() && snapshot.accounts.is_empty(),
            "nothing was charged to anyone: {snapshot:?}"
        );
    }

    #[test]
    fn guest_calls_under_a_runtime_match_plain_thread_results_and_fuel() {
        // The blocking-context wrap (#1067) must not change what a call
        // does: same result and same fuel accounting on a multi-thread
        // runtime as on a plain thread.
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let mut plain = runner.instantiate(7).unwrap();
        plain.update(1, b"event").unwrap();
        let plain_view = plain.view().unwrap();
        let plain_fuel = plain.last_fuel(GuestCall::Update);

        let mut on_runtime = runner.instantiate(7).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (runtime_view, runtime_fuel) = runtime.block_on(async move {
            on_runtime.update(1, b"event").unwrap();
            let view = on_runtime.view().unwrap();
            (view, on_runtime.last_fuel(GuestCall::Update))
        });
        assert_eq!(runtime_view, plain_view);
        assert_eq!(runtime_fuel, plain_fuel);
        assert!(runtime_fuel > 0);
    }

    #[test]
    fn import_free_guest_runs_and_returns_bounded_bytes() {
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let mut world = runner.instantiate(123).unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
        world.update(1, b"event").unwrap();
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn an_account_at_its_fuel_rate_refuses_the_next_update() {
        let limits = SandboxLimits {
            fuel: 10_000,
            ..SandboxLimits::default()
        };
        let runner = compile(ECHO, limits).unwrap();
        let mut world = runner.instantiate(123).unwrap();
        // One invocation's allowance exactly fills the account's window.
        world.set_fuel_rate_budget(id_caps::account_quota::FuelRateBudget::new(limits.fuel));
        world.update(1, b"event").unwrap();
        let refusal = world
            .update(1, b"event")
            .unwrap_err()
            .downcast::<id_caps::account_quota::FuelRateRefusal>()
            .unwrap();
        assert_eq!(refusal.limit_per_second, limits.fuel);
        assert_eq!(refusal.charged_in_window, limits.fuel);
        assert_eq!(refusal.requested_fuel, limits.fuel);
        // The refused invocation never ran: only one update is metered.
        assert_eq!(world.metrics().get(GuestCall::Update).calls, 1);
        // A refusal is recoverable, not poisoning: reads still serve.
        assert_eq!(world.view().unwrap(), b"hello");
    }

    #[test]
    fn a_fuel_rate_budget_accounts_each_admitted_allowance() {
        let limits = SandboxLimits {
            fuel: 10_000,
            ..SandboxLimits::default()
        };
        let runner = compile(ECHO, limits).unwrap();
        let mut world = runner.instantiate(123).unwrap();
        world.set_fuel_rate_budget(id_caps::account_quota::FuelRateBudget::new(limits.fuel * 3));
        for _ in 0..3 {
            world.update(1, b"event").unwrap();
        }
        assert!(world.update(1, b"event").is_err());
        let budget = world.fuel_rate_budget().unwrap();
        assert_eq!(budget.total_charged(), limits.fuel * 3);
        assert_eq!(budget.charged_in_window(), limits.fuel * 3);
        assert_eq!(budget.refusal_count(), 1);
    }

    #[test]
    fn an_oversized_event_does_not_consume_the_fuel_budget() {
        let limits = SandboxLimits {
            fuel: 10_000,
            ..SandboxLimits::default()
        };
        let runner = compile(ECHO, limits).unwrap();
        let mut world = runner.instantiate(123).unwrap();
        // One allowance exactly fills the account's window.
        world.set_fuel_rate_budget(id_caps::account_quota::FuelRateBudget::new(limits.fuel));
        let oversized = vec![b'e'; limits.message_bytes + 1];
        assert!(world.update(1, &oversized).is_err());
        // The rejected non-invocation charged nothing: the next
        // valid event still fits the window.
        world.update(1, b"event").unwrap();
        let budget = world.fuel_rate_budget().unwrap();
        assert_eq!(budget.total_charged(), limits.fuel);
        assert_eq!(budget.refusal_count(), 0);
    }

    /// Property coverage for the admission accounting invariants
    /// (Codex review on #12557): generated allowance, quota, event
    /// size, and admission/refusal sequences, checked against an
    /// explicit accounting oracle — bounded charges, and refused
    /// calls that neither execute nor alter invocation metrics nor
    /// poison the instance. The examples above stay as smoke
    /// coverage.
    mod admission_property {
        use super::*;
        use proptest::prelude::*;

        /// The oracle: what the ledger and the invocation metrics
        /// must say after each event. The admission clock is pinned
        /// for the whole case (see below), so no window rolls
        /// mid-case and the window charge is just the sum of
        /// admitted allowances; the case then steps the clock by
        /// hand to cover a rollover deterministically.
        #[derive(Debug, Default)]
        struct Oracle {
            charged: u64,
            refusals: u64,
            calls: u64,
        }

        proptest! {
            #[test]
            fn admission_accounting_matches_its_oracle(
                (fuel, budget_limit) in (10_000u64..=100_000u64)
                    .prop_flat_map(|fuel| (Just(fuel), 0..=fuel * 5)),
                ops in prop::collection::vec(
                    prop_oneof![
                        8 => 0..=1024usize,
                        // Past the 1 MiB message ceiling: rejected
                        // before admission, so it must charge nothing.
                        2 => (1024 * 1024 + 1usize)..=(1024 * 1024 + 512usize),
                    ],
                    0..=32,
                ),
            ) {
                let limits = SandboxLimits {
                    fuel,
                    ..SandboxLimits::default()
                };
                // Every case runs the identical ECHO module; only the
                // fuel limit differs. Compiling it per case cost ~28 ms
                // of the ~30 ms a case spent before its first update
                // (#15142), so compile once per process and give each
                // case a runner over the shared engine/module with its
                // own limits. Validation is unchanged: it runs once, on
                // the same bytes, at the first case.
                static ECHO_RUNNER: std::sync::OnceLock<Sandbox> =
                    std::sync::OnceLock::new();
                let base = ECHO_RUNNER
                    .get_or_init(|| compile(ECHO, SandboxLimits::default()).unwrap());
                let runner = Sandbox {
                    engine: base.engine.clone(),
                    module: base.module.clone(),
                    pooled_pre: base.pooled_pre.clone(),
                    limits,
                    profile: base.profile,
                };
                let mut world = runner.instantiate(123).unwrap();
                world.set_fuel_rate_budget(
                    id_caps::account_quota::FuelRateBudget::new(budget_limit),
                );
                // Pin the admission clock (#1067): the budget's
                // window can only roll when this case steps it, never
                // because the test process was descheduled mid-case.
                let fuel_now = std::time::Instant::now();
                world.set_fuel_now_for_test(fuel_now);
                let mut oracle = Oracle::default();
                for len in ops {
                    let event = vec![b'e'; len];
                    let result = world.update(1, &event);
                    if len > limits.message_bytes {
                        // Oversized: rejected before admission, so
                        // neither the budget nor the metrics move.
                        prop_assert!(result.is_err());
                        prop_assert!(
                            result
                                .unwrap_err()
                                .downcast_ref::<id_caps::account_quota::FuelRateRefusal>()
                                .is_none(),
                            "an oversized event is a size rejection, not a fuel refusal"
                        );
                    } else if oracle
                        .charged
                        .checked_add(fuel)
                        .is_none_or(|total| total > budget_limit)
                    {
                        // Refused whole at admission: the guest
                        // never ran, so nothing is metered.
                        let refusal = result
                            .unwrap_err()
                            .downcast::<id_caps::account_quota::FuelRateRefusal>()
                            .unwrap();
                        prop_assert_eq!(refusal.charged_in_window, oracle.charged);
                        prop_assert_eq!(refusal.requested_fuel, fuel);
                        oracle.refusals += 1;
                    } else {
                        prop_assert!(result.is_ok());
                        oracle.charged += fuel;
                        oracle.calls += 1;
                    }
                    // Bounded charges, exact refusal accounting, and
                    // metrics that count admitted invocations only —
                    // after every operation.
                    let budget = world.fuel_rate_budget().unwrap();
                    prop_assert_eq!(budget.total_charged(), oracle.charged);
                    prop_assert_eq!(budget.charged_in_window(), oracle.charged);
                    prop_assert_eq!(budget.refusal_count(), oracle.refusals);
                    prop_assert_eq!(world.metrics().get(GuestCall::Update).calls, oracle.calls);
                    // A refusal never poisons the instance: reads
                    // still serve. (The view's bytes are not pinned
                    // here: the echo fixture's allocator returns 0,
                    // so an event longer than 32 bytes overwrites
                    // its "hello" data — that is the fixture, not
                    // poisoning.)
                    prop_assert!(world.view().is_ok());
                }
                // Step the pinned clock past the window (#1067): the
                // ledger restarts from zero, so an allowance that
                // fits the limit is admitted fresh, and one larger
                // than the limit is still refused — now with an
                // empty window behind it.
                world.set_fuel_now_for_test(fuel_now + std::time::Duration::from_secs(2));
                let rolled = world.update(1, &[]);
                if fuel <= budget_limit {
                    prop_assert!(rolled.is_ok());
                    prop_assert_eq!(
                        world.fuel_rate_budget().unwrap().charged_in_window(),
                        fuel
                    );
                } else {
                    prop_assert!(rolled.is_err());
                    prop_assert!(
                        rolled
                            .unwrap_err()
                            .downcast_ref::<id_caps::account_quota::FuelRateRefusal>()
                            .is_some(),
                        "a fresh window still refuses an allowance larger than the limit"
                    );
                    prop_assert_eq!(
                        world.fuel_rate_budget().unwrap().charged_in_window(),
                        0
                    );
                }
            }
        }
    }

    #[test]
    fn checked_in_roc_examples_export_abi_version_one() {
        for wasm in [
            include_bytes!("../../../examples/roc-counter/counter.wasm").as_slice(),
            include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm").as_slice(),
        ] {
            let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
            let mut store = Store::new(&runner.engine, ());
            store.set_epoch_deadline(u64::MAX / 2);
            store.set_fuel(runner.limits.fuel).unwrap();
            let instance = Instance::new(&mut store, &runner.module, &[]).unwrap();
            let abi_version = instance
                .get_typed_func::<(), i32>(&mut store, "plaza_abi_version")
                .unwrap()
                .call(&mut store, ())
                .unwrap();

            assert_eq!(abi_version, 1);
        }
    }

    // ---- Plaza guest ABI conformance suite (F12.7, #1064) -----------------
    //
    // The contract under test is `examples/roc-world/ABI.md` (v1). The suite
    // loads the checked-in Wasm modules — no Roc toolchain required — and
    // asserts the documented export surface and wire behaviour end to end:
    // signatures, the version getter, buffer ownership and the shared
    // output slot, snapshot/restore round-trips, and the capability
    // protocol exercised through the world-fixture base (#544/#239).
    // Every failure names the offending export or module so a future ABI
    // change fails loudly instead of drifting silently.

    const ABI_MD: &str = include_str!("../../../examples/roc-world/ABI.md");

    const CONFORMANCE_MODULES: [(&str, &[u8]); 4] = [
        (
            "roc-counter",
            include_bytes!("../../../examples/roc-counter/counter.wasm"),
        ),
        (
            "rust-counter",
            include_bytes!("../../../examples/rust-counter/counter.wasm"),
        ),
        (
            "zig-counter",
            include_bytes!("../../../examples/zig-counter/counter.wasm"),
        ),
        (
            "tic-tac-toe",
            include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm"),
        ),
    ];

    /// Parse the ABI.md export table into (name, params, results) triples.
    /// Signature cells spell types with labels (`(i32 byte_len) -> i32 ptr`);
    /// only the `i32`/`i64` tokens are part of the Wasm signature. Types are
    /// compared by kind name because wasmtime's `ValType` is not `PartialEq`.
    fn abi_documented_signatures() -> Vec<(String, Vec<&'static str>, Vec<&'static str>)> {
        let types = |text: &str| -> Vec<&'static str> {
            text.split(|c: char| !(c.is_ascii_alphanumeric()))
                .filter(|token| !token.is_empty())
                .filter_map(|token| match token {
                    "i32" => Some("i32"),
                    "i64" => Some("i64"),
                    _ => None,
                })
                .collect()
        };
        let mut documented = Vec::new();
        for line in ABI_MD.lines() {
            let mut cells = line.split('|');
            let _ = cells.next();
            let Some(name) = cells.next() else { continue };
            let name = name.trim().trim_matches('`');
            if !name.starts_with("plaza_") {
                continue;
            }
            let signature = cells.next().unwrap_or("").trim().trim_matches('`');
            let (params, results) = signature.split_once("->").unwrap_or((signature, ""));
            let results = results.trim();
            documented.push((
                name.to_owned(),
                types(params),
                if results == "()" {
                    Vec::new()
                } else {
                    types(results)
                },
            ));
        }
        documented
    }

    fn conformance_raw_instance(runner: &Sandbox) -> (Store<()>, Instance) {
        let mut store = Store::new(&runner.engine, ());
        store.set_epoch_deadline(u64::MAX / 2);
        store.set_fuel(runner.limits.fuel).unwrap();
        let instance = Instance::new(&mut store, &runner.module, &[]).unwrap();
        (store, instance)
    }

    #[test]
    fn conformance_documented_exports_match_abi_md_signatures() {
        let documented = abi_documented_signatures();
        assert_eq!(
            documented.len(),
            16,
            "ABI.md should document 16 plaza_* exports, parsed: {documented:?}"
        );
        for (label, wasm) in CONFORMANCE_MODULES {
            let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
            let (mut store, instance) = conformance_raw_instance(&runner);
            for export in runner.module.exports() {
                let name = export.name();
                if matches!(name, "__stack_pointer" | "__stack_low" | "__stack_high") {
                    let global = instance.get_global(&mut store, name).unwrap();
                    let ty = global.ty(&store);
                    assert!(ty.content().is_i32(), "{label}: wrong type for {name}");
                    assert_eq!(ty.mutability().is_var(), name == "__stack_pointer");
                    continue;
                }
                assert!(
                    name == "memory" || documented.iter().any(|(n, _, _)| n == name),
                    "{label}: export `{name}` is not documented in ABI.md"
                );
            }
            assert!(
                instance.get_memory(&mut store, "memory").is_some(),
                "{label}: missing the required `memory` export"
            );
            let type_names = |types: Vec<wasmtime::ValType>| -> Vec<String> {
                types
                    .iter()
                    .map(|ty| match ty {
                        wasmtime::ValType::I32 => "i32".to_owned(),
                        wasmtime::ValType::I64 => "i64".to_owned(),
                        other => format!("{other:?}"),
                    })
                    .collect()
            };
            // ABI.md documents the profile getters
            // (`plaza_compiler_dialect_version` / `plaza_state_codec_version`)
            // as an optional pair: "legacy modules may omit both profile
            // getters". The host enforces the same rule (an incomplete pair
            // is a GuestProfileRefusal), so a module may omit both — but
            // never exactly one — and any getter that is present must match
            // the documented signature checked below. Every other documented
            // export is required. (#13843: all four checked-in conformance
            // modules omit the pair, as ABI.md permits.)
            const PROFILE_GETTERS: [&str; 2] = [
                "plaza_compiler_dialect_version",
                "plaza_state_codec_version",
            ];
            for (name, params, results) in &documented {
                let Some(func) = instance.get_func(&mut store, name) else {
                    if PROFILE_GETTERS.contains(&name.as_str()) {
                        for getter in PROFILE_GETTERS {
                            assert!(
                                instance.get_func(&mut store, getter).is_none(),
                                "{label}: profile getter `{getter}` is present but `{name}` is missing: the documented profile getters are an optional pair, never a single"
                            );
                        }
                        continue;
                    }
                    panic!("{label}: documented export `{name}` is missing");
                };
                let ty = func.ty(&mut store);
                assert_eq!(
                    type_names(ty.params().collect()),
                    params.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                    "{label}: export `{name}` parameter signature differs from ABI.md"
                );
                assert_eq!(
                    type_names(ty.results().collect()),
                    results.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                    "{label}: export `{name}` result signature differs from ABI.md"
                );
            }
        }
    }

    #[test]
    fn conformance_abi_version_export_returns_one() {
        for (label, wasm) in CONFORMANCE_MODULES {
            let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
            let (mut store, instance) = conformance_raw_instance(&runner);
            let version = instance
                .get_typed_func::<(), i32>(&mut store, "plaza_abi_version")
                .unwrap_or_else(|e| panic!("{label}: export `plaza_abi_version` is unusable: {e}"))
                .call(&mut store, ())
                .unwrap();
            assert_eq!(
                version, 1,
                "{label}: export `plaza_abi_version` must return 1 for ABI v1"
            );
        }
    }

    #[test]
    fn conformance_buffer_ownership_and_shared_output_slot() {
        // The canonical Roc guest, driven at the raw ABI level: the host
        // allocates guest-owned input, writes the event, frees the exact
        // allocation after the call, and reads outputs through the one
        // shared pointer + `plaza_out_len` slot.
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let (mut store, instance) = conformance_raw_instance(&runner);
        let memory = instance.get_memory(&mut store, "memory").unwrap();
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut store, "plaza_alloc")
            .unwrap();
        let free = instance
            .get_typed_func::<(i32, i32), ()>(&mut store, "plaza_free")
            .unwrap();
        let init = instance
            .get_typed_func::<i64, i32>(&mut store, "plaza_init")
            .unwrap();
        let update = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&mut store, "plaza_update")
            .unwrap();
        let view = instance
            .get_typed_func::<i32, i32>(&mut store, "plaza_view")
            .unwrap();
        let snapshot = instance
            .get_typed_func::<i32, i32>(&mut store, "plaza_snapshot")
            .unwrap();
        let restore = instance
            .get_typed_func::<(i32, i32), i32>(&mut store, "plaza_restore")
            .unwrap();
        let out_len = instance
            .get_typed_func::<(), i32>(&mut store, "plaza_out_len")
            .unwrap();
        let error_ptr = instance
            .get_typed_func::<(), i32>(&mut store, "plaza_error_ptr")
            .unwrap();
        let error_len = instance
            .get_typed_func::<(), i32>(&mut store, "plaza_error_len")
            .unwrap();

        let read_output = |store: &mut Store<()>, ptr: i32| -> Vec<u8> {
            let len = out_len.call(&mut *store, ()).unwrap();
            assert!(
                len > 0,
                "export output must leave a positive `plaza_out_len`"
            );
            let mut buf = vec![0u8; usize::try_from(len).unwrap()];
            memory
                .read(&*store, usize::try_from(ptr).unwrap(), &mut buf)
                .unwrap();
            buf
        };

        let model = init.call(&mut store, 7).unwrap();
        // Host -> guest input: allocate, write, call, free the allocation.
        let event = b"inc";
        let in_ptr = alloc
            .call(&mut store, i32::try_from(event.len()).unwrap())
            .unwrap();
        assert!(in_ptr > 0, "`plaza_alloc` must return a usable pointer");
        memory
            .write(&mut store, usize::try_from(in_ptr).unwrap(), event)
            .unwrap();
        let model = update
            .call(
                &mut store,
                (model, 1, in_ptr, i32::try_from(event.len()).unwrap()),
            )
            .unwrap();
        free.call(&mut store, (in_ptr, i32::try_from(event.len()).unwrap()))
            .unwrap();

        let view_ptr = view.call(&mut store, model).unwrap();
        let view_bytes = read_output(&mut store, view_ptr);
        assert!(
            String::from_utf8(view_bytes.clone())
                .unwrap()
                .contains("count=1"),
            "view after one inc: {}",
            String::from_utf8_lossy(&view_bytes)
        );
        // The diagnostic pair is readable at rest and within its cap.
        let diag_len = error_len.call(&mut store, ()).unwrap();
        assert!(
            (0..=4096).contains(&diag_len),
            "`plaza_error_len` at rest must be within the 4096-byte cap, got {diag_len}"
        );
        let _ = error_ptr.call(&mut store, ()).unwrap();

        // `plaza_snapshot` reuses the same output slot; a following view
        // call re-owns it and returns the identical bytes.
        let snapshot_ptr = snapshot.call(&mut store, model).unwrap();
        let snapshot_bytes = read_output(&mut store, snapshot_ptr);
        let view_ptr = view.call(&mut store, model).unwrap();
        assert_eq!(read_output(&mut store, view_ptr), view_bytes);

        // Restore consumes a host-allocated snapshot buffer, freed after.
        let snap_ptr = alloc
            .call(&mut store, i32::try_from(snapshot_bytes.len()).unwrap())
            .unwrap();
        memory
            .write(
                &mut store,
                usize::try_from(snap_ptr).unwrap(),
                &snapshot_bytes,
            )
            .unwrap();
        let restored = restore
            .call(
                &mut store,
                (snap_ptr, i32::try_from(snapshot_bytes.len()).unwrap()),
            )
            .unwrap();
        free.call(
            &mut store,
            (snap_ptr, i32::try_from(snapshot_bytes.len()).unwrap()),
        )
        .unwrap();
        let view_ptr = view.call(&mut store, restored).unwrap();
        assert_eq!(read_output(&mut store, view_ptr), view_bytes);
    }

    #[test]
    fn conformance_snapshot_restore_round_trip_is_byte_identical() {
        for (label, wasm) in CONFORMANCE_MODULES {
            let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
            let mut world = runner.instantiate(7).unwrap();
            if label == "roc-counter" {
                world.update(1, b"inc").unwrap();
                world.update(1, b"inc").unwrap();
            }
            let view_before = world.view().unwrap();
            let records_before = world.records().unwrap();
            if let Some(records) = &records_before {
                let value: serde_json::Value = serde_json::from_slice(records)
                    .unwrap_or_else(|e| panic!("{label}: `plaza_records` output is not JSON: {e}"));
                assert!(
                    value.is_object(),
                    "{label}: `plaza_records` must return a JSON object of string keys"
                );
            }
            if let Some(wants) = world.wants().unwrap() {
                let text = String::from_utf8(wants).unwrap();
                crate::world_caps::parse_wants(&text).unwrap_or_else(|e| {
                    panic!("{label}: `plaza_wants` document fails the capability schema: {e}")
                });
            }
            let snapshot = world
                .snapshot()
                .unwrap()
                .unwrap_or_else(|| panic!("{label}: the Roc host must export `plaza_snapshot`"));
            let mut restored = runner.instantiate(7).unwrap();
            restored.restore(&snapshot).unwrap();
            assert_eq!(
                restored.view().unwrap(),
                view_before,
                "{label}: view differs after snapshot/restore"
            );
            assert_eq!(
                restored.records().unwrap(),
                records_before,
                "{label}: records differ after snapshot/restore"
            );
            // The ABI's probe rule: a restored model re-snapshots to the
            // exact bytes the host journaled.
            assert_eq!(
                restored.snapshot().unwrap().unwrap(),
                snapshot,
                "{label}: snapshot after restore is not byte-identical"
            );
        }
    }

    #[test]
    fn conformance_capability_protocol_replays_through_the_fixture_base() {
        use crate::world::{WorldEvent, WorldEventKind, WorldProgram};
        use crate::world_fixture::{Fixture, FixtureEvent, FixtureHeader, Verdict};

        let wasm = include_bytes!("../../../examples/roc-chat/roc-chat.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        let mut events: Vec<FixtureEvent> = Vec::new();
        let mut sequence = 0u64;
        let mut input = |live: &mut WorldInstance, events: &mut Vec<FixtureEvent>, bytes: &[u8]| {
            sequence += 1;
            WorldProgram::update(
                live,
                &WorldEvent {
                    sequence,
                    participant_id: 1,
                    kind: WorldEventKind::Input(bytes.to_vec()),
                },
            )
            .unwrap();
            events.push(FixtureEvent::Input {
                sequence,
                participant_id: 1,
                bytes: bytes.to_vec(),
            });
        };
        let host =
            |live: &mut WorldInstance, events: &mut Vec<FixtureEvent>, event: serde_json::Value| {
                WorldProgram::update(
                    live,
                    &WorldEvent {
                        sequence: 0,
                        participant_id: 0,
                        kind: WorldEventKind::System {
                            event: event.to_string(),
                        },
                    },
                )
                .unwrap();
                events.push(FixtureEvent::System {
                    event: event.to_string(),
                });
            };

        // Type "hi" and submit: the guest requests `chat.say` as r0, and
        // the document must satisfy the capability schema in world_caps.
        input(&mut live, &mut events, b"h");
        input(&mut live, &mut events, b"i");
        input(&mut live, &mut events, b"\r");
        let wants = WorldProgram::wants(&mut live).unwrap().unwrap();
        let parsed = crate::world_caps::parse_wants(&wants).unwrap();
        assert!(
            parsed
                .requests
                .iter()
                .any(|r| r.id == "r0" && r.cap == "chat.say"),
            "expected a chat.say request r0 in wants: {wants}"
        );
        host(
            &mut live,
            &mut events,
            serde_json::json!({"cap":"result","id":"r0","ok":true,"value":{"sequence":1}}),
        );
        // Ask for history: answered as r1, the view reports the line.
        for byte in b"hist" {
            input(&mut live, &mut events, &[*byte]);
        }
        input(&mut live, &mut events, b"\r");
        let wants = WorldProgram::wants(&mut live).unwrap().unwrap();
        assert!(wants.contains("chat.history"), "wants after hist: {wants}");
        host(
            &mut live,
            &mut events,
            serde_json::json!({
                "cap": "result",
                "id": "r1",
                "ok": true,
                "value": {"lines": [{"sequence": 1, "participant": 1, "text": "hi"}]},
            }),
        );
        let live_view = String::from_utf8(live.view().unwrap()).unwrap();
        assert_eq!(live_view, "chat seen=1 last=hi input=");
        let live_records = WorldProgram::records(&mut live).unwrap();

        // The same session as a fixture (#239 base): encode/decode round
        // trip, module check, then replay and the #544 determinism verify.
        let fixture = Fixture {
            header: FixtureHeader {
                world_id: "roc-chat-conformance".to_owned(),
                module_hash: Some(crate::world_session::module_hash(wasm)),
                current_sequence: sequence,
                complete: true,
                records: live_records
                    .as_deref()
                    .map(|text| crate::world::parse_records(text).unwrap()),
            },
            events,
        };
        let text = crate::world_fixture::encode(&fixture.header, &fixture.events);
        let decoded = crate::world_fixture::decode(&text).unwrap();
        assert_eq!(decoded, fixture);
        crate::world_fixture::check_module(&decoded.header, wasm).unwrap();
        let replayed = crate::world_fixture::replay(&runner, 7, &decoded, false).unwrap();
        assert_eq!(
            replayed.view.as_deref(),
            Some(live_view.as_str()),
            "fixture replay must reproduce the live view"
        );
        if decoded.header.records.is_some() {
            assert_eq!(replayed.verdict, Verdict::Match);
        }
        let verification = crate::world_fixture::verify(&runner, 7, &decoded, false).unwrap();
        assert!(
            verification.is_deterministic(),
            "fixture replay diverged: {:?}",
            verification.divergence
        );
        assert!(
            verification.steps > 0,
            "verify must compare per-event records"
        );
    }

    #[test]
    fn checked_in_roc_counter_compiles_and_initializes_in_the_import_free_sandbox() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut world = runner.instantiate(7).unwrap();
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("count=0")
        );
        world.update(1, b"inc").unwrap();
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("count=1")
        );
        world.update(1, b"inc").unwrap();
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("count=2")
        );
    }

    #[tokio::test]
    async fn checked_in_roc_counter_runs_as_the_authoritative_world_program() {
        use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};

        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let guest = runner.instantiate(7).unwrap();
        let actor = WorldHandle::spawn_with_program(
            WorldCore::new("counter", WorldLimits::default()).unwrap(),
            Box::new(guest),
        );
        let (_, capability) = actor.issue("Ada", WorldScopes::GUEST).await.unwrap();

        assert!(
            actor
                .view(capability.clone())
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=0"))
        );
        actor
            .input(capability.clone(), b"inc".to_vec())
            .await
            .unwrap();
        assert!(
            actor
                .view(capability.clone())
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=1"))
        );
        actor
            .chat(capability.clone(), "chat does not mutate the game")
            .await
            .unwrap();
        assert!(
            actor
                .view(capability)
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=1"))
        );
    }

    #[test]
    fn checked_in_roc_counter_publishes_records() {
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut world = runner.instantiate(7).unwrap();
        assert_eq!(world.records().unwrap().unwrap(), br#"{"count":0}"#);
        world.update(1, b"inc").unwrap();
        world.update(1, b"inc").unwrap();
        assert_eq!(world.records().unwrap().unwrap(), br#"{"count":2}"#);
        // A view between records calls must not disturb either output.
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("count=2")
        );
        assert_eq!(world.records().unwrap().unwrap(), br#"{"count":2}"#);
    }

    // Exact wire records for the first round of a duo match (Game.roc).
    const TIC_EMPTY: &str = concat!(
        r#"{"board":"---------","plays":0,"winner":"","x_wins":0,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":0,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":true,"next_mark":"X","accepted":false},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"in_progress","score":0,"#,
        r#""summary":"Round 1 in progress (0 plays); match X 0 - 0 O, draws 0, mode duo"}}"#,
    );
    const TIC_INVALID_RESTORE: &str = concat!(
        r#"{"board":"---------","plays":0,"winner":"","x_wins":0,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":0,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":false,"next_mark":"X","accepted":false},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"in_progress","score":0,"#,
        r#""summary":"Round 1 in progress (0 plays); match X 0 - 0 O, draws 0, mode duo"}}"#,
    );
    const TIC_OPENING: &str = concat!(
        r#"{"board":"X--------","plays":1,"winner":"","x_wins":0,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":0,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":true,"next_mark":"O","accepted":true},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"in_progress","score":0,"#,
        r#""summary":"Round 1 in progress (1 plays); match X 0 - 0 O, draws 0, mode duo"}}"#,
    );
    const TIC_OPENING_AFTER_IGNORED_TURN: &str = concat!(
        r#"{"board":"X--------","plays":1,"winner":"","x_wins":0,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":0,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":true,"next_mark":"O","accepted":false},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"in_progress","score":0,"#,
        r#""summary":"Round 1 in progress (1 plays); match X 0 - 0 O, draws 0, mode duo"}}"#,
    );
    const TIC_WON: &str = concat!(
        r#"{"board":"XXXOO----","plays":5,"winner":"X","x_wins":1,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":100,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":true,"next_mark":"O","accepted":true},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"X","score":1,"#,
        r#""summary":"X takes round 1; match X 1 - 0 O, draws 0"}}"#,
    );
    const TIC_WON_AFTER_IGNORED_TURN: &str = concat!(
        r#"{"board":"XXXOO----","plays":5,"winner":"X","x_wins":1,"o_wins":0,"draws":0,"#,
        r#""round":1,"mode":"duo","champion":"","points_x":100,"points_o":0,"#,
        r#""penalty_x":0,"penalty_o":0,"series_x":0,"series_o":0,"grade_x":"-","grade_o":"-","#,
        r#""level":1,"hint_cell":9,"danger":0,"signed_turn":{"version":1,"snapshot_valid":true,"next_mark":"O","accepted":false},"app_result":{"app_id":"tic-tac-toe","#,
        r#""result_kind":"match","players":["X","O"],"outcome":"X","score":1,"#,
        r#""summary":"X takes round 1; match X 1 - 0 O, draws 0"}}"#,
    );

    #[test]
    fn checked_in_tic_tac_toe_plays_a_full_game() {
        let wasm = include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut world = runner.instantiate(7).unwrap();
        let records = |world: &mut WorldInstance| {
            String::from_utf8(world.records().unwrap().unwrap()).unwrap()
        };
        assert_eq!(records(&mut world), TIC_EMPTY);

        // X plays 0, O plays 3, X 1, O 4, X 2 — top row for X.
        for (participant, cell) in [(1u64, "0"), (2, "3"), (1, "1"), (2, "4"), (1, "2")] {
            world.update(participant, cell.as_bytes()).unwrap();
        }
        assert_eq!(records(&mut world), TIC_WON);
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("winner=X")
        );

        // Once the game is won, further moves change nothing.
        world.update(2, b"5").unwrap();
        assert_eq!(records(&mut world), TIC_WON_AFTER_IGNORED_TURN);

        // Occupied cells, off-board cells, and non-digits are all ignored.
        let mut world = runner.instantiate(7).unwrap();
        world.update(1, b"0").unwrap();
        world.update(2, b"0").unwrap();
        world.update(2, b"9").unwrap();
        world.update(2, b"banana").unwrap();
        assert_eq!(records(&mut world), TIC_OPENING_AFTER_IGNORED_TURN);
    }

    #[test]
    fn checked_in_apps_snapshot_and_restore_faithfully() {
        // Counter: the model is its count.
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        for _ in 0..3 {
            live.update(1, b"inc").unwrap();
        }
        assert_eq!(live.snapshot().unwrap().unwrap(), b"3");
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(b"3").unwrap();
        assert!(
            String::from_utf8(restored.view().unwrap())
                .unwrap()
                .contains("count=3")
        );
        restored.update(1, b"inc").unwrap();
        assert!(
            String::from_utf8(restored.view().unwrap())
                .unwrap()
                .contains("count=4")
        );
        // The trait-level snapshot is the verified one the actor journals.
        assert_eq!(live.snapshot_via_trait(), Some("3".to_owned()));
        // Garbage restores to a defined state instead of trapping.
        let mut garbage = runner.instantiate(7).unwrap();
        garbage.restore(b"not a number").unwrap();
        assert!(
            String::from_utf8(garbage.view().unwrap())
                .unwrap()
                .contains("count=0")
        );

        // Tic-tac-toe: the T2 snapshot carries the board and match score.
        let wasm = include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        for (participant, cell) in [(1u64, "0"), (2, "3"), (1, "1"), (2, "4"), (1, "2")] {
            live.update(participant, cell.as_bytes()).unwrap();
        }
        let snapshot = live.snapshot().unwrap().unwrap();
        assert_eq!(snapshot, b"T2XXXOO----1001XD");
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        let without_signed_turn = |records: Vec<u8>| {
            let mut records: serde_json::Value = serde_json::from_slice(&records).unwrap();
            records.as_object_mut().unwrap().remove("signed_turn");
            records
        };
        let live_records = live.records().unwrap().unwrap();
        let restored_records = restored.records().unwrap().unwrap();
        assert_eq!(
            without_signed_turn(restored_records.clone()),
            without_signed_turn(live_records.clone()),
            "restoring preserves the snapshot-backed match records"
        );
        let live_receipt: serde_json::Value = serde_json::from_slice(&live_records).unwrap();
        let restored_receipt: serde_json::Value = serde_json::from_slice(&restored_records).unwrap();
        assert_eq!(live_receipt["signed_turn"]["accepted"], true);
        assert_eq!(restored_receipt["signed_turn"]["accepted"], false);
        restored.update(2, b"5").unwrap();
        assert_eq!(
            restored.records().unwrap().unwrap(),
            TIC_WON_AFTER_IGNORED_TURN.as_bytes(),
            "the restored game is still won"
        );
        assert_eq!(
            live.snapshot_via_trait().as_deref(),
            Some("T2XXXOO----1001XD")
        );

        // A pre-match board must migrate to the same single-win duo state.
        let mut legacy = runner.instantiate(7).unwrap();
        legacy.restore(b"XXXOO----").unwrap();
        let legacy_records = legacy.records().unwrap().unwrap();
        assert_eq!(
            without_signed_turn(legacy_records.clone()),
            without_signed_turn(live_records)
        );
        let legacy_receipt: serde_json::Value = serde_json::from_slice(&legacy_records).unwrap();
        assert_eq!(legacy_receipt["signed_turn"]["accepted"], false);
        assert_eq!(legacy.snapshot().unwrap().unwrap(), snapshot);
        let mut bad = runner.instantiate(7).unwrap();
        bad.restore(b"short").unwrap();
        assert_eq!(
            bad.records().unwrap().unwrap(),
            TIC_INVALID_RESTORE.as_bytes()
        );
    }

    #[test]
    fn checked_in_roc_screen_renders_structured_surface() {
        let wasm = include_bytes!("../../../examples/roc-screen/roc-screen.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        live.update(1, b"+").unwrap();
        live.update(1, b"+").unwrap();
        let view_bytes = live.view().unwrap();
        let view_str = String::from_utf8(view_bytes).unwrap();
        let surface = crate::world_presentation::parse_surface(&view_str).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) = surface else {
            panic!("expected structured Screen surface, got {view_str}");
        };
        assert_eq!((screen.width, screen.height), (20, 3));
        let rows: Vec<String> = screen
            .cells
            .chunks(usize::from(screen.width))
            .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
            .collect();
        assert!(rows[0].starts_with("+-counter"));
        assert!(rows[1].starts_with("| count=2"));
        assert_eq!(rows[2], format!("+{}+", "-".repeat(18)));
    }

    #[test]
    fn checked_in_grid_example_uses_bounded_get_set() {
        let wasm = include_bytes!("../../../examples/roc-grid/roc-grid.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        let render = |world: &mut WorldInstance| -> String {
            let view = String::from_utf8(world.view().unwrap()).unwrap();
            let Some(crate::world_presentation::WorldSurface::Screen(screen)) =
                crate::world_presentation::parse_surface(&view).unwrap()
            else {
                panic!("the grid example must return a structured screen: {view}");
            };
            screen
                .cells
                .chunks(usize::from(screen.width))
                .map(|row| {
                    row.iter()
                        .map(|cell| cell.symbol.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<String>>()
                .join("\n")
        };
        let text = render(&mut live);
        assert!(text.contains("cells=12 at11=46 out=63"), "{text}");
        live.update(1, b"set").unwrap();
        let text = render(&mut live);
        assert!(text.contains("cells=11 at11=65 out=63"), "{text}");
        // The snapshot is the grid's bytes, and restore rebuilds it.
        let snapshot = live.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        let text = render(&mut restored);
        assert!(text.contains("cells=11 at11=65 out=63"), "{text}");
    }

    #[test]
    fn checked_in_mind_map_replays_same_label_distinct_nodes() {
        // Oracle: mind-map/same-label-distinct-nodes in app-vectors.json
        // (revision b9d8177). Inputs carry the event tag stripped; the after
        // states below are literal copies of the vector projections.
        let wasm = include_bytes!("../../../examples/roc-mind-map/mind-map.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        let records = |world: &mut WorldInstance| -> serde_json::Value {
            serde_json::from_slice(&world.records().unwrap().unwrap()).unwrap()
        };
        let nodes = |u_name: &str, u_parent: &str| -> serde_json::Value {
            serde_json::json!([
                {"id": "P", "name": "North", "parent": "R", "position": [0, 1]},
                {"id": "Q", "name": "South", "parent": "R", "position": [2, 1]},
                {"id": "R", "name": "World", "parent": null, "position": [1, 0]},
                {"id": "U", "name": u_name, "parent": u_parent, "position": [0, 2]},
                {"id": "V", "name": "Archive", "parent": "Q", "position": [2, 2]}
            ])
        };
        // (input, expected outcome, expected after-state)
        let steps = [
            (
                r#"{"kind":"AddCrossLink","source":"U","target":"V"}"#,
                "linked",
                serde_json::json!({
                    "root": "R",
                    "nodes": nodes("Archive", "P"),
                    "cross_links": [{"from": "U", "to": "V"}]
                }),
            ),
            (
                r#"{"kind":"Reparent","id":"U","new_parent":"Q"}"#,
                "moved",
                serde_json::json!({
                    "root": "R",
                    "nodes": nodes("Archive", "Q"),
                    "cross_links": [{"from": "U", "to": "V"}]
                }),
            ),
            (
                r#"{"kind":"Rename","id":"U","name":"Inbox"}"#,
                "renamed",
                serde_json::json!({
                    "root": "R",
                    "nodes": nodes("Inbox", "Q"),
                    "cross_links": [{"from": "U", "to": "V"}]
                }),
            ),
            (
                r#"{"kind":"Reparent","id":"Q","new_parent":"U"}"#,
                "refused-cycle",
                serde_json::json!({
                    "root": "R",
                    "nodes": nodes("Inbox", "Q"),
                    "cross_links": [{"from": "U", "to": "V"}]
                }),
            ),
        ];
        assert_eq!(records(&mut live)["nodes"], nodes("Archive", "P"));
        for (input, outcome, after) in steps {
            live.update(1, input.as_bytes()).unwrap();
            let doc = records(&mut live);
            assert_eq!(doc["outcome"], outcome, "{input}");
            assert_eq!(doc["root"], after["root"], "{input}");
            assert_eq!(doc["nodes"], after["nodes"], "{input}");
            assert_eq!(doc["cross_links"], after["cross_links"], "{input}");
        }
        let snapshot = live.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        assert_eq!(records(&mut restored), records(&mut live));
    }

    #[test]
    fn checked_in_burrow_replays_detour_to_exit() {
        // Oracle: burrow/detour-to-exit in app-vectors.json (revision
        // b9d8177). Inputs are the vector's own, event tags included: the
        // tag is host journal deduplication metadata and the guest does not
        // read it. The after states are literal copies of the vector
        // projections; the outcome is asserted beside them.
        let wasm = include_bytes!("../../../examples/roc-burrow/burrow.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        let records = |world: &mut WorldInstance| -> serde_json::Value {
            serde_json::from_slice(&world.records().unwrap().unwrap()).unwrap()
        };
        let expected = |after: serde_json::Value, outcome: &str| -> serde_json::Value {
            let mut doc = after;
            doc["outcome"] = serde_json::json!(outcome);
            doc
        };
        let view_rows = |world: &mut WorldInstance| -> Vec<String> {
            let view = String::from_utf8(world.view().unwrap()).unwrap();
            let Some(crate::world_presentation::WorldSurface::Screen(screen)) =
                crate::world_presentation::parse_surface(&view).unwrap()
            else {
                panic!("the burrow view must be a structured screen: {view}");
            };
            screen
                .cells
                .chunks(usize::from(screen.width))
                .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
                .collect()
        };
        assert_eq!(
            records(&mut live),
            expected(
                serde_json::json!({
                    "digger": [0, 1],
                    "soil": [[1, 1], [2, 1], [2, 2]],
                    "cleared_count": 0,
                    "phase": "digging"
                }),
                ""
            )
        );
        // The semantic text grid: digger west, two soil cells and the rock
        // on the middle row; the third soil and the exit on the bottom row.
        let rows = view_rows(&mut live);
        assert!(rows.iter().any(|row| row.contains("A s s #")), "{rows:?}");
        assert!(rows.iter().any(|row| row.contains(". . s X")), "{rows:?}");
        assert!(
            rows.iter()
                .any(|row| row.contains("soil left=3 cleared=0/3")),
            "{rows:?}"
        );
        // (input, expected outcome, expected after-state)
        let steps = [
            (
                r#"{"kind":"Dig","direction":"E","event":"d1"}"#,
                "cleared",
                serde_json::json!({
                    "digger": [1, 1],
                    "soil": [[2, 1], [2, 2]],
                    "cleared_count": 1,
                    "phase": "digging"
                }),
            ),
            (
                r#"{"kind":"Dig","direction":"E","event":"d2"}"#,
                "cleared",
                serde_json::json!({
                    "digger": [2, 1],
                    "soil": [[2, 2]],
                    "cleared_count": 2,
                    "phase": "digging"
                }),
            ),
            (
                r#"{"kind":"Dig","direction":"E","event":"d3"}"#,
                "blocked-rock",
                serde_json::json!({
                    "digger": [2, 1],
                    "soil": [[2, 2]],
                    "cleared_count": 2,
                    "phase": "digging"
                }),
            ),
            (
                r#"{"kind":"Dig","direction":"S","event":"d4"}"#,
                "cleared",
                serde_json::json!({
                    "digger": [2, 2],
                    "soil": [],
                    "cleared_count": 3,
                    "phase": "digging"
                }),
            ),
            (
                r#"{"kind":"Walk","direction":"E","event":"w1"}"#,
                "escaped",
                serde_json::json!({
                    "digger": [3, 2],
                    "soil": [],
                    "cleared_count": 3,
                    "phase": "escaped"
                }),
            ),
        ];
        for (input, outcome, after) in steps {
            live.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut live), expected(after, outcome), "{input}");
        }
        // Escaped: the digger stands on the exit cell, no soil remains,
        // and a further dig is refused with the state final.
        let rows = view_rows(&mut live);
        assert!(rows.iter().any(|row| row.contains(". . . A")), "{rows:?}");
        assert!(
            rows.iter()
                .any(|row| row.contains("soil left=0 cleared=3/3")),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("phase=escaped last=escaped")),
            "{rows:?}"
        );
        live.update(1, br#"{"kind":"Dig","direction":"W","event":"d5"}"#)
            .unwrap();
        assert_eq!(
            records(&mut live),
            expected(
                serde_json::json!({
                    "digger": [3, 2],
                    "soil": [],
                    "cleared_count": 3,
                    "phase": "escaped"
                }),
                "refused"
            )
        );
    }

    #[test]
    fn checked_in_burrow_snapshot_restore_and_scope_distinctions() {
        // The snapshot/restore half of the #13603 acceptance, plus the
        // scope distinctions: host events never drive the guest, the
        // view's presentation text is not domain state, and refusals the
        // vector does not exercise still change nothing.
        let wasm = include_bytes!("../../../examples/roc-burrow/burrow.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let records = |world: &mut WorldInstance| -> serde_json::Value {
            serde_json::from_slice(&world.records().unwrap().unwrap()).unwrap()
        };
        let initial = serde_json::json!({
            "digger": [0, 1],
            "soil": [[1, 1], [2, 1], [2, 2]],
            "cleared_count": 0,
            "phase": "digging",
            "outcome": ""
        });

        // Restore a snapshot into a new instance and compare the next
        // accepted operations through the regular host.
        let mut live = runner.instantiate(7).unwrap();
        live.update(1, br#"{"kind":"Dig","direction":"E","event":"d1"}"#)
            .unwrap();
        live.update(1, br#"{"kind":"Dig","direction":"E","event":"d2"}"#)
            .unwrap();
        let snapshot = live.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        assert_eq!(records(&mut restored), records(&mut live));
        assert_eq!(restored.view().unwrap(), live.view().unwrap());
        assert_eq!(restored.snapshot().unwrap().unwrap(), snapshot);
        for input in [
            r#"{"kind":"Dig","direction":"E","event":"d3"}"#,
            r#"{"kind":"Dig","direction":"S","event":"d4"}"#,
            r#"{"kind":"Walk","direction":"E","event":"w1"}"#,
        ] {
            live.update(1, input.as_bytes()).unwrap();
            restored.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut restored), records(&mut live), "{input}");
        }
        assert_eq!(
            records(&mut restored)["phase"],
            serde_json::json!("escaped")
        );

        // A host (participant 0) delivery is not a player command.
        let mut host_driven = runner.instantiate(7).unwrap();
        host_driven
            .update(0, br#"{"kind":"Dig","direction":"E","event":"d1"}"#)
            .unwrap();
        assert_eq!(records(&mut host_driven), initial);

        // Records carry exactly the five domain keys: no grid glyphs, no
        // status lines, no level constants.
        let doc = records(&mut host_driven);
        let mut keys: Vec<&str> = doc
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["cleared_count", "digger", "outcome", "phase", "soil"]
        );
        let text = doc.to_string();
        assert!(!text.contains("soil left"), "{text}");
        assert!(!text.contains("rock"), "{text}");

        // Walking into uncleared soil and digging off the board edge are
        // refusals that change nothing but the last outcome.
        let mut refused = runner.instantiate(7).unwrap();
        refused
            .update(1, br#"{"kind":"Walk","direction":"E","event":"w0"}"#)
            .unwrap();
        let mut after = initial.clone();
        after["outcome"] = serde_json::json!("blocked-soil");
        assert_eq!(records(&mut refused), after);
        refused
            .update(1, br#"{"kind":"Dig","direction":"W","event":"d0"}"#)
            .unwrap();
        after["outcome"] = serde_json::json!("blocked-edge");
        assert_eq!(records(&mut refused), after);
    }

    #[test]
    #[ignore = "needs ORBIT_WASM=FILE, the built examples/rust-orbit module"]
    fn built_orbit_arcade_replays_edge_descent() {
        // Oracle: orbit-arcade/edge-descent in app-vectors.json (revision
        // b9d8177), played by the regular host. The guest is built from
        // source, so this test reads the module named by ORBIT_WASM. The
        // after-states are literal copies of the vector projections; the
        // outcome is asserted beside them.
        let Some(path) = std::env::var_os("ORBIT_WASM") else {
            panic!("set ORBIT_WASM to the built rust_orbit.wasm");
        };
        let wasm = std::fs::read(path).unwrap();
        let runner = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        let records = |world: &mut WorldInstance| -> serde_json::Value {
            serde_json::from_slice(&world.records().unwrap().unwrap()).unwrap()
        };
        let expected = |after: &serde_json::Value, outcome: &str| -> serde_json::Value {
            let mut doc = after.clone();
            doc["outcome"] = serde_json::json!(outcome);
            doc
        };
        let queued = serde_json::json!({
            "tick": 3, "cannon": [2, 3], "targets": [{"id": "T", "at": [3, 0]}],
            "formation_direction": "E", "shots": [],
            "pending": [{"id": "q4", "for_tick": 4, "steer": 1, "fire": true}],
            "score": 0, "phase": "active"
        });
        let after_t4 = serde_json::json!({
            "tick": 4, "cannon": [3, 3], "targets": [{"id": "T", "at": [3, 1]}],
            "formation_direction": "W", "shots": [{"id": "q4", "at": [3, 2]}],
            "pending": [], "score": 0, "phase": "active"
        });
        let after_t5 = serde_json::json!({
            "tick": 5, "cannon": [3, 3], "targets": [], "formation_direction": "W",
            "shots": [], "pending": [], "score": 10, "phase": "wave-clear"
        });
        let steps = [
            (
                r#"{"kind":"QueueControls","id":"q4","for_tick":4,"steer":1,"fire":true}"#,
                "queued",
                &queued,
            ),
            (
                r#"{"kind":"Redeliver","ref":"q4"}"#,
                "already-folded",
                &queued,
            ),
            (
                r#"{"kind":"Tick","number":4,"event":"t4"}"#,
                "steer-fire-and-descend",
                &after_t4,
            ),
            (
                r#"{"kind":"RenderFrames","count":120}"#,
                "presentation-only",
                &after_t4,
            ),
            (
                r#"{"kind":"Tick","number":5,"event":"t5"}"#,
                "hit-T-and-clear",
                &after_t5,
            ),
        ];
        let mut live = runner.instantiate(7).unwrap();
        assert_eq!(
            records(&mut live),
            serde_json::json!({
                "tick": 3, "cannon": [2, 3], "targets": [{"id": "T", "at": [3, 0]}],
                "formation_direction": "E", "shots": [], "pending": [],
                "score": 0, "phase": "active", "outcome": ""
            })
        );
        for (input, outcome, after) in steps {
            live.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut live), expected(after, outcome), "{input}");
        }

        // Restore a mid-wave snapshot into a new instance and compare the
        // next accepted operation through the regular host.
        let mut first = runner.instantiate(7).unwrap();
        for input in [steps[0].0, steps[2].0] {
            first.update(1, input.as_bytes()).unwrap();
        }
        let snapshot = first.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        assert_eq!(records(&mut restored), records(&mut first));
        assert_eq!(restored.view().unwrap(), first.view().unwrap());
        assert_eq!(restored.snapshot().unwrap().unwrap(), snapshot);
        for input in [steps[1].0, steps[4].0] {
            first.update(1, input.as_bytes()).unwrap();
            restored.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut restored), records(&mut first), "{input}");
        }
        assert_eq!(
            records(&mut restored),
            expected(&after_t5, "hit-T-and-clear")
        );

        // Scope: views never tick, host deliveries never drive the wave, the
        // records hold only domain keys, and the snapshot alone carries the
        // folded-id deduplication memory.
        let settled = records(&mut live);
        for _ in 0..120 {
            live.view().unwrap();
        }
        live.update(0, br#"{"kind":"Tick","number":6}"#).unwrap();
        assert_eq!(records(&mut live), settled);
        let mut keys: Vec<String> = settled.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "cannon",
                "formation_direction",
                "outcome",
                "pending",
                "phase",
                "score",
                "shots",
                "targets",
                "tick"
            ]
        );
        let memory: serde_json::Value =
            serde_json::from_slice(&live.snapshot().unwrap().unwrap()).unwrap();
        assert_eq!(memory["folded"], serde_json::json!(["q4"]));
    }

    #[test]
    #[ignore = "needs COLONY_WASM=FILE, the built examples/rust-colony module"]
    fn built_colony_replays_two_deliveries() {
        // Oracle: colony/two-deliveries in app-vectors.json (revision
        // b9d8177), played by the regular host. The guest is built from
        // source, so this test reads the module named by COLONY_WASM. The
        // after-states are literal copies of the vector projections; the
        // outcome is asserted beside them.
        let Some(path) = std::env::var_os("COLONY_WASM") else {
            panic!("set COLONY_WASM to the built rust_colony.wasm");
        };
        let wasm = std::fs::read(path).unwrap();
        let runner = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        let records = |world: &mut WorldInstance| -> serde_json::Value {
            serde_json::from_slice(&world.records().unwrap().unwrap()).unwrap()
        };
        let steps = [
            (
                r#"{"kind":"Mine","direction":"E","event":"m1"}"#,
                "extracted",
                serde_json::json!({"worker": [1, 1], "ore_cells": [[1, 0]], "pack_ore": 1, "stored_ore": 0, "phase": "working"}),
            ),
            (
                r#"{"kind":"Mine","direction":"N","event":"m2"}"#,
                "pack-full",
                serde_json::json!({"worker": [1, 1], "ore_cells": [[1, 0]], "pack_ore": 1, "stored_ore": 0, "phase": "working"}),
            ),
            (
                r#"{"kind":"Walk","direction":"W","event":"w1"}"#,
                "moved",
                serde_json::json!({"worker": [0, 1], "ore_cells": [[1, 0]], "pack_ore": 1, "stored_ore": 0, "phase": "working"}),
            ),
            (
                r#"{"kind":"Deposit","event":"d1"}"#,
                "stored",
                serde_json::json!({"worker": [0, 1], "ore_cells": [[1, 0]], "pack_ore": 0, "stored_ore": 1, "phase": "working"}),
            ),
            (
                r#"{"kind":"Walk","direction":"E","event":"w2"}"#,
                "moved",
                serde_json::json!({"worker": [1, 1], "ore_cells": [[1, 0]], "pack_ore": 0, "stored_ore": 1, "phase": "working"}),
            ),
            (
                r#"{"kind":"Mine","direction":"N","event":"m3"}"#,
                "extracted",
                serde_json::json!({"worker": [1, 1], "ore_cells": [], "pack_ore": 1, "stored_ore": 1, "phase": "working"}),
            ),
            (
                r#"{"kind":"Walk","direction":"W","event":"w3"}"#,
                "moved",
                serde_json::json!({"worker": [0, 1], "ore_cells": [], "pack_ore": 1, "stored_ore": 1, "phase": "working"}),
            ),
            (
                r#"{"kind":"Deposit","event":"d2"}"#,
                "supply-goal-met",
                serde_json::json!({"worker": [0, 1], "ore_cells": [], "pack_ore": 0, "stored_ore": 2, "phase": "supplied"}),
            ),
        ];
        let expected = |after: &serde_json::Value, outcome: &str| -> serde_json::Value {
            let mut doc = after.clone();
            doc["outcome"] = serde_json::json!(outcome);
            doc
        };
        let mut live = runner.instantiate(7).unwrap();
        assert_eq!(
            records(&mut live),
            serde_json::json!({
                "worker": [1, 1], "ore_cells": [[1, 0], [2, 1]], "pack_ore": 0,
                "stored_ore": 0, "phase": "working", "outcome": ""
            })
        );
        for (input, outcome, after) in &steps {
            live.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut live), expected(after, outcome), "{input}");
        }

        // Restore a mid-run snapshot (after the first deposit) into a new
        // instance and compare the next accepted operation through the
        // regular host.
        let mut first = runner.instantiate(7).unwrap();
        for (input, _, _) in &steps[..4] {
            first.update(1, input.as_bytes()).unwrap();
        }
        let snapshot = first.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        assert_eq!(records(&mut restored), records(&mut first));
        assert_eq!(restored.view().unwrap(), first.view().unwrap());
        assert_eq!(restored.snapshot().unwrap().unwrap(), snapshot);
        for (input, _, _) in &steps[4..] {
            first.update(1, input.as_bytes()).unwrap();
            restored.update(1, input.as_bytes()).unwrap();
            assert_eq!(records(&mut restored), records(&mut first), "{input}");
        }
        assert_eq!(
            records(&mut restored),
            expected(&steps[7].2, "supply-goal-met")
        );

        // Scope: views never change the domain, host deliveries never drive
        // the colony, a replayed event folds once, the records hold only
        // domain keys, and the snapshot alone carries the folded event ids.
        let settled = records(&mut live);
        for _ in 0..120 {
            live.view().unwrap();
        }
        live.update(0, steps[0].0.as_bytes()).unwrap();
        assert_eq!(records(&mut live), settled);
        live.update(1, steps[7].0.as_bytes()).unwrap();
        assert_eq!(records(&mut live), expected(&steps[7].2, "already-folded"));
        let mut keys: Vec<String> = settled.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "ore_cells",
                "outcome",
                "pack_ore",
                "phase",
                "stored_ore",
                "worker"
            ]
        );
        let memory: serde_json::Value =
            serde_json::from_slice(&live.snapshot().unwrap().unwrap()).unwrap();
        assert_eq!(
            memory["folded"],
            serde_json::json!(["m1", "m2", "w1", "d1", "w2", "m3", "w3", "d2"])
        );
    }

    #[test]
    fn checked_in_chat_example_sends_and_reads_history() {
        use crate::world::{WorldEvent, WorldEventKind};

        let wasm = include_bytes!("../../../examples/roc-chat/roc-chat.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut chat = runner.instantiate(7).unwrap();
        fn wants_of(chat: &mut WorldInstance) -> String {
            crate::world::WorldProgram::wants(chat).unwrap().unwrap()
        }
        fn send(chat: &mut WorldInstance, ev: &[u8]) {
            crate::world::WorldProgram::update(
                chat,
                &WorldEvent {
                    sequence: 0,
                    participant_id: 1,
                    kind: WorldEventKind::Input(ev.to_vec()),
                },
            )
            .unwrap();
        }
        fn host(chat: &mut WorldInstance, event: serde_json::Value) {
            crate::world::WorldProgram::update(
                chat,
                &WorldEvent {
                    sequence: 0,
                    participant_id: 0,
                    kind: WorldEventKind::System {
                        event: event.to_string(),
                    },
                },
            )
            .unwrap();
        }
        fn view(chat: &mut WorldInstance) -> String {
            String::from_utf8(chat.view().unwrap()).unwrap()
        }

        assert_eq!(view(&mut chat), "chat seen=0 last= input=");
        // Type "hi", then enter: a chat.say request goes out as r0.
        send(&mut chat, b"h");
        send(&mut chat, b"i");
        let typing = view(&mut chat);
        assert!(typing.contains("input=hi"), "{typing}");
        send(&mut chat, b"\r");
        let document = wants_of(&mut chat);
        assert!(
            document.contains("chat.say") && document.contains("hi") && document.contains("\"r0\""),
            "{document}"
        );
        // The say is answered and retired; `hist` asks for history as r1.
        host(
            &mut chat,
            serde_json::json!({"cap":"result","id":"r0","ok":true,"value":{"sequence":1}}),
        );
        assert!(!wants_of(&mut chat).contains("chat.say"));
        send(&mut chat, b"hist");
        send(&mut chat, b"\r");
        let document = wants_of(&mut chat);
        assert!(
            document.contains("chat.history") && document.contains("\"r1\""),
            "{document}"
        );
        // The history answer names the newest line; the view reports it.
        host(
            &mut chat,
            serde_json::json!({
                "cap": "result",
                "id": "r1",
                "ok": true,
                "value": {"lines": [{"sequence": 1, "participant": 1, "text": "hi"}]},
            }),
        );
        assert_eq!(view(&mut chat), "chat seen=1 last=hi input=");
        // The snapshot keeps the seen count and the counter.
        let snapshot = chat.snapshot().unwrap().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(&snapshot).unwrap();
        assert_eq!(view(&mut restored), "chat seen=1 last=hi input=");
    }

    #[test]
    fn checked_in_roc_screen_reflows_for_a_wider_viewport() {
        let wasm = include_bytes!("../../../examples/roc-screen/roc-screen.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        let width_of = |bytes: Vec<u8>| -> u16 {
            let text = String::from_utf8(bytes).unwrap();
            let Some(crate::world_presentation::WorldSurface::Screen(screen)) =
                crate::world_presentation::parse_surface(&text).unwrap()
            else {
                panic!("roc-screen must return a structured screen: {text}");
            };
            screen.width
        };
        // The fixed view stays 20 wide; the layout path reflows to the viewport.
        assert_eq!(width_of(live.view().unwrap()), 20);
        assert_eq!(width_of(live.layout_at(40, 5).unwrap()), 30);
        assert_eq!(width_of(live.layout_at(24, 5).unwrap()), 20);
        // Reflow never changes the model or its view.
        assert_eq!(width_of(live.view().unwrap()), 20);
    }

    #[test]
    fn bytes_per_frame_baseline_for_checked_in_examples() {
        // F11.9 baseline: the full-screen frame size each of the eight
        // checked-in examples produces at rest (seed 7), at the two reference
        // viewports. These
        // numbers are the baseline Phase 12 delta frames (F12.11) must beat;
        // the committed table lives in
        // doc/2026-10-27T00-00-00Z_baseline_bytes_per_frame.md.
        // Rerun with:
        //   cd pkgs/id && cargo test --lib bytes_per_frame_baseline -- --nocapture
        const EXAMPLES: &[(&str, &[u8])] = &[
            (
                "lounge",
                include_bytes!("../../../examples/lounge/lounge.wasm"),
            ),
            (
                "roc-chat",
                include_bytes!("../../../examples/roc-chat/roc-chat.wasm"),
            ),
            (
                "roc-counter",
                include_bytes!("../../../examples/roc-counter/counter.wasm"),
            ),
            (
                "roc-grid",
                include_bytes!("../../../examples/roc-grid/roc-grid.wasm"),
            ),
            (
                "roc-screen",
                include_bytes!("../../../examples/roc-screen/roc-screen.wasm"),
            ),
            (
                "roc-text-counter",
                include_bytes!("../../../examples/roc-text-counter/text-counter.wasm"),
            ),
            (
                "territory",
                include_bytes!("../../../examples/territory/territory.wasm"),
            ),
            (
                "tic-tac-toe",
                include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm"),
            ),
        ];
        assert_eq!(
            EXAMPLES.len(),
            8,
            "baseline must measure all eight checked-in examples"
        );
        println!("| example | plaza_layout | bytes @ 80x24 | bytes @ 200x60 |");
        for (name, wasm) in EXAMPLES {
            let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
            let mut live = runner.instantiate(7).unwrap();
            let has_layout = live.layout.is_some();
            let small = live.layout_at(80, 24).unwrap();
            let large = live.layout_at(200, 60).unwrap();
            println!(
                "| {name} | {} | {} | {} |",
                if has_layout {
                    "yes"
                } else {
                    "no (view fallback)"
                },
                small.len(),
                large.len()
            );
            if !has_layout {
                // Without `plaza_layout`, layout_at falls back to view():
                // the frame is the same bytes at both viewports.
                assert_eq!(small, large, "{name}: view fallback must not reflow");
                assert_eq!(small, live.view().unwrap(), "{name}: fallback is view()");
            }
        }
    }

    #[test]
    fn checked_in_territory_renders_a_styled_screen_within_the_default_fuel() {
        let wasm = include_bytes!("../../../examples/territory/territory.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        live.update(1, b"l ").unwrap();
        let view = String::from_utf8(live.view().unwrap()).unwrap();
        let surface = crate::world_presentation::parse_surface(&view).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) = surface else {
            panic!("territory must return a structured screen: {view}");
        };
        assert_eq!((screen.width, screen.height), (24, 19));
        assert!(
            screen.cells.iter().any(|cell| cell.fg != 0 && cell.bold),
            "the cursor cell must carry a visible style"
        );
    }

    #[test]
    fn checked_in_territory_plays_persists_and_rejoins() {
        let wasm = include_bytes!("../../../examples/territory/territory.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let joined = |id: u64, name: &str| {
            format!(
                r#"{{"cap":"players","event":"joined","participant":{{"id":{id},"name":"{name}"}}}}"#
            )
        };
        let left = |id: u64, name: &str| {
            format!(
                r#"{{"cap":"players","event":"left","participant":{{"id":{id},"name":"{name}"}}}}"#
            )
        };
        let records = |world: &mut WorldInstance| {
            String::from_utf8(world.records().unwrap().unwrap()).unwrap()
        };
        let grid = |marks: &[(usize, char)]| {
            let mut cells = vec!['.'; 128];
            for &(index, mark) in marks {
                cells[index] = mark;
            }
            cells.into_iter().collect::<String>()
        };

        let mut live = runner.instantiate(7).unwrap();
        assert_eq!(
            live.wants().unwrap().unwrap(),
            br#"{"v":1,"subscribe":["players"],"requests":[]}"#
        );
        let cells = grid(&[(0, 'B'), (1, 'A'), (16, 'B'), (17, 'A')]);
        live.update(0, joined(1, "ann").as_bytes()).unwrap();
        live.update(1, b"l ").unwrap();
        live.update(0, joined(2, "bob").as_bytes()).unwrap();
        live.update(2, b" ").unwrap();
        live.update(2, b"l ").unwrap();
        live.update(2, b"hj ").unwrap();
        live.update(1, b"j ").unwrap();
        assert_eq!(
            records(&mut live),
            format!(
                r#"{{"width":16,"height":8,"cells":"{cells}","seats":[{{"mark":"A","name":"ann","cells":2,"online":true,"x":1,"y":1}},{{"mark":"B","name":"bob","cells":2,"online":true,"x":0,"y":1}}]}}"#
            )
        );

        let view = String::from_utf8(live.view().unwrap()).unwrap();
        let surface = crate::world_presentation::parse_surface(&view).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) = surface else {
            panic!("territory must return a structured screen: {view}");
        };
        let rendered: Vec<String> = screen
            .cells
            .chunks(usize::from(screen.width))
            .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
            .collect();
        let text = rendered.join("\n");
        assert!(text.contains("free=124"), "{text}");
        assert!(
            text.contains("A ann 2 online") && text.contains("B bob 2 online"),
            "{text}"
        );
        assert!(!view.contains('\u{1b}'), "{view}");

        let snapshot = String::from_utf8(live.snapshot().unwrap().unwrap()).unwrap();
        assert_eq!(snapshot, format!("{cells}\nann\nbob"));

        live.update(0, left(1, "ann").as_bytes()).unwrap();
        assert!(
            records(&mut live)
                .contains(r#"{"mark":"A","name":"ann","cells":2,"online":false,"x":0,"y":0}"#)
        );

        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(snapshot.as_bytes()).unwrap();
        assert_eq!(
            records(&mut restored),
            format!(
                r#"{{"width":16,"height":8,"cells":"{cells}","seats":[{{"mark":"A","name":"ann","cells":2,"online":false,"x":0,"y":0}},{{"mark":"B","name":"bob","cells":2,"online":false,"x":0,"y":0}}]}}"#
            )
        );
        restored.update(0, joined(3, "bob").as_bytes()).unwrap();
        restored.update(3, b"jj ").unwrap();
        let cells = grid(&[(0, 'B'), (1, 'A'), (16, 'B'), (17, 'A'), (32, 'B')]);
        assert_eq!(
            records(&mut restored),
            format!(
                r#"{{"width":16,"height":8,"cells":"{cells}","seats":[{{"mark":"A","name":"ann","cells":2,"online":false,"x":0,"y":0}},{{"mark":"B","name":"bob","cells":3,"online":true,"x":0,"y":2}}]}}"#
            )
        );
        assert_eq!(
            String::from_utf8(restored.snapshot().unwrap().unwrap()).unwrap(),
            format!("{cells}\nann\nbob")
        );

        let mut fresh = runner.instantiate(7).unwrap();
        fresh.update(9, b"l ").unwrap();
        assert!(
            records(&mut fresh)
                .contains(r#"{"mark":"A","name":"p9","cells":1,"online":true,"x":1,"y":0}"#)
        );
    }

    #[test]
    fn wasm_actor_call_order_records_update_records_view() {
        use crate::world::{WorldEvent, WorldEventKind};
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut program = runner.instantiate(7).unwrap();
        let view =
            |program: &mut WorldInstance| String::from_utf8(program.view().unwrap()).unwrap();
        let _ = crate::world::WorldProgram::records(&mut program).unwrap();
        crate::world::WorldProgram::update(
            &mut program,
            &WorldEvent {
                sequence: 1,
                participant_id: 1,
                kind: WorldEventKind::Input(b"inc".to_vec()),
            },
        )
        .unwrap();
        let _ = crate::world::WorldProgram::records(&mut program).unwrap();
        assert!(
            view(&mut program).contains("count=1"),
            "wasm handles the actor order"
        );
    }

    #[test]
    fn the_lounge_uses_the_capability_protocol() {
        use crate::world::{WorldEvent, WorldEventKind};

        let wasm = include_bytes!("../../../examples/lounge/lounge.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut lounge = runner.instantiate(7).unwrap();
        fn wants_of(lounge: &mut WorldInstance) -> String {
            crate::world::WorldProgram::wants(lounge)
                .unwrap()
                .context("the lounge exports wants")
                .unwrap()
        }
        // At rest: two subscriptions, nothing pending.
        let document = wants_of(&mut lounge);
        assert!(document.contains("\"players\""), "{document}");
        assert!(document.contains("time.tick:5000"), "{document}");
        assert!(document.contains("\"requests\":[]"), "{document}");

        // An arrival (host event, participant 0) becomes a greeting request.
        let joined = serde_json::json!({
            "cap": "players",
            "event": "joined",
            "participant": {"id": 1, "name": "ann <script>"},
        });
        crate::world::WorldProgram::update(
            &mut lounge,
            &WorldEvent {
                sequence: 0,
                participant_id: 0,
                kind: WorldEventKind::System {
                    event: joined.to_string(),
                },
            },
        )
        .unwrap();
        let document = wants_of(&mut lounge);
        assert!(document.contains("chat.say"), "{document}");
        assert!(
            document.contains("Welcome, ann script!") && !document.contains('<'),
            "the name is sanitized into the JSON: {document}"
        );

        // The world has not granted chat.say: the refusal is data the
        // program sees, and the request is retired.
        let denied = serde_json::json!({
            "cap": "result",
            "id": "r0",
            "ok": false,
            "error": "cap_denied",
        });
        crate::world::WorldProgram::update(
            &mut lounge,
            &WorldEvent {
                sequence: 0,
                participant_id: 0,
                kind: WorldEventKind::System {
                    event: denied.to_string(),
                },
            },
        )
        .unwrap();
        assert!(wants_of(&mut lounge).contains("\"requests\":[]"));
        assert_eq!(
            crate::world::WorldProgram::records(&mut lounge)
                .unwrap()
                .unwrap(),
            r#"{"joins":1,"denied":1,"last_now":0}"#
        );

        // A granted request succeeds and retires itself.
        crate::world::WorldProgram::update(
            &mut lounge,
            &WorldEvent {
                sequence: 0,
                participant_id: 0,
                kind: WorldEventKind::System {
                    event: serde_json::json!({
                        "cap": "players",
                        "event": "joined",
                        "participant": {"id": 2, "name": "bob"},
                    })
                    .to_string(),
                },
            },
        )
        .unwrap();
        let granted = serde_json::json!({
            "cap": "result",
            "id": "r1",
            "ok": true,
            "value": {"sequence": 9},
        });
        crate::world::WorldProgram::update(
            &mut lounge,
            &WorldEvent {
                sequence: 0,
                participant_id: 0,
                kind: WorldEventKind::System {
                    event: granted.to_string(),
                },
            },
        )
        .unwrap();
        assert_eq!(
            crate::world::WorldProgram::records(&mut lounge)
                .unwrap()
                .unwrap(),
            r#"{"joins":2,"denied":1,"last_now":0}"#
        );

        // The model survives a snapshot/restore round trip.
        let snapshot = crate::world::WorldProgram::snapshot(&mut lounge)
            .unwrap()
            .unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        restored.restore(snapshot.as_bytes()).unwrap();
        assert_eq!(
            crate::world::WorldProgram::records(&mut restored)
                .unwrap()
                .unwrap(),
            r#"{"joins":2,"denied":1,"last_now":0}"#
        );
    }

    #[test]
    fn modules_without_snapshot_exports_do_not_snapshot() {
        let mut world = compile(ECHO, SandboxLimits::default())
            .unwrap()
            .instantiate(0)
            .unwrap();
        assert_eq!(world.snapshot().unwrap(), None);
        assert_eq!(world.snapshot_via_trait(), None);
        assert!(world.restore(b"x").is_err());
    }

    #[test]
    fn a_snapshot_export_without_restore_is_refused() {
        let half = format!(
            "{} (func (export \"plaza_snapshot\") (param i32) (result i32) (i32.const 0)))",
            ECHO.trim_end().strip_suffix(')').unwrap()
        );
        let error = compile(&half, SandboxLimits::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("plaza_restore"), "{error}");
    }

    #[test]
    fn records_export_is_optional() {
        let mut world = compile(ECHO, SandboxLimits::default())
            .unwrap()
            .instantiate(0)
            .unwrap();
        assert_eq!(world.records().unwrap(), None);
    }

    #[test]
    fn rejects_modules_with_host_imports() {
        let wasm = wat::parse_str(
            r#"(module (import "wasi_snapshot_preview1" "proc_exit" (func (param i32))))"#,
        )
        .unwrap();
        let error = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap_err();
        assert!(error.to_string().contains("imports are not allowed"));
    }

    /// The one cache entry in `dir`, asserting there is exactly one.
    fn only_cache_entry(dir: &Path) -> PathBuf {
        let entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "cwasm"))
            .collect();
        assert_eq!(entries.len(), 1, "{entries:?}");
        entries.into_iter().next().unwrap()
    }

    #[test]
    fn compile_cache_hit_skips_recompile_and_behaves_identically() {
        // Oracle (#15334): a repeated compile of the same bytes under
        // the same config is served by the compilation cache —
        // materially faster, the entry untouched — and the resulting
        // Sandbox behaves exactly like the fresh compile.
        let example = examples()
            .into_iter()
            .find(|example| example.name == "territory")
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let start = std::time::Instant::now();
        let fresh =
            Sandbox::compile_with_cache(example.wasm, SandboxLimits::default(), Some(dir.path()))
                .unwrap();
        let fresh_time = start.elapsed();
        let entry = only_cache_entry(dir.path());
        let entry_bytes = std::fs::read(&entry).unwrap();

        let start = std::time::Instant::now();
        let cached =
            Sandbox::compile_with_cache(example.wasm, SandboxLimits::default(), Some(dir.path()))
                .unwrap();
        let cached_time = start.elapsed();
        println!("compile cache: fresh {fresh_time:?}, cached {cached_time:?} (#15334)");
        assert_eq!(std::fs::read(&entry).unwrap(), entry_bytes);
        assert!(
            cached_time * 2 < fresh_time,
            "cached compile {cached_time:?} not materially cheaper than fresh {fresh_time:?}"
        );

        let mut fresh_world = fresh.instantiate(7).unwrap();
        (example.drive)(&mut fresh_world);
        let mut cached_world = cached.instantiate(7).unwrap();
        (example.drive)(&mut cached_world);
        assert_eq!(cached_world.view().unwrap(), fresh_world.view().unwrap());
    }

    #[test]
    fn compile_cache_corrupt_entry_falls_back_to_fresh_compile() {
        // Oracle (#15334): a cache entry that fails its integrity
        // check is a miss, never an error — the compile succeeds
        // fresh, returns the expected view, and repairs the entry.
        let wasm = echo_showing("first");
        let dir = tempfile::tempdir().unwrap();
        Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir.path())).unwrap();
        let entry = only_cache_entry(dir.path());
        std::fs::write(&entry, b"not a precompiled module").unwrap();
        let mut world =
            Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir.path()))
                .unwrap()
                .instantiate(3)
                .unwrap();
        assert_eq!(world.view().unwrap(), b"first");
        assert_ne!(
            std::fs::read(&entry).unwrap(),
            b"not a precompiled module".as_slice()
        );
    }

    #[test]
    fn compile_cache_rejection_matches_fresh_compile() {
        // Oracle (#15334): ABI validation runs on every call, cache
        // hit or not — a module rejected fresh is rejected with the
        // same error once its precompiled form sits in the cache.
        let wasm = wat::parse_str(
            r#"(module (import "wasi_snapshot_preview1" "proc_exit" (func (param i32))))"#,
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let fresh_error =
            Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir.path()))
                .unwrap_err()
                .to_string();
        let cached_error =
            Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir.path()))
                .unwrap_err()
                .to_string();
        assert!(
            fresh_error.contains("imports are not allowed"),
            "{fresh_error}"
        );
        assert_eq!(cached_error, fresh_error);
    }

    /// `ECHO` with its five view bytes replaced by `view`, so each call
    /// gives a module with distinct code-visible data.
    fn echo_showing(view: &str) -> Vec<u8> {
        assert_eq!(view.len(), 5);
        wat::parse_str(ECHO.replace("\"hello\"", &format!("\"{view}\""))).unwrap()
    }

    #[test]
    fn compile_cache_entry_built_from_other_module_bytes_is_a_miss() {
        // Oracle: an entry that holds another module's precompiled
        // code, even with a valid payload checksum, is never served
        // for these bytes. The compile runs fresh, behaves as these
        // bytes, and the entry is rewritten for them.
        let dir = tempfile::tempdir().unwrap();
        let first = echo_showing("first");
        let second = echo_showing("other");
        let first_entry = dir.path().join(module_cache_key(&first));
        let second_entry = dir.path().join(module_cache_key(&second));
        Sandbox::compile_with_cache(&first, SandboxLimits::default(), Some(dir.path())).unwrap();
        std::fs::copy(&first_entry, &second_entry).unwrap();

        let mut world =
            Sandbox::compile_with_cache(&second, SandboxLimits::default(), Some(dir.path()))
                .unwrap()
                .instantiate(1)
                .unwrap();
        assert_eq!(world.view().unwrap(), b"other");
        assert_ne!(
            std::fs::read(&second_entry).unwrap(),
            std::fs::read(&first_entry).unwrap(),
            "the crossed entry is rewritten for its own module"
        );
    }

    #[test]
    fn compile_cache_concurrent_stores_never_cross_entries() {
        // Oracle: compiles of many different modules racing into one
        // cache directory leave every entry framed for its own module,
        // and a later compile of each through the cache runs that
        // module's code. A staging name shared by the threads of one
        // process used to let two writes swap payloads.
        use sha2::Digest as _;
        let dir = tempfile::tempdir().unwrap();
        let views: Vec<String> = (0..24).map(|n| format!("v{n:04}")).collect();
        std::thread::scope(|scope| {
            for view in &views {
                let dir = dir.path();
                scope.spawn(move || {
                    let wasm = echo_showing(view);
                    for _ in 0..4 {
                        Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir))
                            .unwrap();
                    }
                });
            }
        });
        for view in &views {
            let wasm = echo_showing(view);
            let entry = std::fs::read(dir.path().join(module_cache_key(&wasm))).unwrap();
            assert_eq!(
                &entry[..32],
                sha2::Sha256::digest(&wasm).as_slice(),
                "the entry for {view} was built from its own bytes"
            );
            let mut world =
                Sandbox::compile_with_cache(&wasm, SandboxLimits::default(), Some(dir.path()))
                    .unwrap()
                    .instantiate(0)
                    .unwrap();
            assert_eq!(world.view().unwrap(), view.as_bytes());
        }
    }

    #[test]
    fn rejects_oversized_input_before_guest_execution() {
        let runner = compile(
            ECHO,
            SandboxLimits {
                message_bytes: 4,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        assert!(
            runner
                .instantiate(0)
                .unwrap()
                .view()
                .unwrap_err()
                .to_string()
                .contains("exceeds")
        );
    }

    #[test]
    fn rejects_oversized_module_before_compilation() {
        let wasm = wat::parse_str(ECHO).unwrap();
        let error = Sandbox::compile(
            &wasm,
            SandboxLimits {
                module_bytes: wasm.len() - 1,
                ..SandboxLimits::default()
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("module exceeds"));
    }

    #[test]
    fn rejects_guest_output_outside_memory() {
        let bad = ECHO.replace("(i32.const 32))", "(i32.const 131070))");
        let runner = compile(&bad, SandboxLimits::default()).unwrap();
        assert!(
            runner
                .instantiate(0)
                .unwrap()
                .view()
                .unwrap_err()
                .to_string()
                .contains("outside linear memory")
        );
    }

    #[test]
    fn fuel_exhaustion_traps_instead_of_hanging() {
        let loop_module = r#"
            (module
              (memory (export "memory") 1 1)
              (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
              (func (export "plaza_update") (param i32 i32 i32 i32) (result i32) (i32.const 0))
              (func (export "plaza_view") (param i32) (result i32) (i32.const 0)
                (loop $again (br $again)))
              (func (export "plaza_out_len") (result i32) (i32.const 0)))
        "#;
        let runner = compile(
            loop_module,
            SandboxLimits {
                fuel: 100,
                ..SandboxLimits::default()
            },
        )
        .unwrap();
        let mut world = runner.instantiate(0).unwrap();
        assert!(
            world
                .view()
                .unwrap_err()
                .to_string()
                .contains("fuel exhausted")
        );
        // A trapped view does not poison the instance (F11.17): the retry runs
        // the same view and exhausts fuel again, rather than being refused up
        // front as poisoned.
        assert!(
            world
                .view()
                .unwrap_err()
                .to_string()
                .contains("fuel exhausted")
        );
    }

    #[test]
    fn guest_memory_growth_is_bounded_and_poisons_world() {
        let memory_module = r#"
            (module
              (memory (export "memory") 1)
              (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
              (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
                i32.const 1 memory.grow drop
                local.get 0)
              (func (export "plaza_view") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_out_len") (result i32) (i32.const 0)))
        "#;
        let mut world = compile(
            memory_module,
            SandboxLimits {
                memory_bytes: 64 * 1024,
                ..SandboxLimits::default()
            },
        )
        .unwrap()
        .instantiate(0)
        .unwrap();
        let error = world.update(1, b"event").unwrap_err().to_string();
        assert!(error.contains("memory.grow") || error.contains("failed"));
        assert!(world.view().unwrap_err().to_string().contains("poisoned"));
    }

    #[test]
    fn metrics_count_each_call_kind_and_track_max_and_last() {
        let runner = compile(ECHO, SandboxLimits::default()).unwrap();
        let mut world = runner.instantiate(0).unwrap();
        // Instantiation already ran `plaza_init`; nothing else has run.
        assert_eq!(world.metrics().get(GuestCall::Init).calls, 1);
        assert!(world.last_fuel(GuestCall::Init) > 0);
        assert_eq!(world.metrics().get(GuestCall::View), CallStats::default());

        world.view().unwrap();
        world.view().unwrap();
        world.update(1, b"event").unwrap();
        let view = world.metrics().get(GuestCall::View);
        assert_eq!(view.calls, 2);
        assert_eq!(view.fuel_total, view.fuel_last * 2);
        assert_eq!(view.fuel_max, view.fuel_last);
        assert!(view.fuel_last > 0);
        assert_eq!(world.metrics().get(GuestCall::Update).calls, 1);
        // Optional exports that are absent never reach the guest.
        assert_eq!(world.records().unwrap(), None);
        assert_eq!(world.metrics().get(GuestCall::Records).calls, 0);
        assert_eq!(
            world
                .metrics()
                .iter()
                .map(|(call, _)| call)
                .collect::<Vec<_>>(),
            GuestCall::ALL
        );
    }

    #[test]
    fn metrics_record_the_full_limit_for_a_call_that_exhausted_its_fuel() {
        let loop_module = r#"
            (module
              (memory (export "memory") 1 1)
              (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
              (func (export "plaza_update") (param i32 i32 i32 i32) (result i32) (i32.const 0))
              (func (export "plaza_view") (param i32) (result i32) (i32.const 0)
                (loop $again (br $again)))
              (func (export "plaza_out_len") (result i32) (i32.const 0)))
        "#;
        let mut world = compile(
            loop_module,
            SandboxLimits {
                fuel: 1_000,
                ..SandboxLimits::default()
            },
        )
        .unwrap()
        .instantiate(0)
        .unwrap();
        world.view().unwrap_err();
        assert_eq!(world.last_fuel(GuestCall::View), 1_000);
        // A trapped view no longer poisons the instance (F11.17): the retry
        // runs the guest again, so the call is counted a second time.
        world.view().unwrap_err();
        assert_eq!(world.metrics().get(GuestCall::View).calls, 2);
    }

    #[test]
    fn metrics_survive_a_trap_with_guest_diagnostics() {
        // The diagnostic getters refill the store; the trap's fuel must be
        // read before that.
        let diagnostic_module = r#"
            (module
              (memory (export "memory") 1 1)
              (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_free") (param i32 i32))
              (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
              (func (export "plaza_update") (param i32 i32 i32 i32) (result i32) unreachable)
              (func (export "plaza_view") (param i32) (result i32) (i32.const 0))
              (func (export "plaza_out_len") (result i32) (i32.const 0))
              (func (export "plaza_error_ptr") (result i32) (i32.const 0))
              (func (export "plaza_error_len") (result i32) (i32.const 0)))
        "#;
        let mut world = compile(diagnostic_module, SandboxLimits::default())
            .unwrap()
            .instantiate(0)
            .unwrap();
        world.update(1, b"event").unwrap_err();
        let spent = world.last_fuel(GuestCall::Update);
        assert!(spent > 0 && spent < 1_000, "{spent}");
    }

    /// A checked-in example and the scripted session that exercises it.
    struct Example {
        name: &'static str,
        wasm: &'static [u8],
        drive: fn(&mut WorldInstance),
    }

    fn host_event(world: &mut WorldInstance, json: &str) {
        world.update(0, json.as_bytes()).unwrap();
    }

    fn drive_counter(world: &mut WorldInstance) {
        world.update(1, b"inc").unwrap();
        world.update(1, b"inc").unwrap();
    }

    fn drive_text_counter(world: &mut WorldInstance) {
        world.update(1, b"inc").unwrap();
        world.update(1, b"inc").unwrap();
    }

    fn drive_tic_tac_toe(world: &mut WorldInstance) {
        for (participant, cell) in [(1u64, "0"), (2, "3"), (1, "1"), (2, "4"), (1, "2")] {
            world.update(participant, cell.as_bytes()).unwrap();
        }
    }

    fn drive_screen(world: &mut WorldInstance) {
        world.update(1, b"+").unwrap();
        world.update(1, b"+").unwrap();
    }

    fn drive_grid(world: &mut WorldInstance) {
        world.update(1, b"set").unwrap();
    }

    fn drive_chat(world: &mut WorldInstance) {
        for key in [&b"h"[..], b"i", b"\r"] {
            world.update(1, key).unwrap();
        }
        host_event(
            world,
            r#"{"cap":"result","id":"r0","ok":true,"value":{"sequence":1}}"#,
        );
        for key in [&b"h"[..], b"i", b"s", b"t", b"\r"] {
            world.update(1, key).unwrap();
        }
        host_event(
            world,
            r#"{"cap":"result","id":"r1","ok":true,"value":{"lines":[{"sequence":1,"participant":1,"text":"hi"}]}}"#,
        );
    }

    fn drive_lounge(world: &mut WorldInstance) {
        host_event(
            world,
            r#"{"cap":"players","event":"joined","participant":{"id":1,"name":"ann"}}"#,
        );
        host_event(
            world,
            r#"{"cap":"result","id":"r0","ok":false,"error":"cap_denied"}"#,
        );
        host_event(world, r#"{"cap":"time.tick"}"#);
        host_event(
            world,
            r#"{"cap":"result","id":"r2","ok":true,"value":{"now":5000}}"#,
        );
    }

    fn drive_territory(world: &mut WorldInstance) {
        let joined = |id: u64, name: &str| {
            format!(
                r#"{{"cap":"players","event":"joined","participant":{{"id":{id},"name":"{name}"}}}}"#
            )
        };
        host_event(world, &joined(1, "ann"));
        host_event(world, &joined(2, "bob"));
        // The opening of a two-player game: each seat has claimed a few
        // cells. `territory-full` budgets the crowded game.
        for (participant, moves) in [(1u64, "l "), (2, " "), (2, "l "), (2, "hj "), (1, "j ")] {
            world.update(participant, moves.as_bytes()).unwrap();
        }
    }

    /// A crowded territory game: `seats` players join, then each claims
    /// `per_seat` cells along its own row, so every seat is online with a
    /// cursor on the board and the grid is mostly claimed.
    fn crowd_territory(world: &mut WorldInstance, seats: u64, per_seat: usize) {
        for id in 1..=seats {
            host_event(
                world,
                &format!(
                    r#"{{"cap":"players","event":"joined","participant":{{"id":{id},"name":"p{id}"}}}}"#
                ),
            );
        }
        for id in 1..=seats {
            let mut keys = "j".repeat(usize::try_from(id - 1).unwrap());
            keys.push(' ');
            keys.push_str(&"l ".repeat(per_seat.saturating_sub(1)));
            world.update(id, keys.as_bytes()).unwrap();
        }
    }

    /// Territory at its seat limit with most of the board claimed.
    fn drive_territory_full(world: &mut WorldInstance) {
        crowd_territory(world, 8, 14);
    }

    fn examples() -> [Example; 9] {
        [
            Example {
                name: "roc-counter",
                wasm: include_bytes!("../../../examples/roc-counter/counter.wasm"),
                drive: drive_counter,
            },
            Example {
                name: "roc-text-counter",
                wasm: include_bytes!("../../../examples/roc-text-counter/text-counter.wasm"),
                drive: drive_text_counter,
            },
            Example {
                name: "tic-tac-toe",
                wasm: include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm"),
                drive: drive_tic_tac_toe,
            },
            Example {
                name: "roc-screen",
                wasm: include_bytes!("../../../examples/roc-screen/roc-screen.wasm"),
                drive: drive_screen,
            },
            Example {
                name: "roc-grid",
                wasm: include_bytes!("../../../examples/roc-grid/roc-grid.wasm"),
                drive: drive_grid,
            },
            Example {
                name: "roc-chat",
                wasm: include_bytes!("../../../examples/roc-chat/roc-chat.wasm"),
                drive: drive_chat,
            },
            Example {
                name: "lounge",
                wasm: include_bytes!("../../../examples/lounge/lounge.wasm"),
                drive: drive_lounge,
            },
            Example {
                name: "territory",
                wasm: include_bytes!("../../../examples/territory/territory.wasm"),
                drive: drive_territory,
            },
            Example {
                name: "territory-full",
                wasm: include_bytes!("../../../examples/territory/territory.wasm"),
                drive: drive_territory_full,
            },
        ]
    }

    /// Worst single-call fuel per call kind for one example's scripted
    /// session: init, the driven updates, then every read at the final state,
    /// and a restore of the snapshot on a fresh instance. Kinds the module
    /// does not export are absent.
    fn measure_example(example: &Example) -> Vec<(GuestCall, u64)> {
        let runner = Sandbox::compile(example.wasm, SandboxLimits::default()).unwrap();
        measure_with_runner(&runner, example)
    }

    /// [`measure_example`] over a runner the caller already compiled, so
    /// a test measuring several drive scripts over one module (the two
    /// territory entries) compiles the module once (#15142).
    fn measure_with_runner(runner: &Sandbox, example: &Example) -> Vec<(GuestCall, u64)> {
        let mut live = runner.instantiate(7).unwrap();
        (example.drive)(&mut live);
        live.view().unwrap();
        live.layout_at(40, 20).unwrap();
        live.records().unwrap();
        live.wants().unwrap();
        let snapshot = live.snapshot().unwrap();
        let mut restored = runner.instantiate(7).unwrap();
        if let Some(snapshot) = snapshot {
            restored.restore(&snapshot).unwrap();
        }
        GuestCall::ALL
            .into_iter()
            .filter_map(|call| {
                let max = live
                    .metrics()
                    .get(call)
                    .fuel_max
                    .max(restored.metrics().get(call).fuel_max);
                let ran = live.metrics().get(call).calls + restored.metrics().get(call).calls > 0;
                ran.then_some((call, max))
            })
            .collect()
    }

    /// Baseline plus 25 percent, rounded up to the next `100_000`.
    fn budget_for(baseline: u64) -> u64 {
        (baseline * 5).div_ceil(4).div_ceil(100_000) * 100_000
    }

    /// `1234567` as `1_234_567`, the way the table is written.
    fn grouped(number: u64) -> String {
        let digits = number.to_string();
        let mut out = String::new();
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push('_');
            }
            out.push(digit);
        }
        out
    }

    /// Prints the budget table for the current guests, ready to paste into
    /// `FUEL_BUDGETS`:
    /// `cargo test --lib -- --ignored print_fuel_baseline --nocapture`.
    #[test]
    #[ignore = "prints the baseline to re-baseline FUEL_BUDGETS by hand"]
    fn print_fuel_baseline() {
        let mut runners = std::collections::HashMap::new();
        for example in examples() {
            let runner = runners
                .entry((example.wasm.as_ptr().addr(), example.wasm.len()))
                .or_insert_with(|| {
                    Sandbox::compile(example.wasm, SandboxLimits::default()).unwrap()
                });
            for (call, fuel) in measure_with_runner(runner, &example) {
                println!(
                    "    (\"{}\", GuestCall::{call:?}, {}), // baseline {fuel}",
                    example.name,
                    grouped(budget_for(fuel))
                );
            }
        }
    }

    /// Per-call fuel budgets: the measured baseline plus 25 percent, rounded
    /// up to the next `100_000`. Regenerate with `print_fuel_baseline`.
    const FUEL_BUDGETS: &[(&str, GuestCall, u64)] = &[
        ("roc-counter", GuestCall::Init, 100_000), // baseline 1215
        ("roc-counter", GuestCall::Update, 100_000), // baseline 3759
        ("roc-counter", GuestCall::View, 400_000), // baseline 260269
        ("roc-counter", GuestCall::Layout, 500_000), // baseline 323425
        ("roc-counter", GuestCall::Records, 100_000), // baseline 1866
        ("roc-counter", GuestCall::Wants, 100_000), // baseline 733
        ("roc-counter", GuestCall::Snapshot, 100_000), // baseline 874
        ("roc-counter", GuestCall::Restore, 100_000), // baseline 3238
        ("tic-tac-toe", GuestCall::Init, 100_000), // baseline 1242
        ("tic-tac-toe", GuestCall::Update, 100_000), // baseline 7839
        ("tic-tac-toe", GuestCall::View, 100_000), // baseline 5329
        ("tic-tac-toe", GuestCall::Layout, 100_000), // baseline 6265
        ("tic-tac-toe", GuestCall::Records, 1_000_000), // baseline 773719 — match, assists and series (#31741)
        ("tic-tac-toe", GuestCall::Wants, 100_000),     // baseline 1664
        ("tic-tac-toe", GuestCall::Snapshot, 100_000),  // baseline 769
        ("tic-tac-toe", GuestCall::Restore, 100_000),   // baseline 14204
        ("roc-screen", GuestCall::Init, 100_000),       // baseline 1573
        ("roc-screen", GuestCall::Update, 100_000),     // baseline 13141
        ("roc-screen", GuestCall::View, 200_000),       // baseline 123675
        ("roc-screen", GuestCall::Layout, 500_000),     // baseline 378384
        ("roc-screen", GuestCall::Records, 100_000),    // baseline 3217
        ("roc-screen", GuestCall::Wants, 100_000),      // baseline 904
        ("roc-screen", GuestCall::Snapshot, 100_000),   // baseline 1061
        ("roc-screen", GuestCall::Restore, 100_000),    // baseline 4129
        ("roc-grid", GuestCall::Init, 100_000),         // baseline 1585
        ("roc-grid", GuestCall::Update, 100_000),       // baseline 6150
        ("roc-grid", GuestCall::View, 500_000),         // baseline 391196
        ("roc-grid", GuestCall::Layout, 500_000),       // baseline 389763
        ("roc-grid", GuestCall::Records, 100_000),      // baseline 2232
        ("roc-grid", GuestCall::Wants, 100_000),        // baseline 1082
        ("roc-grid", GuestCall::Snapshot, 100_000),     // baseline 1341
        ("roc-grid", GuestCall::Restore, 100_000),      // baseline 4953
        ("roc-chat", GuestCall::Init, 100_000),         // baseline 1271
        ("roc-chat", GuestCall::Update, 200_000),       // baseline 89763
        ("roc-chat", GuestCall::View, 100_000),         // baseline 5997
        ("roc-chat", GuestCall::Layout, 100_000),       // baseline 6949
        ("roc-chat", GuestCall::Records, 100_000),      // baseline 23438
        ("roc-chat", GuestCall::Wants, 100_000),        // baseline 42766
        ("roc-chat", GuestCall::Snapshot, 100_000),     // baseline 4767
        ("roc-chat", GuestCall::Restore, 100_000),      // baseline 7884
        ("lounge", GuestCall::Init, 100_000),           // baseline 1271
        ("lounge", GuestCall::Update, 100_000),         // baseline 69255
        ("lounge", GuestCall::View, 100_000),           // baseline 5550
        ("lounge", GuestCall::Layout, 100_000),         // baseline 6502
        ("lounge", GuestCall::Records, 100_000),        // baseline 71278
        ("lounge", GuestCall::Wants, 300_000),          // baseline 194873
        ("lounge", GuestCall::Snapshot, 100_000),       // baseline 70261
        ("lounge", GuestCall::Restore, 100_000),        // baseline 33299
        ("territory", GuestCall::Init, 100_000),        // baseline 1593
        ("territory", GuestCall::Update, 100_000),      // baseline 68643
        ("territory", GuestCall::View, 1_500_000),      // baseline 1134256
        ("territory", GuestCall::Layout, 1_500_000),    // baseline 1133740
        ("territory", GuestCall::Records, 100_000),     // baseline 58449
        ("territory", GuestCall::Wants, 100_000),       // baseline 3375
        ("territory", GuestCall::Snapshot, 100_000),    // baseline 10713
        ("territory", GuestCall::Restore, 100_000),     // baseline 23335
        ("territory-full", GuestCall::Init, 100_000),   // baseline 1593
        ("territory-full", GuestCall::Update, 1_100_000), // baseline 831551
        ("territory-full", GuestCall::View, 2_100_000), // baseline 1611425
        ("territory-full", GuestCall::Layout, 2_100_000), // baseline 1612121
        ("territory-full", GuestCall::Records, 600_000), // baseline 436803
        ("territory-full", GuestCall::Wants, 100_000),  // baseline 3375
        ("territory-full", GuestCall::Snapshot, 100_000), // baseline 12801
        ("territory-full", GuestCall::Restore, 100_000), // baseline 32317
        ("roc-text-counter", GuestCall::Init, 100_000), // baseline 1203
        ("roc-text-counter", GuestCall::Update, 100_000), // baseline 3594
        ("roc-text-counter", GuestCall::View, 100_000), // baseline 1424
        ("roc-text-counter", GuestCall::Layout, 100_000), // baseline 1428
        ("roc-text-counter", GuestCall::Records, 100_000), // baseline 1746
        ("roc-text-counter", GuestCall::Wants, 100_000), // baseline 717
        ("roc-text-counter", GuestCall::Snapshot, 100_000), // baseline 888
        ("roc-text-counter", GuestCall::Restore, 100_000), // baseline 3307
    ];

    #[test]
    fn territory_view_fits_the_default_fuel_with_every_seat_taken() {
        let wasm = include_bytes!("../../../examples/territory/territory.wasm");
        let limits = SandboxLimits::default();
        let runner = Sandbox::compile(wasm, limits).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        crowd_territory(&mut live, 8, 14);
        let view = live
            .view()
            .unwrap_or_else(|error| panic!("a full territory view must not trap: {error:#}"));
        let view = String::from_utf8(view).unwrap();
        let surface = crate::world_presentation::parse_surface(&view).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) = surface else {
            panic!("territory must return a structured screen: {view}");
        };
        let rows: Vec<String> = screen
            .cells
            .chunks(usize::from(screen.width))
            .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
            .collect();
        let text = rows.join("\n");
        assert!(text.contains("free=16"), "{text}");
        assert!(text.contains("H p8 14 online"), "{text}");
        // One view may use at most 40 percent of the limit, so a full
        // house leaves room for growth.
        let spent = live.last_fuel(GuestCall::View);
        assert!(
            spent <= limits.fuel * 2 / 5,
            "a full-house view used {spent} of {} fuel",
            limits.fuel
        );
    }

    #[test]
    fn territory_scoreboard_lines_are_cut_at_the_screen_width() {
        let wasm = include_bytes!("../../../examples/territory/territory.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        host_event(
            &mut live,
            r#"{"cap":"players","event":"joined","participant":{"id":1,"name":"abcdefghijklmnopqrst"}}"#,
        );
        live.update(1, b" ").unwrap();
        let view = String::from_utf8(live.view().unwrap()).unwrap();
        let surface = crate::world_presentation::parse_surface(&view).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) = surface else {
            panic!("territory must return a structured screen: {view}");
        };
        let rows: Vec<String> = screen
            .cells
            .chunks(usize::from(screen.width))
            .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
            .collect();
        // Names keep 16 bytes; "A " + 16 + " 1 " leaves three columns of "online".
        assert_eq!(rows[11], "A abcdefghijklmnop 1 onl", "{rows:?}");
        assert_eq!(rows[0], "+-territory------+      ");
        assert_eq!(rows[9], "+----------------+      ");
        assert_eq!(rows[10], "free=127 [hjkl/space]   ");
        assert_eq!(rows[1], "|a...............|      ");
        assert_eq!(rows[12], " ".repeat(24));
    }

    #[test]
    #[ignore = "run as independent processes by run_visible_state_pilot.py"]
    fn visible_state_pilot_one_process() {
        use sha2::{Digest, Sha256};
        use std::time::Instant;

        fn hex_sha256(bytes: &[u8]) -> String {
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }

        let claims = match std::env::var("ID_VISIBLE_SHAPE").as_deref() {
            Ok("small") => 1,
            Ok("large") => 14,
            other => panic!("declare one visible-state shape, got {other:?}"),
        };
        let steps = match std::env::var("ID_VISIBLE_HISTORY").as_deref() {
            Ok("short") => 2,
            Ok("long") => 128,
            other => panic!("declare one visible-state history, got {other:?}"),
        };

        let wasm = include_bytes!("../../../examples/territory/territory.wasm");
        let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
        let mut live = runner.instantiate(7).unwrap();
        // Both shapes use the same eight seats and one setup update per
        // seat; only the number of claims in that setup update changes.
        crowd_territory(&mut live, 8, claims);
        // Unmapped keystrokes are events but leave Territory's model
        // unchanged. Replay a longer tail without changing the endpoint.
        for _ in 0..steps {
            live.update(1, b"?").unwrap();
        }

        let mut samples = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let view = live.view().unwrap();
            let view_ns = u64::try_from(start.elapsed().as_nanos()).unwrap();
            let view_fuel = live.last_fuel(GuestCall::View);
            let start = Instant::now();
            let layout = live.layout_at(80, 24).unwrap();
            let layout_ns = u64::try_from(start.elapsed().as_nanos()).unwrap();
            let layout_fuel = live.last_fuel(GuestCall::Layout);
            assert!(view_fuel > 0 && layout_fuel > 0);
            assert!(!view.is_empty() && !layout.is_empty());
            samples.push(serde_json::json!({
                "view_sha256": hex_sha256(&view),
                "layout_sha256": hex_sha256(&layout),
                "view_fuel": view_fuel,
                "layout_fuel": layout_fuel,
                "view_ns": view_ns,
                "layout_ns": layout_ns,
            }));
        }
        let receipt = serde_json::json!({
            "id": format!("rust-test-{}", std::process::id()),
            "guest_sha256": hex_sha256(wasm),
            "samples": samples,
        });
        println!("ID_VISIBLE_PROCESS {receipt}");
    }

    #[test]
    #[ignore = "prints territory view fuel by seat count"]
    fn print_territory_view_fuel_by_seats() {
        // `TERRITORY_WASM=FILE` measures a variant build instead.
        let wasm = match std::env::var_os("TERRITORY_WASM") {
            Some(path) => std::fs::read(path).unwrap(),
            None => include_bytes!("../../../examples/territory/territory.wasm").to_vec(),
        };
        let runner = Sandbox::compile(&wasm, SandboxLimits::default()).unwrap();
        for (seats, per_seat) in [(0, 0), (1, 1), (2, 14), (4, 14), (8, 1), (8, 14)] {
            let mut live = runner.instantiate(7).unwrap();
            crowd_territory(&mut live, seats, per_seat);
            let outcome = live.view().map_or("trap", |_| "ok");
            println!(
                "seats={seats} per_seat={per_seat} view={outcome} fuel={}",
                live.last_fuel(GuestCall::View)
            );
        }
    }

    #[test]
    fn checked_in_examples_stay_within_fuel_budgets() {
        let mut failures = Vec::new();
        // `territory` and `territory-full` are one module under two
        // drive scripts; compile each distinct module once (#15142).
        let mut runners = std::collections::HashMap::new();
        for example in examples() {
            assert!(
                example.wasm.len() <= 1024 * 1024,
                "{} is {} bytes, over the 1 MiB module budget",
                example.name,
                example.wasm.len()
            );
            let runner = runners
                .entry((example.wasm.as_ptr().addr(), example.wasm.len()))
                .or_insert_with(|| {
                    Sandbox::compile(example.wasm, SandboxLimits::default()).unwrap()
                });
            for (call, actual) in measure_with_runner(runner, &example) {
                let budget = FUEL_BUDGETS
                    .iter()
                    .find(|(name, kind, _)| *name == example.name && *kind == call)
                    .map(|(_, _, budget)| *budget);
                match budget {
                    Some(budget) if actual <= budget => {}
                    Some(budget) => failures.push(format!(
                        "{} {}: used {actual} fuel, budget {budget}",
                        example.name,
                        call.name()
                    )),
                    None => failures.push(format!(
                        "{} {}: used {actual} fuel, no budget in FUEL_BUDGETS",
                        example.name,
                        call.name()
                    )),
                }
            }
        }
        assert_eq!(
            failures,
            [] as [String; 0],
            "fuel budgets exceeded:\n{}\nre-baseline deliberately: update the table and say why in the commit",
            failures.join("\n")
        );
    }
}
