//! Native reference shell for `id` — F13.6, design #788
//! (`doc/2026-11-01_design_id788.md`).
//!
//! This crate is the Bevy reference client for the F13.1 shell contract
//! (`pkgs/id/contract/shell-contract.v1.json`). It is a client only: it
//! connects to a world host over the existing session protocol, renders
//! the host's `view` frames, and emits only the client frames the
//! contract already names (`join`, `screen_subscribe`, `input`, `paste`,
//! `resize`, `chat`, `form_result`, `provider_offer`, and
//! `provider_reply`). It adds no frame kinds, needs no host change, and
//! — per the design's WIT decision — no shell frame depends on the guest
//! ABI (F12.8/#1065 is a separate layer a shell never sees).
//!
//! Step 1 (merged, PR #5573) landed the isolated app package, the
//! identity / connection bootstrap, the contract frame builders, and
//! the view fallback rule, with a transcript fixture checked against
//! the machine-readable contract. Step 2 (this code) adds the
//! window/render plugin set, the styled [`render`] model + Bevy UI
//! renderer for validated surfaces, and the [`events`] native
//! input/paste/resize mapping with frame/presentation parity tests,
//! and the live `WorldClient` session loop ([`run_session`]) that
//! feeds the renderer through `render::PresentedView`;
//! `tests/live_session.rs` proves the durable-outcome half of the
//! parity criterion against a live host. The #12657 step-2a scene
//! renderer ([`scene`]) presents validated `scene/1` surfaces as 3D
//! entities beside the text grid; shells without it keep the scene's
//! text projection. The #12657 step-2b audio renderer
//! ([`audio`]) presents validated `audio/1` surfaces as scheduled
//! cue entities beside it; shells without it keep the audio's text
//! projection. The #12657 step-2c widget renderer ([`widget`])
//! presents validated `widget/1` surfaces as placed control
//! entities beside it; shells without it keep the widget document's
//! text projection. The first end-user application surface
//! (#15022, graphical-client design #5782 §3) is the world
//! directory ([`directory`]): the host's public world list ordered
//! pinned/recent/discovered, keyboard navigation into per-world
//! sessions that coexist, and the accessible text table the
//! graphical list renders line for line.
//!
//! Additional public modules cover trusted native form widgets
//! ([`form`], #8938), F13.7 step-4 per-world client provider grants
//! and local audit ([`providers`]), read-only host-data shell
//! commands ([`commands`]), request-scoped readiness projections for
//! saved offline working sets ([`offline_working_set`]), and the
//! local-only Ollama consent boundary for `--suggest-tags`
//! ([`tag_suggestions`]).

pub mod audio;
pub mod commands;
pub mod directory;
pub mod events;
pub mod form;
pub mod offline_working_set;
pub mod providers;
pub mod render;
pub mod scene;
mod session;
pub mod tag_suggestions;
pub mod widget;

pub use providers::{
    CLIENT_FILE_READ_PROVIDER, CLIENT_NOTIFY_PROVIDER, ClientProviderExecutor, FileReadExecutor,
    LocalAuditEntry, LocalBounds, NotifyExecutor, ProviderAdapter, notify_needs_resync,
};
pub use session::{
    ServerUpdate, SessionState, SessionView, join_frame, join_frame_with_module_identity,
    run_session, run_session_with_module_identity, run_session_with_providers,
    run_session_with_providers_and_module_identity, semantic_diff_text,
};

use id::world_presentation::WorldSurface;
use serde_json::{Value, json};

/// Shell-contract name this client speaks (F13.1).
pub const CONTRACT_NAME: &str = "shell";
/// Shell-contract major version implemented by this crate.
pub const CONTRACT_VERSION: u64 = 1;

/// Maximum `paste` payload in bytes (contract v1: `paste.text`).
pub const MAX_PASTE_BYTES: usize = 4096;
/// Maximum `resize` width in columns (contract v1: `resize.width`).
pub const MAX_RESIZE_WIDTH: u16 = 500;
/// Maximum `resize` height in rows (contract v1: `resize.height`).
pub const MAX_RESIZE_HEIGHT: u16 = 200;

/// Why a client frame could not be built within the contract bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Paste text exceeds the contract's per-frame byte bound.
    PasteTooLarge {
        /// Actual UTF-8 byte length of the rejected text.
        bytes: usize,
    },
    /// Resize dimensions fall outside the contract's bounds.
    ResizeOutOfRange {
        /// Requested width in columns.
        width: u16,
        /// Requested height in rows.
        height: u16,
    },
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PasteTooLarge { bytes } => {
                write!(
                    f,
                    "paste of {bytes} bytes exceeds the {MAX_PASTE_BYTES}-byte contract bound"
                )
            }
            Self::ResizeOutOfRange { width, height } => {
                write!(
                    f,
                    "resize {width}x{height} is outside the contract bounds (width 1..={MAX_RESIZE_WIDTH}, height 1..={MAX_RESIZE_HEIGHT})"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// Connection configuration for one shell session.
///
/// The client identity is the CLI's own: the keypair lives in
/// [`id::CLIENT_KEY_FILE`] and is loaded (or created) through
/// [`id::load_or_create_keypair`], so the native shell never mints a
/// second identity or copies CLI key policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellConfig {
    /// World (routing) name to join.
    pub world: String,
    /// Client key file name, relative to the working directory.
    pub key_file: String,
}

impl ShellConfig {
    /// Configuration for `world` using the standard client key file.
    #[must_use]
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
            key_file: id::CLIENT_KEY_FILE.to_string(),
        }
    }
}

/// Load (or create) this client's keypair via the shared `id` helper.
///
/// # Errors
/// Propagates whatever [`id::load_or_create_keypair`] returns when the
/// key file cannot be read or created.
pub async fn load_client_key(config: &ShellConfig) -> anyhow::Result<iroh::SecretKey> {
    id::load_or_create_keypair(&config.key_file).await
}

/// Build the contract `input` frame for raw key bytes.
///
/// Bytes travel hex-encoded in `data_hex`, exactly as the terminal and
/// web shells send them.
#[must_use]
pub fn input_frame(bytes: &[u8]) -> Value {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    json!({ "type": "input", "data_hex": hex })
}

/// Build the contract `paste` frame for clipboard text.
///
/// # Errors
/// [`FrameError::PasteTooLarge`] when `text` exceeds
/// [`MAX_PASTE_BYTES`] UTF-8 bytes; the contract delivers a paste as
/// one bounded durable event, never a stream of input frames.
pub fn paste_frame(text: &str) -> Result<Value, FrameError> {
    if text.len() > MAX_PASTE_BYTES {
        return Err(FrameError::PasteTooLarge { bytes: text.len() });
    }
    Ok(json!({ "type": "paste", "text": text }))
}

/// Build the contract `resize` frame (ephemeral; never journaled).
///
/// # Errors
/// [`FrameError::ResizeOutOfRange`] when a dimension is zero or above
/// the contract maximum.
pub fn resize_frame(width: u16, height: u16) -> Result<Value, FrameError> {
    if width == 0 || width > MAX_RESIZE_WIDTH || height == 0 || height > MAX_RESIZE_HEIGHT {
        return Err(FrameError::ResizeOutOfRange { width, height });
    }
    Ok(json!({ "type": "resize", "width": width, "height": height }))
}

/// Build the contract `chat` frame.
#[must_use]
pub fn chat_frame(text: &str) -> Value {
    json!({ "type": "chat", "text": text })
}

/// Build the join frame for an agent-profile shell (contract revision
/// 11, #6300 section 4.2): the `agent_profile` capability flag advertises
/// that this shell consumes semantic diffs. A host without the revision
/// ignores the flag and serves full views at reduced fidelity with
/// identical authority.
#[must_use]
pub fn agent_join_frame(capability: &str, after: Option<u64>) -> Value {
    json!({
        "type": "join",
        "capability": capability,
        "after": after,
        "agent_profile": true,
    })
}

/// Build the contract `screen_subscribe` frame (agent profile, contract
/// revision 11): subscribe this session to a screen region — `(x, y,
/// width, height)` in cells — and/or semantic event classes. An empty
/// class list means all classes; omitting the list means no event diffs.
#[must_use]
pub fn screen_subscribe_frame(
    region: Option<(u16, u16, u16, u16)>,
    event_classes: Option<&[&str]>,
) -> Value {
    let mut frame = json!({ "type": "screen_subscribe" });
    if let Some((x, y, width, height)) = region {
        frame["region"] = json!({ "x": x, "y": y, "width": width, "height": height });
    }
    if let Some(classes) = event_classes {
        frame["event_classes"] = json!(classes);
    }
    frame
}

/// Build the contract `input` frame carrying a stale-decision token
/// (contract revision 11, #6300 section 4.3): the screen revision the
/// input was decided against. The host applies the input only while
/// that revision is still current.
#[must_use]
pub fn input_frame_with_revision(bytes: &[u8], screen_revision: u64) -> Value {
    let mut frame = input_frame(bytes);
    frame["screen_revision"] = json!(screen_revision);
    frame
}

/// Decide what the presenter shows for one host `view` frame.
///
/// The contract's fallback rule: a shell that has a validated typed
/// `surface` renders it; otherwise it renders the legacy `data` text.
/// Here the surface's own deterministic text projection stands in for
/// the rendered cells until step 2's renderer consumes the surface
/// directly — the projection is escape-free and never interprets
/// guest-provided markup.
#[must_use]
pub fn present(data: &str, surface: Option<&WorldSurface>) -> String {
    match surface {
        Some(surface) => surface.text_projection(),
        None => data.to_string(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id::world_presentation::parse_surface;

    #[test]
    fn input_frame_hex_encodes_bytes() {
        assert_eq!(
            input_frame(b"a\x1b"),
            json!({ "type": "input", "data_hex": "611b" })
        );
        assert_eq!(input_frame(b""), json!({ "type": "input", "data_hex": "" }));
    }

    #[test]
    fn paste_frame_enforces_contract_bound() {
        assert_eq!(
            paste_frame("hello").unwrap(),
            json!({ "type": "paste", "text": "hello" })
        );
        let at_bound = "x".repeat(MAX_PASTE_BYTES);
        assert!(paste_frame(&at_bound).is_ok());
        let over = "x".repeat(MAX_PASTE_BYTES + 1);
        assert_eq!(
            paste_frame(&over),
            Err(FrameError::PasteTooLarge {
                bytes: MAX_PASTE_BYTES + 1
            })
        );
    }

    #[test]
    fn resize_frame_enforces_contract_bounds() {
        assert_eq!(
            resize_frame(80, 24).unwrap(),
            json!({ "type": "resize", "width": 80, "height": 24 })
        );
        assert!(resize_frame(0, 24).is_err());
        assert!(resize_frame(80, 0).is_err());
        assert!(resize_frame(MAX_RESIZE_WIDTH + 1, 24).is_err());
        assert!(resize_frame(80, MAX_RESIZE_HEIGHT + 1).is_err());
        assert!(resize_frame(MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT).is_ok());
    }

    #[test]
    fn present_falls_back_to_data_without_surface() {
        assert_eq!(present("legacy text", None), "legacy text");
    }

    #[test]
    fn present_uses_text_surface_projection() {
        let surface = parse_surface(r#"{"kind":"text","version":1,"lines":["line one"]}"#)
            .unwrap()
            .expect("text surface");
        assert_eq!(present("ignored data", Some(&surface)), "line one");
    }

    #[test]
    fn present_uses_screen_surface_projection() {
        let surface =
            parse_surface(r#"{"kind":"screen","version":1,"width":2,"height":1,"rows":["hi"]}"#)
                .unwrap()
                .expect("screen surface");
        assert_eq!(present("ignored data", Some(&surface)), "hi");
    }

    #[test]
    fn config_uses_cli_client_key_file() {
        let config = ShellConfig::new("some-world");
        assert_eq!(config.key_file, id::CLIENT_KEY_FILE);
        assert_eq!(config.world, "some-world");
    }
}
