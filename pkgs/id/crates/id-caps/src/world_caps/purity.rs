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

use serde::{Deserialize, Serialize};

use super::{ProviderManifest, ProviderRegistry};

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
        // clipboard read, client file read, and sandbox read.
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
        | b"fs.sandbox.read" => PurityClass::Impure(ImpurityKind::AmbientRead),

        // State writes: chat, kv/blob mutation, scheduling, global stream,
        // clipboard write, and sandbox write.
        b"chat.say" | b"kv.set" | b"kv.delete" | b"blob.put" | b"blob.delete" | b"schedule.at"
        | b"schedule.cancel" | b"stream.post" | b"clipboard.write" | b"fs.sandbox.write" => {
            PurityClass::Impure(ImpurityKind::StateWrite)
        }

        // External I/O: network, notifications, forms, speech synthesis,
        // and sandboxed Python execution.
        b"http.fetch" | b"notify" | b"form.present" | b"form.result" | b"form.cancel"
        | b"speech.synthesize" | b"client.notify" | b"net.connect" | b"exec.python" => {
            PurityClass::Impure(ImpurityKind::ExternalIo)
        }

        // Direct cross-app or cross-world bridge capabilities.
        b"ipc.call" | b"ipc.subscribe" | b"layout.integrate" | b"portal.send" => {
            PurityClass::Impure(ImpurityKind::CrossAppBridge)
        }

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
}
