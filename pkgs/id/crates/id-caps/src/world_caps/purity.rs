//! Structural purity classification for capability providers.
//!
//! Every provider in [`crate::world_caps::PROVIDER_REGISTRY`] is classified as
//! either [`PurityClass::Pure`] (deterministic, side-effect-free, reads no
//! ambient or external state) or [`PurityClass::Impure`] with a specific
//! [`ImpurityKind`].
//!
//! Unregistered capability names, wildcard shorthands (`"*"`), dynamic usage
//! markers (`"<unknown>"`), and the test probe fail closed as
//! `PurityClass::Impure(ImpurityKind::Unknown)`.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{ProviderManifest, ProviderRegistry};
use crate::app_level::{AppLevel, InputClass};
use crate::used_caps::UsedCaps;

/// Structural purity classification of a capability provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PurityClass {
    /// Deterministic, side-effect-free, reads no ambient or external state.
    Pure,
    /// Reads ambient state, introduces nondeterminism, mutates state,
    /// performs external I/O, or bridges across app isolation boundaries.
    Impure(ImpurityKind),
}

impl PurityClass {
    /// Whether this capability preserves structural purity.
    #[must_use]
    pub const fn is_pure(self) -> bool {
        matches!(self, Self::Pure)
    }

    /// The impurity reason when impure, or `None` when [`PurityClass::Pure`].
    #[must_use]
    pub const fn impurity_kind(self) -> Option<ImpurityKind> {
        match self {
            Self::Pure => None,
            Self::Impure(kind) => Some(kind),
        }
    }
}

/// Reason a capability breaks structural purity.
///
/// Unregistered or dynamically computed capabilities fail closed as
/// [`ImpurityKind::Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpurityKind {
    /// Wall-clock time or host RNG entropy.
    Nondeterministic,
    /// Reads ambient world, device, layout, clipboard, or filesystem state.
    AmbientRead,
    /// Mutates durable, shared, clipboard, or sandbox storage state.
    StateWrite,
    /// Outward-facing network, user interruption, external execution, or device output.
    ExternalIo,
    /// Direct cross-app or cross-world messaging / integration bridge.
    CrossAppBridge,
    /// Fail-closed default for unregistered or dynamically computed capabilities.
    Unknown,
}

/// Ordered 6-level purity lattice plus fail-closed top (`UnscopedImpure`)
/// from Track G (`IDEA-0451` / `IDEA-0615`).
///
/// The variant declaration order is the lattice order:
/// `L1Pure < L2ReproducibleWithDeps < L3JournalPure < L4GraphContained < L5FetchImpure < L6GathererPipeline < UnscopedImpure`.
///
/// Wire serialization uses exact Track G `snake_case` identifiers (`pure`,
/// `reproducible_with_deps`, `journal_pure`, `graph_contained`, `fetch_impure`,
/// `gatherer_pipeline`, `unscoped_impure`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PurityLevel {
    /// L1: Deterministic, side-effect-free computation over explicit inputs only.
    #[serde(rename = "pure")]
    L1Pure,
    /// L2: Pure computation plus pinned content-addressed immutable dependencies.
    #[serde(rename = "reproducible_with_deps")]
    L2ReproducibleWithDeps,
    /// L3: Reproducible from a pinned world journal prefix and host-recorded events.
    #[serde(rename = "journal_pure")]
    L3JournalPure,
    /// L4: Reads or mutates state strictly contained within the world/graph sandbox.
    #[serde(rename = "graph_contained")]
    L4GraphContained,
    /// L5: Performs allowlisted, capture-recordable external HTTP fetches.
    #[serde(rename = "fetch_impure")]
    L5FetchImpure,
    /// L6: Multi-phase gather-then-compute pipeline over recorded phase snapshots.
    #[serde(rename = "gatherer_pipeline")]
    L6GathererPipeline,
    /// Top (fail-closed): unscoped sensors, arbitrary network/exec, dynamic
    /// uncertified capability scans, wildcards, or unregistered providers.
    #[serde(rename = "unscoped_impure")]
    UnscopedImpure,
}

impl PurityLevel {
    /// 1-based lattice ordinal (`1` for `L1Pure` .. `7` for `UnscopedImpure`).
    #[must_use]
    pub const fn ordinal(self) -> u8 {
        match self {
            Self::L1Pure => 1,
            Self::L2ReproducibleWithDeps => 2,
            Self::L3JournalPure => 3,
            Self::L4GraphContained => 4,
            Self::L5FetchImpure => 5,
            Self::L6GathererPipeline => 6,
            Self::UnscopedImpure => 7,
        }
    }

    /// Stable Track G wire identifier for this purity level.
    #[must_use]
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::L1Pure => "pure",
            Self::L2ReproducibleWithDeps => "reproducible_with_deps",
            Self::L3JournalPure => "journal_pure",
            Self::L4GraphContained => "graph_contained",
            Self::L5FetchImpure => "fetch_impure",
            Self::L6GathererPipeline => "gatherer_pipeline",
            Self::UnscopedImpure => "unscoped_impure",
        }
    }

    /// Parse a wire identifier (or legacy `"pure"` / `"impure"` spelling) into a
    /// [`PurityLevel`].
    #[must_use]
    pub fn from_wire_name(name: &str) -> Option<Self> {
        match name {
            "pure" => Some(Self::L1Pure),
            "reproducible_with_deps" => Some(Self::L2ReproducibleWithDeps),
            "journal_pure" => Some(Self::L3JournalPure),
            "graph_contained" => Some(Self::L4GraphContained),
            "fetch_impure" => Some(Self::L5FetchImpure),
            "gatherer_pipeline" => Some(Self::L6GathererPipeline),
            "unscoped_impure" | "impure" => Some(Self::UnscopedImpure),
            _ => None,
        }
    }

    /// Whether this level is within the certified bounded lattice (`L1..=L6`).
    #[must_use]
    pub const fn is_certified(self) -> bool {
        !matches!(self, Self::UnscopedImpure)
    }

    /// Lattice join (least upper bound): associative, commutative, idempotent,
    /// with identity [`PurityLevel::L1Pure`] and absorbing top
    /// [`PurityLevel::UnscopedImpure`].
    #[must_use]
    pub const fn join(self, other: Self) -> Self {
        if self.ordinal() >= other.ordinal() {
            self
        } else {
            other
        }
    }

    /// Lossy projection onto the legacy binary [`PurityClass`].
    #[must_use]
    pub const fn to_legacy_class(self) -> PurityClass {
        match self {
            Self::L1Pure => PurityClass::Pure,
            Self::L2ReproducibleWithDeps => PurityClass::Impure(ImpurityKind::AmbientRead),
            Self::L3JournalPure => PurityClass::Impure(ImpurityKind::Nondeterministic),
            Self::L4GraphContained => PurityClass::Impure(ImpurityKind::StateWrite),
            Self::L5FetchImpure => PurityClass::Impure(ImpurityKind::ExternalIo),
            Self::L6GathererPipeline => PurityClass::Impure(ImpurityKind::CrossAppBridge),
            Self::UnscopedImpure => PurityClass::Impure(ImpurityKind::Unknown),
        }
    }

    /// Project a `#18744` [`AppLevel`] into the 6-level [`PurityLevel`] lattice.
    ///
    /// Note that capability-level derivation via [`derive_purity_level`] is
    /// strictly finer than `from_app_level`: `AppLevel` groups `kv.get` under
    /// [`InputClass::Journal`] and `loc.position` under
    /// [`InputClass::ExternalCaptures`], whereas [`min_purity_level_for_known_provider`]
    /// distinguishes `L4GraphContained` (`kv.*`) and `UnscopedImpure` (`loc.*`).
    #[must_use]
    pub fn from_app_level(level: &AppLevel) -> Self {
        if !level.certified {
            return Self::UnscopedImpure;
        }
        let base = match level.classes.iter().max().copied() {
            None => Self::L1Pure,
            Some(InputClass::Declared) => Self::L2ReproducibleWithDeps,
            Some(InputClass::Journal) => Self::L3JournalPure,
            Some(InputClass::GraphSnapshot) => Self::L4GraphContained,
            Some(InputClass::ExternalCaptures) => Self::L5FetchImpure,
            Some(InputClass::PhaseRecords) => Self::L6GathererPipeline,
        };
        if level.outward {
            base.join(Self::L4GraphContained)
        } else {
            base
        }
    }
}

impl fmt::Display for PurityLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire_name())
    }
}

/// Minimum purity level for production and client providers. The platform
/// conformance kit audits the catalog, including unscoped HTTP and WebSocket I/O.
///
/// Any unknown name, wildcard (`"*"`), dynamic marker (`"<unknown>"`), or the
/// test-only `RegistryProbe` fails closed as [`PurityLevel::UnscopedImpure`].
#[must_use]
pub const fn min_purity_level_for_known_provider(name: &str) -> PurityLevel {
    match name.as_bytes() {
        // L1Pure (14): pure platform modules and pure layout/embed primitives.
        b"Key" | b"Screen" | b"RocJson" | b"RocGrid" | b"RocCap" | b"RocText" | b"Term" | b"Ui"
        | b"Line" | b"LayoutPure" | b"Qr" | b"Pdf" | b"layout.self" | b"embed.slot" => {
            PurityLevel::L1Pure
        }

        // L3JournalPure (36): world-local journaled host events, read-only
        // world/device/form metadata, and deterministic fantasy-console/retro
        // display/input/program/step/timer primitives.
        b"time.now"
        | b"time.tick"
        | b"random.u64"
        | b"players"
        | b"players.list"
        | b"world.info"
        | b"device.info"
        | b"form.present"
        | b"form.result"
        | b"form.cancel"
        | b"display.framebuffer"
        | b"display.text-stream"
        | b"display.tile-text"
        | b"input.gamepad"
        | b"input.keypad"
        | b"input.pointer"
        | b"input.keyboard"
        | b"input.controller"
        | b"input.keyboard-text"
        | b"program.cartridge"
        | b"program.bundle"
        | b"program.gba"
        | b"program.com"
        | b"program.mz-exe"
        | b"program.snes"
        | b"program.genesis"
        | b"program.psx"
        | b"program.z64"
        | b"program.rom"
        | b"program.story"
        | b"program.world"
        | b"step.frame"
        | b"step.instruction"
        | b"step.turn"
        | b"timer.delay"
        | b"timer.sound" => PurityLevel::L3JournalPure,

        // L4GraphContained (40): mutable world/graph/workspace state, Tier 1-3
        // layout introspection, sandbox filesystem, clipboard, notifications,
        // stream posts, schedules, cross-app bridges, cartridge/console storage,
        // graph/hint/activity/atlas read services, app record subscriptions,
        // and sandboxed world-scoped terminal access.
        b"chat.history"
        | b"chat.say"
        | b"records.read"
        | b"kv.get"
        | b"kv.set"
        | b"kv.delete"
        | b"blob.get"
        | b"blob.put"
        | b"blob.delete"
        | b"schedule.at"
        | b"schedule.cancel"
        | b"notify"
        | b"stream.post"
        | b"layout.inspect.page"
        | b"layout.inspect.pages"
        | b"layout.inspect.background"
        | b"clipboard.read"
        | b"clipboard.write"
        | b"fs.sandbox.read"
        | b"fs.sandbox.write"
        | b"ipc.call"
        | b"ipc.subscribe"
        | b"layout.integrate"
        | b"portal.send"
        | b"storage.disk"
        | b"storage.memory-card"
        | b"storage.snapshot"
        | b"storage.sram"
        | b"graph.get"
        | b"graph.query"
        | b"hints.suggest"
        | b"activity.recent"
        | b"search.atlas"
        | b"boards"
        | b"chat"
        | b"feed"
        | b"issues"
        | b"media"
        | b"notes"
        | b"terminal.sandboxed" => PurityLevel::L4GraphContained,

        // L5FetchImpure (1): allowlisted, capture-recordable external HTTP fetch.
        b"http.fetch" => PurityLevel::L5FetchImpure,

        // Unscoped providers (including `terminal.direct`, direct cross-surface
        // terminal escalation) and the fail-closed fallback for RegistryProbe,
        // "*", "<unknown>", and any unregistered provider.
        _ => PurityLevel::UnscopedImpure,
    }
}

/// Exhaustive compile-time purity map for registered production providers.
///
/// Any name not explicitly classified (including `RegistryProbe`, `"*"`,
/// `"<unknown>"`, or any future unregistered name) fails closed as
/// `PurityClass::Impure(ImpurityKind::Unknown)`.
const fn classify_known_provider(name: &str) -> PurityClass {
    match name.as_bytes() {
        // Pure platform modules and pure layout/embed primitives.
        b"Key" | b"Screen" | b"RocJson" | b"RocGrid" | b"RocCap" | b"RocText" | b"Term" | b"Ui"
        | b"Line" | b"LayoutPure" | b"Qr" | b"Pdf" | b"layout.self" | b"embed.slot" => {
            PurityClass::Pure
        }

        // Nondeterministic time and entropy providers.
        b"time.now" | b"time.tick" | b"random.u64" => {
            PurityClass::Impure(ImpurityKind::Nondeterministic)
        }

        // Ambient reads: presence, chat history, records, kv/blob reads,
        // world/device info, sensors, Tier 1-3 layout introspection,
        // clipboard read, client file read, sandbox read, and fantasy-console
        // inputs/cartridge/timers.
        b"players"
        | b"players.list"
        | b"chat.history"
        | b"records.read"
        | b"kv.get"
        | b"blob.get"
        | b"world.info"
        | b"device.info"
        | b"loc.position"
        | b"loc.watch"
        | b"speech.transcribe"
        | b"speech.capture"
        | b"client.file.read"
        | b"layout.inspect.page"
        | b"layout.inspect.pages"
        | b"layout.inspect.background"
        | b"clipboard.read"
        | b"fs.sandbox.read"
        | b"input.gamepad"
        | b"input.keypad"
        | b"input.pointer"
        | b"input.keyboard"
        | b"input.controller"
        | b"input.keyboard-text"
        | b"program.cartridge"
        | b"program.bundle"
        | b"program.gba"
        | b"program.com"
        | b"program.mz-exe"
        | b"program.snes"
        | b"program.genesis"
        | b"program.psx"
        | b"program.z64"
        | b"program.rom"
        | b"program.story"
        | b"program.world"
        | b"step.frame"
        | b"step.instruction"
        | b"step.turn"
        | b"timer.delay"
        | b"timer.sound"
        | b"graph.get"
        | b"graph.query"
        | b"hints.suggest"
        | b"activity.recent"
        | b"search.atlas"
        | b"boards"
        | b"chat"
        | b"feed"
        | b"issues"
        | b"media"
        | b"notes" => PurityClass::Impure(ImpurityKind::AmbientRead),

        // State writes: chat, kv/blob mutation, scheduling, global stream,
        // clipboard write, sandbox write, and cartridge/console save storage.
        b"chat.say"
        | b"kv.set"
        | b"kv.delete"
        | b"blob.put"
        | b"blob.delete"
        | b"schedule.at"
        | b"schedule.cancel"
        | b"stream.post"
        | b"clipboard.write"
        | b"fs.sandbox.write"
        | b"storage.disk"
        | b"storage.memory-card"
        | b"storage.snapshot"
        | b"storage.sram" => PurityClass::Impure(ImpurityKind::StateWrite),

        // External I/O: network, notifications, forms, speech synthesis,
        // sandboxed Python execution, sandboxed terminal access, and
        // fantasy-console display/audio/netplay. A plain audio presentation
        // surface is also external I/O, with no guest call endpoint.
        b"http.fetch"
        | b"notify"
        | b"form.present"
        | b"form.result"
        | b"form.cancel"
        | b"speech.synthesize"
        | b"client.notify"
        | b"net.connect"
        | b"net.send"
        | b"net.close"
        | b"http.request"
        | b"ws.connect"
        | b"ws.send"
        | b"ws.close"
        | b"exec.python"
        | b"AudioOut"
        | b"display.framebuffer"
        | b"display.text-stream"
        | b"display.tile-text"
        | b"audio.tone"
        | b"audio.beep"
        | b"audio.pcm"
        | b"netplay.rollback"
        | b"terminal.sandboxed" => PurityClass::Impure(ImpurityKind::ExternalIo),

        // Direct cross-app or cross-world bridge capabilities.
        b"ipc.call"
        | b"ipc.subscribe"
        | b"layout.integrate"
        | b"portal.send"
        | b"terminal.direct" => PurityClass::Impure(ImpurityKind::CrossAppBridge),

        // Fail-closed for test probes and any unclassified name.
        _ => PurityClass::Impure(ImpurityKind::Unknown),
    }
}

impl ProviderManifest {
    /// Structural purity classification for this provider manifest.
    ///
    /// Fails closed as `PurityClass::Impure(ImpurityKind::Unknown)` for any
    /// unclassified or probe manifest.
    #[must_use]
    pub const fn purity(&self) -> PurityClass {
        classify_known_provider(self.name)
    }

    /// Minimum [`PurityLevel`] required by this provider manifest.
    ///
    /// Fails closed as [`PurityLevel::UnscopedImpure`] for any unclassified,
    /// sensor, external-exec, or probe manifest.
    #[must_use]
    pub const fn min_purity_level(&self) -> PurityLevel {
        min_purity_level_for_known_provider(self.name)
    }
}

impl ProviderRegistry {
    /// Structural purity classification of the provider registered under `name`.
    ///
    /// Fail-closed: any name absent from this registry (including `"*"`,
    /// `<unknown>`, or future capabilities) resolves to
    /// `PurityClass::Impure(ImpurityKind::Unknown)`.
    #[must_use]
    pub fn purity_for_name(&self, name: &str) -> PurityClass {
        self.get(name).map_or(
            PurityClass::Impure(ImpurityKind::Unknown),
            ProviderManifest::purity,
        )
    }

    /// Minimum [`PurityLevel`] of the provider registered under `name`.
    ///
    /// Fail-closed: any name absent from this registry (including `"*"`,
    /// `<unknown>`, or future capabilities) resolves to
    /// [`PurityLevel::UnscopedImpure`].
    #[must_use]
    pub fn min_purity_level_for_name(&self, name: &str) -> PurityLevel {
        self.get(name).map_or(
            PurityLevel::UnscopedImpure,
            ProviderManifest::min_purity_level,
        )
    }
}

/// Derive the minimum [`PurityLevel`] of a scanned [`UsedCaps`] record against
/// `registry`.
///
/// An uncertified scan always fails closed to [`PurityLevel::UnscopedImpure`].
/// A certified scan with zero capabilities (or only `L1Pure` capabilities)
/// resolves to [`PurityLevel::L1Pure`].
#[must_use]
pub fn derive_purity_level(used: &UsedCaps, registry: &ProviderRegistry) -> PurityLevel {
    if !used.certified() {
        return PurityLevel::UnscopedImpure;
    }
    let mut level = PurityLevel::L1Pure;
    for name in used.used() {
        level = level.join(registry.min_purity_level_for_name(name));
    }
    level
}
