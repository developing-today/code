//! Built-in surface [`PlatformDeclaration`] constructors and alias resolution
//! (`IDEA-0452` / `IDEA-0539` / `IDEA-0579`).
//!
//! Every constructor lists **only** verified names from the 56-entry
//! [`crate::world_caps::CATALOG`] and all three [`RESERVED_EXTENSIONS`], and
//! passes both [`crate::platform_declaration::validate_platform_declaration`]
//! and [`crate::conformance_kit::run_core_conformance_kit`] with `failed == 0`.

use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use crate::conformance_kit::{ConformanceReport, run_core_conformance_kit};
use crate::declaration::{ContractVersion, ProviderIdentity};
use crate::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use crate::world_caps::ProviderRegistry;

const BUILTIN_SURFACE_IDENTITY_PREFIX: &[u8] = b"id.session-synth.builtin-surface.identity.v1";

/// Built-in runtime transport / presentation surfaces wired into pre-flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinSurface {
    /// Zero-WASM semantic HTML5 surface (`roc-html`).
    WebHtml,
    /// Standalone browser WebAssembly surface (`roc-web-wasm`).
    WebWasm,
    /// Interactive CLI / terminal / line-stdio surface (`roc-stdio`, `roc-ssh`, `roc-telnet`).
    CliTerminal,
    /// Native TLS Gemini capsule surface (`roc-gemini`).
    Gemini,
    /// Native RFC 1436 Gopher menu surface (`roc-gopher`).
    Gopher,
    /// Hosted `/id-world/1` session surface (`roc-world`).
    WorldSession,
    /// Native Bevy presenter surface (`id-bevy-presenter`).
    Bevy,
    /// Native Godot presenter surface (`presenters/godot`).
    Godot,
    /// Android Launchpad / remote surface (`id-android-remote` / `android/launchpad`).
    Android,
    /// Hardware shell surface (`id-hw-shell`).
    HwShell,
    /// Native desktop Bevy reference shell (`id-native-shell`).
    NativeDesktop,
}

impl BuiltinSurface {
    /// All eleven built-in surface variants in canonical order.
    pub const ALL: [Self; 11] = [
        Self::WebHtml,
        Self::WebWasm,
        Self::CliTerminal,
        Self::Gemini,
        Self::Gopher,
        Self::WorldSession,
        Self::Bevy,
        Self::Godot,
        Self::Android,
        Self::HwShell,
        Self::NativeDesktop,
    ];

    /// Canonical `snake_case` surface name.
    #[must_use]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::WebHtml => "web_html",
            Self::WebWasm => "web_wasm",
            Self::CliTerminal => "cli_terminal",
            Self::Gemini => "gemini",
            Self::Gopher => "gopher",
            Self::WorldSession => "world_session",
            Self::Bevy => "bevy",
            Self::Godot => "godot",
            Self::Android => "android",
            Self::HwShell => "hw_shell",
            Self::NativeDesktop => "native_desktop",
        }
    }

    /// Primary `app.toml` / `specializations.toml` platform identifier alias.
    #[must_use]
    pub const fn app_manifest_alias(self) -> &'static str {
        match self {
            Self::WebHtml => "roc-html",
            Self::WebWasm => "roc-web-wasm",
            Self::CliTerminal => "roc-stdio",
            Self::Gemini => "roc-gemini",
            Self::Gopher => "roc-gopher",
            Self::WorldSession => "roc-world",
            Self::Bevy => "id-bevy-presenter",
            Self::Godot => "id-godot-presenter",
            Self::Android => "id-android-launchpad",
            Self::HwShell => "id-hw-shell",
            Self::NativeDesktop => "id-native-shell",
        }
    }

    /// Whether this surface is a core Roc app execution platform (as opposed
    /// to a native presenter / host shell).
    #[must_use]
    pub const fn is_roc_app_platform(self) -> bool {
        matches!(
            self,
            Self::WebHtml
                | Self::WebWasm
                | Self::CliTerminal
                | Self::Gemini
                | Self::Gopher
                | Self::WorldSession
        )
    }

    /// Parse either a canonical built-in surface name (`web_html`, `web_wasm`,
    /// `cli_terminal`, `gemini`, `gopher`, `world_session`, `bevy`, `godot`,
    /// `android`, `hw_shell`, `native_desktop`) or an `app.toml` / presenter
    /// alias (`roc-html`, `roc-web-wasm`, `roc-stdio`, `roc-gemini`,
    /// `roc-gopher`, `roc-world`, `roc-ssh`, `roc-telnet`,
    /// `id-bevy-presenter`, `id-godot-presenter`, `id-android-launchpad`,
    /// `id-hw-shell`, `id-native-shell`).
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "web_html" | "roc-html" => Some(Self::WebHtml),
            "web_wasm" | "roc-web-wasm" => Some(Self::WebWasm),
            "cli_terminal" | "roc-stdio" | "roc-ssh" | "roc-telnet" => Some(Self::CliTerminal),
            "gemini" | "roc-gemini" => Some(Self::Gemini),
            "gopher" | "roc-gopher" => Some(Self::Gopher),
            "world_session" | "roc-world" => Some(Self::WorldSession),
            "bevy" | "id-bevy-presenter" => Some(Self::Bevy),
            "godot" | "id-godot-presenter" => Some(Self::Godot),
            "android" | "id-android-launchpad" => Some(Self::Android),
            "hw_shell" | "id-hw-shell" => Some(Self::HwShell),
            "native_desktop" | "id-native-shell" => Some(Self::NativeDesktop),
            _ => None,
        }
    }

    /// Build the honest v1 [`PlatformDeclaration`] for this surface.
    #[must_use]
    pub fn declaration(
        self,
        identity: ProviderIdentity,
        epoch: u64,
        issued_at: u64,
    ) -> PlatformDeclaration {
        match self {
            Self::WebHtml => web_html_platform_declaration(identity, epoch, issued_at),
            Self::WebWasm => web_wasm_platform_declaration(identity, epoch, issued_at),
            Self::CliTerminal => cli_terminal_platform_declaration(identity, epoch, issued_at),
            Self::Gemini => gemini_surface_platform_declaration(identity, epoch, issued_at),
            Self::Gopher => gopher_platform_declaration(identity, epoch, issued_at),
            Self::WorldSession => world_session_platform_declaration(identity, epoch, issued_at),
            Self::Bevy => bevy_platform_declaration(identity, epoch, issued_at),
            Self::Godot => godot_platform_declaration(identity, epoch, issued_at),
            Self::Android => android_platform_declaration(identity, epoch, issued_at),
            Self::HwShell => hw_shell_platform_declaration(identity, epoch, issued_at),
            Self::NativeDesktop => native_desktop_platform_declaration(identity, epoch, issued_at),
        }
    }
}

/// Return whether a client platform identifier matches a specialization target.
///
/// Bridges canonical surface names and `app.toml` aliases without conflating
/// distinct transport aliases (`roc-ssh` vs `roc-telnet`).
#[must_use]
pub fn platform_aliases_match(client_platform: &str, target_platform: &str) -> bool {
    if client_platform == target_platform {
        return true;
    }
    matches!(
        (client_platform, target_platform),
        ("web_html", "roc-html")
            | ("roc-html", "web_html")
            | ("web_wasm", "roc-web-wasm")
            | ("roc-web-wasm", "web_wasm")
            | ("cli_terminal", "roc-stdio" | "roc-ssh" | "roc-telnet")
            | ("roc-stdio" | "roc-ssh" | "roc-telnet", "cli_terminal")
            | ("gemini", "roc-gemini")
            | ("roc-gemini", "gemini")
            | ("gopher", "roc-gopher")
            | ("roc-gopher", "gopher")
            | ("world_session", "roc-world")
            | ("roc-world", "world_session")
            | ("bevy", "id-bevy-presenter")
            | ("id-bevy-presenter", "bevy")
            | ("godot", "id-godot-presenter")
            | ("id-godot-presenter", "godot")
            | ("android", "id-android-launchpad")
            | ("id-android-launchpad", "android")
            | ("hw_shell", "id-hw-shell")
            | ("id-hw-shell", "hw_shell")
            | ("native_desktop", "id-native-shell")
            | ("id-native-shell", "native_desktop")
    )
}

/// Derive a deterministic, prime-order Ed25519 [`ProviderIdentity`] for a
/// built-in surface when a caller does not supply an explicit operator key.
#[must_use]
pub fn default_surface_identity(surface: BuiltinSurface) -> ProviderIdentity {
    let mut hasher = blake3::Hasher::new();
    hasher.update(BUILTIN_SURFACE_IDENTITY_PREFIX);
    hasher.update(surface.canonical_name().as_bytes());
    let key_material = *hasher.finalize().as_bytes();
    let signing = SigningKey::from_bytes(&key_material);
    ProviderIdentity(signing.verifying_key().to_bytes())
}

fn owned_list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn reserved_extensions_owned() -> Vec<String> {
    owned_list(RESERVED_EXTENSIONS)
}

/// Honest v1 [`PlatformDeclaration`] for the zero-WASM semantic HTML5 surface
/// (`web_html` / `roc-html`).
///
/// Offers semantic presentation, forms, and `<embed-slot>` composition only;
/// does not offer outbound `http.fetch`, sandboxed filesystem, or sibling-pane
/// layout introspection.
#[must_use]
pub fn web_html_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "web_html".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "html-http-server",
            "semantic-html-lowerer",
            "wasm-embed-assets",
            "preflight-endpoint",
        ]),
        offered_capabilities: owned_list(&[
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "layout.self",
            "embed.slot",
            "form.present",
            "form.result",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the browser WebAssembly surface
/// (`web_wasm` / `roc-web-wasm`).
#[must_use]
pub fn web_wasm_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "web_wasm".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "web-wasm-host",
            "dom-renderer",
            "cap-bridge",
            "wasm-session-pool",
            "preflight-client",
        ]),
        offered_capabilities: owned_list(&[
            "Screen",
            "Key",
            "Ui",
            "Line",
            "RocJson",
            "RocGrid",
            "RocCap",
            "RocText",
            "LayoutPure",
            "Qr",
            "Pdf",
            "layout.self",
            "embed.slot",
            "form.present",
            "form.result",
            "form.cancel",
            "time.now",
            "time.tick",
            "random.u64",
            "world.info",
            "clipboard.read",
            "clipboard.write",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the CLI / terminal / line-stdio
/// surface (`cli_terminal` / `roc-stdio`).
#[must_use]
pub fn cli_terminal_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "cli_terminal".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "cli-world-client",
            "terminal-lowerer",
            "stdio-line-driver",
            "preflight-client",
        ]),
        offered_capabilities: owned_list(&[
            "Screen",
            "Key",
            "Term",
            "Ui",
            "Line",
            "RocJson",
            "RocGrid",
            "RocCap",
            "RocText",
            "LayoutPure",
            "Qr",
            "Pdf",
            "layout.self",
            "time.now",
            "time.tick",
            "random.u64",
            "players",
            "players.list",
            "chat.say",
            "chat.history",
            "records.read",
            "kv.get",
            "kv.set",
            "kv.delete",
            "blob.put",
            "blob.get",
            "blob.delete",
            "http.fetch",
            "notify",
            "schedule.at",
            "schedule.cancel",
            "world.info",
            "form.present",
            "form.result",
            "form.cancel",
            "fs.sandbox.read",
            "fs.sandbox.write",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the native TLS Gemini capsule surface
/// (`roc-gemini`, bridged by `id-platform-gemini::preflight::gemini_platform_declaration`).
///
/// Strictly `L1Pure`: offers semantic Gemtext/line rendering and self-layout
/// only — zero `embed.slot`, zero `http.fetch`, zero `fs.sandbox.*`, and zero
/// `layout.inspect.*`.
#[must_use]
pub fn gemini_surface_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-gemini".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "gemini-tls-server",
            "gemtext-lowerer",
            "html-gateway",
            "gemini-curator",
            "preflight-endpoint",
        ]),
        offered_capabilities: owned_list(&["Ui", "Line", "RocJson", "RocText", "layout.self"]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the RFC 1436 Gopher menu surface
/// (`gopher` / `roc-gopher`).
///
/// Strictly `L1Pure`: zero `embed.slot`, zero `http.fetch`, zero
/// `fs.sandbox.*`, and zero `layout.inspect.*`.
#[must_use]
pub fn gopher_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "gopher".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&["gopher-tcp-server", "gopher-menu-lowerer", "html-gateway"]),
        offered_capabilities: owned_list(&["Ui", "Line", "RocJson", "RocText", "layout.self"]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the hosted `/id-world/1` session
/// surface (`world_session` / `roc-world`).
#[must_use]
pub fn world_session_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "world_session".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "world-session-driver",
            "plaza-abi-v1",
            "semantic-renderer",
            "preflight-endpoint",
        ]),
        offered_capabilities: owned_list(&[
            "Screen",
            "Key",
            "Term",
            "Ui",
            "Line",
            "RocJson",
            "RocGrid",
            "RocCap",
            "RocText",
            "LayoutPure",
            "Qr",
            "Pdf",
            "layout.self",
            "embed.slot",
            "time.now",
            "time.tick",
            "random.u64",
            "players",
            "players.list",
            "chat.say",
            "chat.history",
            "records.read",
            "kv.get",
            "kv.set",
            "kv.delete",
            "blob.put",
            "blob.get",
            "blob.delete",
            "http.fetch",
            "notify",
            "schedule.at",
            "schedule.cancel",
            "world.info",
            "form.present",
            "form.result",
            "form.cancel",
            "fs.sandbox.read",
            "fs.sandbox.write",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the Bevy native presenter surface
/// (`bevy` / `id-bevy-presenter`).
///
/// Mirrors the presenter's exact three `DeviceManifest` surfaces (`Screen`,
/// `Key`, `AudioOut`) — no text entry, pointer, or semantic UI layout.
#[must_use]
pub fn bevy_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "bevy".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "bevy-presenter",
            "bevy-bridge",
            "device-manifest-v1",
            "shell-contract-client",
        ]),
        offered_capabilities: owned_list(&["Screen", "Key", "AudioOut"]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the Godot presenter surface
/// (`godot` / `id-godot-presenter`).
///
/// Interactive WebSocket presenter with command input, keyboard forwarding,
/// and semantic action buttons.
#[must_use]
pub fn godot_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "godot".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&["godot-presenter", "ws-sketch-client"]),
        offered_capabilities: owned_list(&["Screen", "Key", "Ui", "Line", "RocText"]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the Android Launchpad / remote surface
/// (`android` / `id-android-launchpad`).
#[must_use]
pub fn android_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "android".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "android-launchpad",
            "android-remote",
            "webview-host",
            "preflight-client",
        ]),
        offered_capabilities: owned_list(&[
            "Screen",
            "Key",
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "layout.self",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the hardware shell surface
/// (`hw_shell` / `id-hw-shell`).
///
/// Mirrors `id-hw-shell::capability_statement()`: wake-on-journal-head
/// presence/head folding plus choice/confirm form submission only. Rich
/// rendering (`Screen`, `AudioOut`) and free text entry (`Key`, `Line`,
/// `RocText`) are explicitly excluded.
#[must_use]
pub fn hw_shell_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "hw_shell".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&["hw-shell-driver", "device-manifest-v1"]),
        offered_capabilities: owned_list(&["form.present", "form.result", "world.info"]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the native desktop Bevy reference
/// shell (`native_desktop` / `id-native-shell`).
///
/// Advertises the shell's verified `CATALOG` capabilities (`Screen`, `Key`,
/// `Ui`, `Line`, `RocJson`, `RocText`, `form.present`, `form.result`).
/// Opt-in client provider `client.file.read` is offered per-session via
/// `provider_offer` when `ID_SHELL_FILE_READ_ROOT` is configured (client-side
/// F13.7 providers are excluded from `PlatformDeclaration::offered_capabilities`).
#[must_use]
pub fn native_desktop_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "native_desktop".to_owned(),
        identity,
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at: None,
        components: owned_list(&[
            "native-shell-bevy",
            "shell-contract-client",
            "semantic-table-renderer",
            "widget-renderer",
            "scene-renderer",
            "audio-renderer",
            "client-file-read-provider",
        ]),
        offered_capabilities: owned_list(&[
            "Screen",
            "Key",
            "Ui",
            "Line",
            "RocJson",
            "RocText",
            "form.present",
            "form.result",
        ]),
        reserved_extensions: reserved_extensions_owned(),
    }
}

/// Construct all built-in surface [`PlatformDeclaration`]s in canonical order.
#[must_use]
pub fn all_builtin_surface_declarations(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> Vec<PlatformDeclaration> {
    BuiltinSurface::ALL
        .iter()
        .map(|surface| surface.declaration(identity, epoch, issued_at))
        .collect()
}

/// Run [`run_core_conformance_kit`] across all built-in surface declarations.
#[must_use]
pub fn verify_all_builtin_surfaces_conformance(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
    registry: &ProviderRegistry,
) -> Vec<ConformanceReport> {
    all_builtin_surface_declarations(identity, epoch, issued_at)
        .iter()
        .map(|decl| run_core_conformance_kit(decl, registry))
        .collect()
}
