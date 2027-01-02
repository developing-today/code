//! SSH presentation for a hosted world.
//!
//! The SSH user names the world (empty for the default world) and the SSH
//! password is the join capability. Keystrokes become `input` frames and each
//! `view` frame repaints the terminal (incrementally for stable raw SSH screens),
//! so an ordinary `ssh` client can play any world that presents a view.
//!
//! ## Input modes
//!
//! Raw keystrokes are the default. Prefixing the username with `cmd:` enters
//! command (line) mode, where each line is parsed as a command instead of
//! forwarded as an input keystroke: `/help`, `/quit`, `/input <hex>`,
//! `/records [prefix]`, `/documents [prefix]` and `/document <name>` (see
//! [`world_command`]). Prefixing the username with `explore:` enters a
//! read-only explore session, the only mode that supports public-key login.
//! See the SSH input-modes decision record.
//!
//! ## Frame transport (F13.2)
//!
//! An `exec` request for [`WORLD_EXEC_COMMAND`] turns the channel into a
//! transport for the shell contract itself: the same length-prefixed JSON
//! frames as the iroh `/id-world/1` stream, byte for byte, so
//! `id world join --via ssh` reaches a world through jump hosts and networks
//! that only pass SSH. The SSH login grants nothing on this channel: as on
//! iroh, the capability or admin secret inside the frames is the only
//! authority, and the frames route themselves with their `world` field.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use futures_lite::StreamExt;
use russh::{
    Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet, Pty,
    keys::{Algorithm, PrivateKey, ssh_key::HashAlg, ssh_key::LineEnding},
    server::{
        Auth, ChannelOpenHandle, Config, Handle, Handler, Msg, Server, Session, VerifiedPublicKey,
    },
};
use serde_json::json;
use tokio::{
    net::TcpListener,
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
};

use crate::directory_auth::Caller;
use crate::directory_view::{
    DirectoryAction, DirectoryOutcome, HELP, Line, parse_line, render_text,
};
use crate::frames::{Decoded, FrameBuffer, encode_frame, mark_binary_frame, unmark_binary_frame};
use crate::world::hex_encode;
use crate::world_hub::{ResolveError, WorldHub};
#[cfg(test)]
use crate::world_session::{
    DocumentError, MAX_DOCUMENT_BYTES, list_public_documents, read_public_document,
};
use crate::world_session::{
    Inbound, SessionConfig, SessionIo, encode_hex, run_session, run_session_with,
};
use crate::world_terminal::{
    DisplayMode, PROBE_QUERIES, PROBE_TIMEOUT, ProbeDemux, ProbeOutcome, TerminalProfile,
    TierPresenter,
};

/// File, beside the other server keys, that holds the SSH host key.
pub const SSH_HOST_KEY_FILE: &str = ".ssh-host-key";

const INPUT_QUEUE: usize = 256;
/// User-name prefix that opens the directory explorer for a world.
const EXPLORE_PREFIX: &str = "explore:";
/// User-name prefix that opens the line-buffered command shell for a world.
const COMMAND_PREFIX: &str = "cmd:";
/// User-name prefix that opens a zero-ESC line-oriented session (`ssh line:<app>@host`).
const LINE_PREFIX: &str = "line:";
const MAX_PACKET_BYTES: u32 = 32 * 1024;
/// The QUIC/`StreamIo` path reaps idle joined sessions on the same
/// posture via `SessionConfig::idle_timeout`, whose default is this
/// same 10 minutes (#15976).
const INACTIVITY_TIMEOUT: Duration = Duration::from_mins(10);
/// Concurrent SSH connections the server accepts; the rest are refused at auth.
const MAX_CONNECTIONS: usize = 64;
/// Pause before a refused shell closes, so guessing costs at least this per connection.
const REFUSED_SHELL_DELAY: Duration = Duration::from_secs(1);
const PROMPT: &str = "id> ";
/// Longest line the explorer keeps; the rest of a longer line is dropped.
const MAX_LINE: usize = 1024;
/// Enter the alternate screen buffer, so a game's repaints stay out of scrollback.
const ALT_SCREEN_ENTER: &str = "\x1b[?1049h";
/// Leave the alternate screen buffer and restore the screen the user came from.
const ALT_SCREEN_LEAVE: &str = "\x1b[?1049l";
/// Hide the text cursor for the length of a cursor-mode session (#14861 D2).
const CURSOR_HIDE: &str = "\x1b[?25l";
/// Show the text cursor again on every exit path of a cursor-mode session.
const CURSOR_SHOW: &str = "\x1b[?25h";
/// Primary-mode session opening: home and erase in the primary buffer (no
/// alternate screen), so the first frame paints over a clean area and the
/// final frame stays in scrollback afterwards (#14861 D2).
const PRIMARY_ENTER: &str = "\x1b[H\x1b[2J";

/// Session-opening display bytes for a raw shell in `mode` (#14861 D2).
/// `Auto` is byte-identical to the pre-mode behaviour; `Text` opens with
/// nothing, because no escape byte may ever be written in that mode.
fn display_enter_bytes(mode: DisplayMode) -> String {
    match mode {
        DisplayMode::Auto => ALT_SCREEN_ENTER.to_owned(),
        DisplayMode::Alternate => format!("{ALT_SCREEN_ENTER}{CURSOR_HIDE}"),
        DisplayMode::Primary => format!("{PRIMARY_ENTER}{CURSOR_HIDE}"),
        DisplayMode::Text => String::new(),
    }
}

/// Session-closing display bytes for a raw shell in `mode`, given the
/// row count of the last frame painted (#14861 D2). `Auto` is
/// byte-identical to the pre-mode behaviour; primary moves the cursor
/// one row below the final frame, which stays on show.
fn display_exit_bytes(mode: DisplayMode, last_frame_rows: usize) -> String {
    match mode {
        DisplayMode::Auto => ALT_SCREEN_LEAVE.to_owned(),
        DisplayMode::Alternate => format!("{ALT_SCREEN_LEAVE}{CURSOR_SHOW}"),
        DisplayMode::Primary => format!("{CURSOR_SHOW}\x1b[{};1H", last_frame_rows + 1),
        DisplayMode::Text => String::new(),
    }
}

/// Environment variable opting an SSH session into terminal BEL (`\x07`) audio
/// cues (`ssh -o SetEnv=ID_AUDIO=bell`).
const SSH_AUDIO_ENV_NAME: &str = "ID_AUDIO";
/// SGR 1006 mouse tracking enable sequence (button + scroll reporting).
const SGR_MOUSE_ENABLE: &str = "\x1b[?1000h\x1b[?1006h";
/// SGR 1006 mouse tracking disable sequence emitted on `leave_display`.
const SGR_MOUSE_DISABLE: &str = "\x1b[?1006l\x1b[?1000l";

/// Parsed SGR 1006 mouse packet (`\x1b[<b;x;yM` press or `\x1b[<b;x;ym` release).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SgrMouseEvent {
    button: u16,
    col: u16,
    row: u16,
    pressed: bool,
}

/// Parse one SGR 1006 mouse escape sequence (`\x1b[<b;x;yM` / `\x1b[<b;x;ym`).
fn parse_sgr_mouse_packet(bytes: &[u8]) -> Option<SgrMouseEvent> {
    let body = bytes.strip_prefix(b"\x1b[<")?;
    let (&last, rest) = body.split_last()?;
    let pressed = match last {
        b'M' => true,
        b'm' => false,
        _ => return None,
    };
    let text = std::str::from_utf8(rest).ok()?;
    let mut parts = text.split(';');
    let button = parts.next()?.parse::<u16>().ok()?;
    let col = parts.next()?.parse::<u16>().ok()?;
    let row = parts.next()?.parse::<u16>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SgrMouseEvent {
        button,
        col,
        row,
        pressed,
    })
}

/// Translate SGR 1006 scroll wheel packets into arrow-key fallback (`\x1b[A`/`\x1b[B`)
/// for keyboard-first apps while preserving other mouse packets and raw bytes.
fn translate_sgr_mouse_input(bytes: &[u8]) -> Vec<u8> {
    if let Some(ev) = parse_sgr_mouse_packet(bytes) {
        if ev.pressed && ev.button == 64 {
            return b"\x1b[A".to_vec();
        }
        if ev.pressed && ev.button == 65 {
            return b"\x1b[B".to_vec();
        }
    }
    bytes.to_vec()
}

/// Negotiate Unicode output for SSH semantic lowering: `DisplayMode::Text`
/// always forces `(ansi: false, unicode: false)`, while interactive sessions
/// inspect `LC_ALL`/`LANG` UTF-8 locale hints and `pty_request` `TERM`.
fn ssh_unicode_enabled(
    display_mode: DisplayMode,
    pty_term: Option<&str>,
    lang: Option<&str>,
    lc_all: Option<&str>,
) -> bool {
    if display_mode == DisplayMode::Text {
        return false;
    }
    let locale = lc_all
        .filter(|v| !v.trim().is_empty())
        .or_else(|| lang.filter(|v| !v.trim().is_empty()));
    if let Some(loc) = locale {
        let lower = loc.to_ascii_lowercase();
        return lower.contains("utf-8") || lower.contains("utf8");
    }
    let term_lower = pty_term.unwrap_or("").trim().to_ascii_lowercase();
    !matches!(term_lower.as_str(), "dumb" | "vt100" | "ascii")
}

/// Return `"\x07"` when `ID_AUDIO=bell` was opted in and the session is not in
/// escape-free `DisplayMode::Text`.
const fn ssh_bell_prefix(audio_bell: bool, display_mode: DisplayMode) -> &'static str {
    if audio_bell && !matches!(display_mode, DisplayMode::Text) {
        "\x07"
    } else {
        ""
    }
}

fn parse_media_blake3(artifact: &str) -> Option<blake3::Hash> {
    let trimmed = artifact.trim();
    let hex = trimmed.strip_prefix("blake3:").unwrap_or(trimmed);
    blake3::Hash::from_hex(hex).ok()
}

struct SingleStillSource<'a> {
    content: blake3::Hash,
    bytes: &'a [u8],
}

impl crate::kitty_still::StillSource for SingleStillSource<'_> {
    fn still_asset(&self, content: &blake3::Hash) -> Option<std::borrow::Cow<'_, [u8]>> {
        (*content == self.content).then_some(std::borrow::Cow::Borrowed(self.bytes))
    }
}

/// Render a [`MediaSurface`] over SSH using Kitty (`present_content_still`) or
/// Sixel (`present_image`) when probed, degrading cleanly to
/// `media.text_projection()` otherwise.
///
/// Video items (`MediaSort::Video`) degrade to a still-frame preview when a
/// decoded image blob is available under their artifact hash, or fall back to
/// their text projection line when streaming video cannot be rendered inline.
fn render_media_surface_with_bytes(
    media: &crate::world_presentation::MediaSurface,
    mut presenter: Option<&mut TierPresenter>,
    fetched: &[(blake3::Hash, Vec<u8>)],
    next_image_id: &mut u32,
    viewport_cells: (u16, u16),
) -> String {
    let mut out = String::new();
    let mut emitted_inline = false;

    if let Some(pres) = presenter.as_deref_mut()
        && (pres.profile().kitty_graphics || pres.profile().sixel_graphics)
    {
        let budget = crate::kitty_still::CellBudget {
            columns: viewport_cells.0.clamp(1, 160),
            rows: viewport_cells.1.saturating_sub(2).clamp(1, 60),
            cell_px: None,
        };
        for item in &media.items {
            if !matches!(
                item.sort,
                crate::world_presentation::MediaSort::Image
                    | crate::world_presentation::MediaSort::Video
            ) {
                continue;
            }
            let Some(hash) = parse_media_blake3(&item.artifact) else {
                continue;
            };
            let Some((_, bytes)) = fetched.iter().find(|(h, _)| *h == hash) else {
                continue;
            };
            let id = std::num::NonZeroU32::new(*next_image_id).unwrap_or(std::num::NonZeroU32::MIN);
            *next_image_id = next_image_id.saturating_add(1).max(1);
            let source = SingleStillSource {
                content: hash,
                bytes,
            };
            if let Ok(Some(seq)) = pres.present_content_still(id, &source, &hash, budget) {
                out.push_str(&seq);
                out.push_str("\r\n");
                emitted_inline = true;
                continue;
            }
            if let Ok(decoded) = image::load_from_memory(bytes) {
                let rgb = decoded.to_rgb8();
                if let Some(seq) = pres.present_image(
                    rgb.as_raw(),
                    rgb.width() as usize,
                    rgb.height() as usize,
                ) {
                    out.push_str(&seq);
                    out.push_str("\r\n");
                    emitted_inline = true;
                }
            }
        }
    }

    let projection = terminal_text(&media.text_projection());
    if emitted_inline {
        out.push_str(&projection);
        out
    } else {
        projection
    }
}

/// Sanitize a single-line SSH label by stripping all C0/C1 control characters
/// and Unicode format/bidi-override characters (`crate::is_format_char`).
fn sanitize_ssh_single_line(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_control() && !crate::is_format_char(*ch))
        .collect()
}

/// Lower a [`SemanticSurface`] to SSH terminal text honoring negotiated `ansi`
/// and `unicode` capabilities (`DisplayMode::Text` passes `ansi = false, unicode = false`).
fn lower_semantic_terminal_ssh(
    surface: &crate::world_presentation::SemanticSurface,
    ansi: bool,
    unicode: bool,
) -> String {
    let mut lines = Vec::new();
    let rule_char = if unicode { "─" } else { "-" };
    let bullet = if unicode { "•" } else { "*" };
    let clean_title = sanitize_ssh_single_line(&surface.title);
    let title = clean_title.trim();
    if !title.is_empty() {
        let width = title.chars().count().clamp(4, 60);
        if ansi {
            lines.push(format!("\x1b[1m{title}\x1b[0m"));
        } else {
            lines.push(title.to_owned());
        }
        lines.push(rule_char.repeat(width));
    }
    let projected = terminal_text(&surface.text_projection());
    for raw_line in projected.lines() {
        let trimmed = raw_line.trim_end();
        if !title.is_empty() && trimmed == title {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            lines.push(format!("{bullet} {rest}"));
        } else {
            lines.push(trimmed.to_owned());
        }
    }
    lines.join("\r\n")
}
/// Input bytes dropped before the session tells the viewer about it.
const INPUT_DROP_NOTICE_BYTES: usize = 1024;
const INPUT_DROP_WARNING_INTERVAL: Duration = Duration::from_secs(1);
/// Largest line the terminal presenter will accept for one form response.
const MAX_FORM_RESPONSE_BYTES: usize = crate::world_caps::MAX_EVENT_BYTES;
/// ALPN for SSH-over-iroh tunnels (F13.3): each bidirectional stream is one
/// raw SSH connection forwarded to the host's own SSH server. The tunnel
/// carries bytes only; SSH authentication happens inside it, unchanged.
pub const SSH_TUNNEL_ALPN: &[u8] = b"/id-ssh-tunnel/1";
/// Concurrent tunnelled connections one iroh connection may open.
const MAX_TUNNEL_STREAMS: usize = 16;

/// Host side of SSH-over-iroh: forwards each tunnel stream to the world SSH
/// server on loopback. Iroh peer identity grants nothing here; the peer
/// still has to authenticate to SSH inside the tunnel.
#[derive(Clone, Debug)]
pub struct SshTunnelProtocol {
    port: Arc<std::sync::OnceLock<u16>>,
}

impl SshTunnelProtocol {
    /// Tunnel to an SSH server already listening on `port`.
    #[must_use]
    pub fn with_port(port: u16) -> Self {
        let cell = std::sync::OnceLock::new();
        let _ = cell.set(port);
        Self {
            port: Arc::new(cell),
        }
    }

    /// Tunnel whose SSH port is bound after the router starts; the returned
    /// cell must be set once the SSH listener exists.
    #[must_use]
    pub fn deferred() -> (Self, Arc<std::sync::OnceLock<u16>>) {
        let cell = Arc::new(std::sync::OnceLock::new());
        (
            Self {
                port: Arc::clone(&cell),
            },
            cell,
        )
    }
}

impl iroh::protocol::ProtocolHandler for SshTunnelProtocol {
    async fn accept(
        &self,
        conn: iroh::endpoint::Connection,
    ) -> Result<(), iroh::protocol::AcceptError> {
        let permits = Arc::new(Semaphore::new(MAX_TUNNEL_STREAMS));
        while let Ok((send, recv)) = conn.accept_bi().await {
            let Some(port) = self.port.get().copied() else {
                continue;
            };
            let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                continue;
            };
            tokio::spawn(async move {
                let _permit = permit;
                let Ok(mut tcp) =
                    tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await
                else {
                    return;
                };
                let mut stream = tokio::io::join(recv, send);
                let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
            });
        }
        Ok(())
    }
}

/// The exec command that carries the frame protocol (shell contract
/// transport `ssh-exec`).
pub const WORLD_EXEC_COMMAND: &str = "id-world/1";
/// Unread frame bytes one exec channel may queue before the host ends its
/// session. The handler must never wait for space (it shares the loop that
/// flushes output), and dropping bytes would corrupt the framing, so a flood
/// ends the session instead.
const MAX_EXEC_BACKLOG: usize = 8 * crate::frames::MAX_FRAME_BYTES;
/// Widest viewport a `resize` frame may name (shell contract v1).
const MAX_VIEWPORT_WIDTH: u32 = 500;
/// Tallest viewport a `resize` frame may name (shell contract v1).
const MAX_VIEWPORT_HEIGHT: u32 = 200;

/// Adapter-local options for the world SSH server.
///
/// Every option defaults to the legacy behavior; an option is a rollout
/// safeguard for the operator, not a capability claim — a session only
/// changes behavior when its own terminal proves support at runtime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SshServeOptions {
    /// Opt raw sessions into `kitty-disambiguate-v1` negotiation (#787
    /// Slice E): on a session whose terminal reported kitty keyboard
    /// support to the F13.4 startup probe, push the disambiguation flag,
    /// verify it took effect, and frame input into complete key tokens.
    /// The operator opts in only for worlds compiled with the extended
    /// Key module (or an equivalent decoder); older compiled guests must
    /// stay on the default, where input keeps its legacy chunk semantics.
    pub kitty_keyboard: bool,
}

/// Serve SSH connections until the listener fails.
pub async fn serve(
    listener: TcpListener,
    hub: WorldHub,
    host_key: PrivateKey,
    blobs: iroh_blobs::api::Store,
) -> std::io::Result<()> {
    serve_with_options(listener, hub, host_key, blobs, SshServeOptions::default()).await
}

/// Serve SSH connections with explicit adapter options, until the
/// listener fails.
pub async fn serve_with_options(
    listener: TcpListener,
    hub: WorldHub,
    host_key: PrivateKey,
    blobs: iroh_blobs::api::Store,
    options: SshServeOptions,
) -> std::io::Result<()> {
    serve_limited(listener, hub, host_key, blobs, MAX_CONNECTIONS, options).await
}

async fn serve_limited(
    listener: TcpListener,
    hub: WorldHub,
    host_key: PrivateKey,
    blobs: iroh_blobs::api::Store,
    max_connections: usize,
    options: SshServeOptions,
) -> std::io::Result<()> {
    let mut config = Config::default();
    config.keys = vec![host_key];
    config.methods = MethodSet::from(&[MethodKind::Password, MethodKind::PublicKey][..]);
    config.maximum_packet_size = MAX_PACKET_BYTES;
    config.inactivity_timeout = Some(INACTIVITY_TIMEOUT);
    let config = Arc::new(config);
    let mut server = SshServer {
        hub,
        blobs,
        connections: Arc::new(Semaphore::new(max_connections)),
        options,
    };
    server.run_on_socket(config, &listener).await
}

/// The fingerprint clients see for the host key, for trust-on-first-use checks.
pub fn host_key_fingerprint(key: &PrivateKey) -> String {
    key.public_key().fingerprint(HashAlg::Sha256).to_string()
}

/// The SSH host key, created on first use and reused on every later start.
///
/// First-run creation races are expected (a service and a CLI starting
/// together): a reader that observes the winner's file mid-write retries
/// the parse for a bounded window instead of failing on a partial PEM,
/// and a creator that loses the `create_new` race reads the winner's key
/// instead of propagating `AlreadyExists`. A file that still does not
/// parse after the deadline is corrupt — it errors and is never
/// regenerated, so a valid key is never replaced on a parse error.
pub async fn load_or_create_host_key(path: &str) -> anyhow::Result<PrivateKey> {
    match tokio::fs::read_to_string(path).await {
        Ok(pem) => parse_host_key_after_creation_race(path, &pem).await,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
            let pem = key.to_openssh(LineEnding::LF)?;
            match crate::store::write_private_file(path, pem.as_bytes()).await {
                Ok(()) => Ok(key),
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) =>
                {
                    // Another first start won the creation race. Keep its
                    // key; never replace a key created after our first read.
                    let pem = tokio::fs::read_to_string(path).await?;
                    parse_host_key_after_creation_race(path, &pem).await
                }
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error.into()),
    }
}

/// Parse a host-key PEM, retrying briefly while a concurrent first start
/// may still be writing the file. `first_pem` is the contents already
/// read; retries re-read the file. Mirrors the 1-second creation-race
/// window of `store::read_key_after_creation_race`, but parse-based: a
/// PEM has no fixed length to wait for. After the deadline the parse
/// error is returned as-is — the file is corrupt, not racing.
async fn parse_host_key_after_creation_race(
    path: &str,
    first_pem: &str,
) -> anyhow::Result<PrivateKey> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(1);
    let mut pem = first_pem.to_owned();
    loop {
        match PrivateKey::from_openssh(pem.as_str()) {
            Ok(key) => return Ok(key),
            Err(error) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(error.into());
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                pem = tokio::fs::read_to_string(path).await?;
            }
        }
    }
}

#[derive(Clone)]
struct SshServer {
    hub: WorldHub,
    blobs: iroh_blobs::api::Store,
    connections: Arc<Semaphore>,
    options: SshServeOptions,
}

impl Server for SshServer {
    type Handler = SshClient;

    fn new_client(&mut self, _peer: Option<SocketAddr>) -> SshClient {
        SshClient {
            hub: self.hub.clone(),
            blobs: self.blobs.clone(),
            permit: Arc::clone(&self.connections).try_acquire_owned().ok(),
            login: None,
            input: None,
            viewport: None,
            pending_resize: Arc::new(Mutex::new(None)),
            display: None,
            pty_term: None,
            lang: None,
            lc_all: None,
            audio_bell: false,
            dropped_input: Arc::new(AtomicUsize::new(0)),
            dropped_input_warnings: DroppedInputWarnings::default(),
            exec: None,
            exec_backlog: Arc::new(AtomicUsize::new(0)),
            options: self.options,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellMode {
    Raw,
    Command,
    /// A raw session that negotiated the text display mode (#14937):
    /// painting is the mode's Tier 3 text presentation, and input is
    /// line oriented, parsed exactly like command mode's lines.
    Text,
}

#[derive(Clone)]
struct Login {
    world: Option<String>,
    capability: String,
    explore: bool,
    command_mode: bool,
    /// The public key the client proved, as hex. Only explorers have one.
    key: Option<String>,
}

struct SshClient {
    hub: WorldHub,
    blobs: iroh_blobs::api::Store,
    permit: Option<OwnedSemaphorePermit>,
    login: Option<Login>,
    input: Option<mpsc::Sender<SshInputFrame>>,
    viewport: Option<(u32, u32)>,
    /// The latest resize that could not be queued. The shell delivers it
    /// after the older queued frames drain; later resizes replace this one.
    pending_resize: Arc<Mutex<Option<(u32, u32)>>>,
    /// The raw `ID_DISPLAY` value the client negotiated before the shell
    /// opened (#14861 D3); validated when the shell is built.
    display: Option<String>,
    /// Terminal type advertised in `pty_request` (e.g. `xterm-256color`, `dumb`).
    pty_term: Option<String>,
    /// Locale values from `env_request` (`LANG` / `LC_ALL`) used to negotiate UTF-8.
    lang: Option<String>,
    lc_all: Option<String>,
    /// Whether the client opted into terminal BEL (`\x07`) via `ID_AUDIO=bell`.
    audio_bell: bool,
    /// Bytes the input queue refused, shared with the shell so the drop is
    /// visible. The handler counts drops for the life of the connection,
    /// including after the shell opens, so the counter must be shared, not
    /// copied, when the shell is constructed.
    dropped_input: Arc<AtomicUsize>,
    /// Rate-limited log aggregation is handler-local; user-visible notices
    /// still use `dropped_input` so the byte count is not reset by logging.
    dropped_input_warnings: DroppedInputWarnings,
    /// Bytes for the frame session on an exec channel, if one runs.
    exec: Option<mpsc::UnboundedSender<Vec<u8>>>,
    /// Bytes queued on `exec` and not yet read by the session.
    exec_backlog: Arc<AtomicUsize>,
    /// Adapter options the server was started with, handed to each shell.
    options: SshServeOptions,
}

#[derive(Debug, PartialEq, Eq)]
enum SshInputFrame {
    Bytes(Vec<u8>),
    Resize(u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputQueueResult {
    Queued,
    Full,
    Closed,
}

/// Try to queue a resize without blocking the russh event loop. Once a resize
/// is pending, coalesce subsequent requests into its slot and reserve the next
/// queue opportunity for the latest viewport.
fn queue_resize(
    input: &mpsc::Sender<SshInputFrame>,
    pending: &Mutex<Option<(u32, u32)>>,
    width: u32,
    height: u32,
) -> bool {
    let mut pending = pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if input.is_closed() {
        *pending = None;
        return false;
    }
    if pending.is_some() {
        *pending = Some((width, height));
        return true;
    }

    match input.try_send(SshInputFrame::Resize(width, height)) {
        Ok(()) => true,
        Err(mpsc::error::TrySendError::Full(_)) => {
            *pending = Some((width, height));
            true
        }
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    }
}

fn queue_input_bytes(
    input: &mpsc::Sender<SshInputFrame>,
    pending: &Mutex<Option<(u32, u32)>>,
    bytes: &[u8],
) -> InputQueueResult {
    let pending_guard = pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if input.is_closed() {
        return InputQueueResult::Closed;
    }
    if pending_guard.is_some() {
        return InputQueueResult::Full;
    }

    match input.try_send(SshInputFrame::Bytes(bytes.to_vec())) {
        Ok(()) => InputQueueResult::Queued,
        Err(mpsc::error::TrySendError::Full(_)) => InputQueueResult::Full,
        Err(mpsc::error::TrySendError::Closed(_)) => InputQueueResult::Closed,
    }
}

fn take_pending_resize(pending: &Mutex<Option<(u32, u32)>>) -> Option<SshInputFrame> {
    pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .map(|(width, height)| SshInputFrame::Resize(width, height))
}

async fn recv_input_frame(
    frames: &mut mpsc::Receiver<SshInputFrame>,
    pending: &Mutex<Option<(u32, u32)>>,
) -> Option<SshInputFrame> {
    if frames.is_empty()
        && let Some(resize) = take_pending_resize(pending)
    {
        return Some(resize);
    }

    frames.recv().await
}

impl Handler for SshClient {
    type Error = russh::Error;

    // The join capability is checked when the shell opens, so every password
    // is accepted here and a wrong one is answered by the world itself.
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, russh::Error> {
        if self.permit.is_none() {
            return Ok(Auth::reject());
        }
        let (world, explore, command_mode) = if let Some(world) = user.strip_prefix(EXPLORE_PREFIX)
        {
            (world, true, false)
        } else if let Some(world) = user
            .strip_prefix(COMMAND_PREFIX)
            .or_else(|| user.strip_prefix(LINE_PREFIX))
        {
            (world, false, true)
        } else {
            (user, false, false)
        };
        self.login = Some(Login {
            world: (!world.is_empty()).then(|| world.to_owned()),
            capability: password.to_owned(),
            explore,
            command_mode,
            key: None,
        });
        Ok(Auth::Accept)
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        public_key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, russh::Error> {
        let Some(world) = user.strip_prefix(EXPLORE_PREFIX) else {
            return Ok(Auth::reject());
        };
        let Some(ed25519) = public_key.public_key.key_data().ed25519() else {
            return Ok(Auth::reject());
        };
        if self.permit.is_none() {
            return Ok(Auth::reject());
        }
        self.login = Some(Login {
            world: (!world.is_empty()).then(|| world.to_owned()),
            capability: String::new(),
            explore: true,
            command_mode: false,
            key: Some(hex_encode(&ed25519.0)),
        });
        Ok(Auth::Accept)
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        _channel: Channel<Msg>,
        _host_to_connect: &str,
        _port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        reply
            .reject(ChannelOpenFailure::AdministrativelyProhibited)
            .await;
        Ok(())
    }

    async fn channel_open_x11(
        &mut self,
        _channel: Channel<Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        reply
            .reject(ChannelOpenFailure::AdministrativelyProhibited)
            .await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        // The frame protocol is the only command, and one session (shell or
        // frames) runs per connection.
        if data != WORLD_EXEC_COMMAND.as_bytes()
            || self.login.is_none()
            || self.input.is_some()
            || self.exec.is_some()
        {
            return session.channel_failure(channel);
        }
        let (exec, bytes) = mpsc::unbounded_channel();
        self.exec = Some(exec);
        session.channel_success(channel)?;
        let mut io = SshFrameIo {
            handle: session.handle(),
            channel,
            bytes,
            buffer: FrameBuffer::default(),
            backlog: Arc::clone(&self.exec_backlog),
        };
        let hub = self.hub.clone();
        let documents_store = self.blobs.clone();
        tokio::spawn(async move {
            let config = SessionConfig {
                documents_store: Some(documents_store),
                ..SessionConfig::default()
            };
            run_session_with(&hub, &mut io, config).await;
            let _ = io.handle.eof(channel).await;
            let _ = io.handle.close(channel).await;
        });
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        _name: &str,
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        session.channel_failure(channel)
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        self.pty_term = Some(term.to_owned());
        self.viewport = Some((col_width, row_height));
        session.channel_success(channel)
    }

    async fn env_request(
        &mut self,
        channel: ChannelId,
        variable_name: &str,
        variable_value: &str,
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        // Negotiated SSH environment variables:
        // - `ID_DISPLAY` (#14861 D3): display mode (`auto`/`alternate`/`primary`/`text`)
        // - `ID_AUDIO`: `bell` opts into terminal BEL (`\x07`) on AudioSurface/notifications
        // - `LANG` / `LC_ALL`: UTF-8 locale hint for semantic terminal lowering
        // All other variables are rejected.
        match variable_name {
            DisplayMode::ENV_NAME => {
                self.display = Some(variable_value.to_owned());
                session.channel_success(channel)
            }
            SSH_AUDIO_ENV_NAME => {
                self.audio_bell = variable_value.trim().eq_ignore_ascii_case("bell");
                session.channel_success(channel)
            }
            "LANG" => {
                self.lang = Some(variable_value.to_owned());
                session.channel_success(channel)
            }
            "LC_ALL" => {
                self.lc_all = Some(variable_value.to_owned());
                session.channel_success(channel)
            }
            _ => session.channel_failure(channel),
        }
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        self.viewport = Some((col_width, row_height));
        if !self.login.as_ref().is_some_and(|login| login.explore) {
            if let Some(input) = &self.input {
                if !queue_resize(input, &self.pending_resize, col_width, row_height) {
                    self.input = None;
                }
            }
        }
        session.channel_success(channel)
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), russh::Error> {
        let Some(login) = self
            .login
            .as_ref()
            .filter(|_| self.input.is_none() && self.exec.is_none())
        else {
            return session.channel_failure(channel);
        };
        if login.explore {
            let explorer = Explorer::new(self.hub.clone(), login, &login.capability);
            let (input, bytes) = mpsc::channel(INPUT_QUEUE);
            self.input = Some(input);
            let handle = session.handle();
            session.channel_success(channel)?;
            let dropped_input = Arc::clone(&self.dropped_input);
            tokio::spawn(run_explorer(
                explorer,
                handle,
                channel,
                bytes,
                dropped_input,
            ));
            return Ok(());
        }
        // The negotiated display mode (#14861 D2/D3). Command mode is
        // line oriented and ignores ID_DISPLAY entirely. An unknown
        // value refuses the join with a one-line message naming the
        // four values, rather than guessing a mode the player did not
        // ask for; the client's value is not echoed back.
        let display_mode = if login.command_mode {
            DisplayMode::Auto
        } else {
            match self.display.as_deref().map(DisplayMode::parse) {
                None => DisplayMode::Auto,
                Some(Some(mode)) => mode,
                Some(None) => {
                    session.channel_success(channel)?;
                    let handle = session.handle();
                    let message = format!(
                        "world: {env} must be one of: auto, alternate, primary, text\r\n",
                        env = DisplayMode::ENV_NAME
                    );
                    tokio::spawn(async move {
                        let _ = handle.data(channel, message.into_bytes()).await;
                        let _ = handle.close(channel).await;
                    });
                    return Ok(());
                }
            }
        };
        let module_login = login.clone();
        session.channel_success(channel)?;

        let (input, frames) = mpsc::channel(INPUT_QUEUE);
        let first_resize = self.viewport.take();
        // A raw shell behind a PTY owns a terminal to probe. Command mode is
        // line oriented, and an exec channel or PTY-less client gets no probe:
        // its bytes must keep the existing JSON-lines behavior.
        let probe_tty = first_resize.is_some() && !login.command_mode;
        self.input = Some(input);
        let mode = if login.command_mode {
            ShellMode::Command
        } else if display_mode == DisplayMode::Text {
            ShellMode::Text
        } else {
            ShellMode::Raw
        };
        let unicode = ssh_unicode_enabled(
            display_mode,
            self.pty_term.as_deref(),
            self.lang.as_deref(),
            self.lc_all.as_deref(),
        );
        let viewport_cells = first_resize.map_or((80, 24), |(w, h)| {
            (
                u16::try_from(w.clamp(1, 500)).unwrap_or(80),
                u16::try_from(h.clamp(1, 200)).unwrap_or(24),
            )
        });
        let mut io = SshIo {
            handle: session.handle(),
            channel,
            frames,
            pending_resize: Arc::clone(&self.pending_resize),
            blobs: self.blobs.clone(),
            first: None,
            first_resize,
            capability: login.capability.clone(),
            mode,
            display_mode,
            display_entered: false,
            last_frame_rows: 0,
            last_error: None,
            dropped_input: Arc::clone(&self.dropped_input),
            lines: WorldLineBuffer::default(),
            commands: VecDeque::new(),
            records_prefix: None,
            records_drained: 0,
            records_after: None,
            documents_prefix: None,
            documents_names: Vec::new(),
            documents_drained: 0,
            documents_after: None,
            errored: false,
            previous_screen: None,
            probe_tty,
            probe: None,
            probe_outcome: None,
            kitty_opt_in: self.options.kitty_keyboard,
            kitty: kitty::KittyKeyboard::new(),
            kitty_drop_baseline: 0,
            kitty_verify_deadline: None,
            // A text session may never emit an escape byte, so its
            // Tier 3 presenter exists from the first frame instead of
            // waiting for the probe to close; when the probe window
            // closes it is replaced by the probed profile's presenter
            // (still Tier 3 under the mode rule).
            presenter: if display_mode == DisplayMode::Text {
                Some(TierPresenter::for_mode(
                    TerminalProfile::default(),
                    display_mode,
                ))
            } else {
                None
            },
            unicode,
            audio_bell: self.audio_bell,
            mouse_sgr_enabled: false,
            next_media_image_id: 1,
            viewport_cells,
            active_form: None,
            form_line: Vec::new(),
            form_backlog: VecDeque::new(),
            form_after_cr: false,
            form_echo_pending: Vec::new(),
            discarding_form_line: false,
            closed_form: None,
            retry_form_token: None,
            pending_form_answer: None,
        };
        let hub = self.hub.clone();
        tokio::spawn(async move {
            let config = SessionConfig {
                documents_store: Some(io.blobs.clone()),
                ..SessionConfig::default()
            };
            let module = active_module(&hub, &module_login).await;
            io.first = Some(join_frame(&module_login, &module));
            io.enter_display().await;
            io.start_terminal_probe().await;
            run_session_with(&hub, &mut io, config).await;
            io.restore_kitty_keyboard().await;
            if io.errored {
                tokio::time::sleep(REFUSED_SHELL_DELAY).await;
            }
            io.leave_display().await;
            let _ = io.handle.close(channel).await;
        });
        Ok(())
    }

    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        if let Some(exec) = &self.exec {
            let queued = self.exec_backlog.fetch_add(data.len(), Ordering::Relaxed) + data.len();
            if queued > MAX_EXEC_BACKLOG || exec.send(data.to_vec()).is_err() {
                tracing::warn!(
                    "world ssh exec backlog over {MAX_EXEC_BACKLOG} bytes; ending session"
                );
                self.exec = None;
            }
            return Ok(());
        }
        let Some(input) = &self.input else {
            return Ok(());
        };
        // Never wait for queue space: this handler runs on the same loop that
        // flushes the world's output, so waiting here could deadlock.
        match queue_input_bytes(input, &self.pending_resize, data) {
            InputQueueResult::Queued => {}
            InputQueueResult::Full => {
                // The handler shares the loop that flushes output, so it must
                // not wait for queue space. Count every refused byte for the
                // viewer; warning output is aggregated by time below.
                record_dropped_input(&self.dropped_input, data.len());
                if let Some(warning) = self
                    .dropped_input_warnings
                    .record(data.len(), Instant::now())
                {
                    log_dropped_input_warning(warning);
                }
            }
            InputQueueResult::Closed => self.input = None,
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        if let Some(warning) = self.dropped_input_warnings.flush(Instant::now()) {
            log_dropped_input_warning(warning);
        }
        self.input = None;
        self.exec = None;
        Ok(())
    }

    async fn channel_close(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), russh::Error> {
        if let Some(warning) = self.dropped_input_warnings.flush(Instant::now()) {
            log_dropped_input_warning(warning);
        }
        self.input = None;
        self.exec = None;
        Ok(())
    }
}

/// The session frame one raw terminal event becomes: keystrokes are
/// `input`, a window change is `resize` (shell contract, joined phase).
fn raw_frame(input: &SshInputFrame) -> String {
    match input {
        SshInputFrame::Bytes(bytes) => {
            json!({ "type": "input", "data_hex": encode_hex(bytes) }).to_string()
        }
        // A terminal outside the contract's viewport bounds still gets a
        // view: it is clamped instead of refused.
        SshInputFrame::Resize(width, height) => json!({
            "type": "resize",
            "width": (*width).clamp(1, MAX_VIEWPORT_WIDTH),
            "height": (*height).clamp(1, MAX_VIEWPORT_HEIGHT),
        })
        .to_string(),
    }
}

/// The session frame a command-mode line sends, or `None` for the commands
/// the shell answers itself (`/help`, `/logs`, `/documents`, ...).
fn command_frame(command: &WorldCommand, capability: &str) -> Option<String> {
    let frame = match command {
        WorldCommand::Chat(text) => json!({ "type": "chat", "text": text }),
        WorldCommand::Input(data_hex) => json!({ "type": "input", "data_hex": data_hex }),
        WorldCommand::Records { prefix } => json!({
            "type": "records", "capability": capability, "prefix": prefix, "after": null
        }),
        WorldCommand::RecordsContinue { prefix, after } => json!({
            "type": "records", "capability": capability, "prefix": prefix, "after": after
        }),
        WorldCommand::Documents { prefix } => json!({
            "type": "documents", "capability": capability, "prefix": prefix, "after": null
        }),
        WorldCommand::DocumentsContinue { prefix, after } => json!({
            "type": "documents", "capability": capability, "prefix": prefix, "after": after
        }),
        WorldCommand::Document(name) => json!({
            "type": "document", "capability": capability, "name": name
        }),
        WorldCommand::Stats => json!({ "type": "info", "capability": capability }),
        WorldCommand::Caps => json!({ "type": "caps", "capability": capability }),
        WorldCommand::Logs { .. }
        | WorldCommand::Anchor { .. }
        | WorldCommand::AnchorConfirm { .. }
        | WorldCommand::AnchorList
        | WorldCommand::Talk { .. }
        | WorldCommand::Anchors { .. }
        | WorldCommand::Resolve { .. }
        | WorldCommand::Queue
        | WorldCommand::Flush
        | WorldCommand::Help
        | WorldCommand::Message(_)
        | WorldCommand::Quit => return None,
    };
    Some(frame.to_string())
}

fn join_frame(login: &Login, module: &ActiveModule) -> String {
    let mut join = json!({ "type": "join", "capability": login.capability });
    if let Some(world) = &login.world {
        join["world"] = json!(world);
    }
    if let Some(hash) = &module.hash {
        join["expected_module_hash"] = json!(hash);
    }
    if let Some(identity) = &module.release_identity {
        join["expected_release_identity"] = json!(identity);
    }
    join.to_string()
}

/// The module identity a terminal shell's join is bound to (#19253).
#[derive(Debug, Default)]
struct ActiveModule {
    hash: Option<String>,
    release_identity: Option<String>,
}

/// Read the module the login's world runs as its capability sees it.
///
/// A terminal cannot verify a signed release itself, so the gateway binds
/// the join to the module active when the shell opens. Admission compares
/// both values in the world's actor, so an install that lands between this
/// read and the join still refuses it. A world this capability cannot read
/// yields no identity, and the join is refused as before.
async fn active_module(hub: &WorldHub, login: &Login) -> ActiveModule {
    let Ok(lease) = hub.lease(login.world.as_deref(), None).await else {
        return ActiveModule::default();
    };
    let token = crate::world::JoinCapability::from_wire(login.capability.clone());
    let Ok(snapshot) = lease.service().world().snapshot(token).await else {
        return ActiveModule::default();
    };
    let release_identity = match snapshot.active_module_provenance.as_ref() {
        Some(crate::world::ModuleProvenance::Bundle(bundle)) => bundle
            .release_manifest
            .as_deref()
            .map(crate::program_bundle::release_manifest_identity),
        _ => None,
    };
    ActiveModule {
        hash: snapshot.active_module_hash,
        release_identity,
    }
}

/// [`SessionIo`] for the frame protocol on an exec channel: the same
/// envelope as the iroh stream, reassembled from the channel's data packets.
struct SshFrameIo {
    handle: Handle,
    channel: ChannelId,
    bytes: mpsc::UnboundedReceiver<Vec<u8>>,
    buffer: FrameBuffer,
    backlog: Arc<AtomicUsize>,
}

impl SessionIo for SshFrameIo {
    // Cancel-safe: state changes only after a chunk has been received.
    async fn recv(&mut self) -> Inbound {
        loop {
            match self.buffer.next_frame() {
                Some(Decoded::Frame(body)) => {
                    if let Some(payload) = unmark_binary_frame(&body) {
                        return Inbound::Bytes(payload.to_vec());
                    }
                    return String::from_utf8(body).map_or(Inbound::Unsupported, Inbound::Text);
                }
                // As on iroh, an oversized length ends the stream unread.
                Some(Decoded::Oversized) => return Inbound::Closed,
                None => {}
            }
            let Some(chunk) = self.bytes.recv().await else {
                return Inbound::Closed;
            };
            self.backlog.fetch_sub(chunk.len(), Ordering::Relaxed);
            self.buffer.push(&chunk);
        }
    }

    async fn send(&mut self, frame: String) -> bool {
        match encode_frame(frame.as_bytes()) {
            Ok(bytes) => self.handle.data(self.channel, bytes).await.is_ok(),
            Err(_) => false,
        }
    }

    fn supports_bytes(&self) -> bool {
        true
    }

    async fn send_bytes(&mut self, frame: Vec<u8>) -> bool {
        // Same envelope as a text frame; the body carries the binary
        // marker so the peer's reader reports it as bytes.
        match encode_frame(&mark_binary_frame(&frame)) {
            Ok(bytes) => self.handle.data(self.channel, bytes).await.is_ok(),
            Err(_) => false,
        }
    }
}

/// [`SessionIo`] for one SSH shell: the join frame first, then terminal lines
/// as chat/command frames, and terminal output for each view or record page.
struct SshIo {
    handle: Handle,
    channel: ChannelId,
    frames: mpsc::Receiver<SshInputFrame>,
    pending_resize: Arc<Mutex<Option<(u32, u32)>>>,
    blobs: iroh_blobs::api::Store,
    first: Option<String>,
    first_resize: Option<(u32, u32)>,
    capability: String,
    mode: ShellMode,
    /// The display mode this session negotiated (#14861 D2/D3); `Auto`
    /// for command mode and for raw sessions that did not ask.
    display_mode: DisplayMode,
    /// Whether the enter framing has actually been written to the channel.
    display_entered: bool,
    /// Rows in the last frame this session painted; primary mode moves
    /// the cursor one row below it on exit.
    last_frame_rows: usize,
    /// The last error message, re-sent after the display framing is undone.
    last_error: Option<String>,
    /// Bytes the input queue refused, shared with the russh handler: drops
    /// counted after the shell opens are exactly the ones this session must
    /// report, so the shell reads the live counter, not a snapshot.
    dropped_input: Arc<AtomicUsize>,
    lines: WorldLineBuffer,
    commands: VecDeque<WorldCommand>,
    /// `Some(prefix)` while draining records pages from a `/records` command.
    records_prefix: Option<Option<String>>,
    /// Cumulative bytes already rendered for the current `/records` drain, so a
    /// large world's records are bounded across pages, not just per page.
    records_drained: usize,
    /// Cursor that produced the in-flight records page (`None` before the
    /// first page, whose request sends `after: null`); the page's
    /// `next_after` must strictly advance past it (#6615).
    records_after: Option<String>,
    /// `Some(prefix)` while draining documents pages from a `/documents` command.
    documents_prefix: Option<Option<String>>,
    /// Names accumulated across the pages of the current `/documents` drain.
    documents_names: Vec<String>,
    /// Cumulative name bytes for the current drain, against the list caps.
    documents_drained: usize,
    /// Cursor that produced the in-flight documents page.
    documents_after: Option<String>,
    errored: bool,
    /// Last screen successfully written to this shell's terminal. A missing
    /// value forces the next screen view to repaint the whole terminal.
    previous_screen: Option<crate::world_presentation::ScreenSurface>,
    /// Whether this session owns an interactive PTY, so a startup terminal
    /// probe is allowed. False for exec channels and PTY-less callers.
    probe_tty: bool,
    /// Bounded startup probe state while the reply window is open.
    probe: Option<SshProbe>,
    /// The probe's outcome, retained when its window closed so the raw
    /// input path can act on the detected kitty keyboard support after
    /// the held pre-activation bytes have drained (Slice E of #787).
    probe_outcome: Option<ProbeOutcome>,
    /// Server opt-in for kitty keyboard negotiation (#787 Slice E). Raw
    /// sessions only; command and explorer sessions never negotiate.
    kitty_opt_in: bool,
    /// Kitty activation state for this connection (#787 Slice E).
    kitty: kitty::KittyKeyboard,
    /// Dropped-input counter value when kitty verification began; growth
    /// past it while engaged means the transport lost bytes the assembler
    /// never saw, which is fatal to the active stream.
    kitty_drop_baseline: usize,
    /// Absolute deadline for the outstanding kitty flags verification.
    kitty_verify_deadline: Option<tokio::time::Instant>,
    /// Tier presenter selected when the startup probe closed (F13.4).
    /// Absent until then, and for callers that never probed: those keep
    /// the pre-F13.4 rendering path exactly.
    presenter: Option<TierPresenter>,
    /// Negotiated UTF-8 / Unicode output capability (`false` in `DisplayMode::Text`).
    unicode: bool,
    /// Client opted into terminal BEL (`\x07`) via `ID_AUDIO=bell`.
    audio_bell: bool,
    /// Whether SGR 1006 mouse tracking (`\x1b[?1000h\x1b[?1006h`) is active.
    mouse_sgr_enabled: bool,
    /// Monotonic image id allocator for Kitty graphics stills.
    next_media_image_id: u32,
    /// Current terminal viewport in cells `(columns, rows)`.
    viewport_cells: (u16, u16),
    /// Form view the terminal is currently collecting a response for.
    active_form: Option<crate::world_presentation::FormSurface>,
    /// Bounded line being entered for the active form.
    form_line: Vec<u8>,
    /// Bytes following the current form line in already-received SSH packets.
    form_backlog: VecDeque<u8>,
    /// Whether a CR terminator was consumed, so a following LF is swallowed.
    form_after_cr: bool,
    /// At most the incomplete UTF-8 scalar currently waiting to be echoed.
    form_echo_pending: Vec<u8>,
    /// Ignore the remainder of an invalid or oversized answer through its terminator.
    discarding_form_line: bool,
    /// Last closed form presentation and all token aliases; stale redraws must not reactivate it.
    closed_form: Option<(String, Vec<String>)>,
    /// A retry token issued by the host, paired with the token on the stale view.
    retry_form_token: Option<(String, String, String)>,
    /// Encoded answer retained across cancellation of `recv` while echoing input.
    pending_form_answer: Option<String>,
}

/// One unit of raw input read while kitty framing is engaged (#787
/// Slice E): a complete key token (or, just after a fallback, one legacy
/// chunk), a resize, or the end of the stream.
enum KittyRead {
    Token(Vec<u8>),
    Resize(SshInputFrame),
    Closed,
}

/// The one startup probe window of a raw SSH session.
#[derive(Debug)]
struct SshProbe {
    demux: ProbeDemux,
    deadline: tokio::time::Instant,
}

/// The notice shown to a viewer once [`INPUT_DROP_NOTICE_BYTES`] input bytes
/// were refused. Empty below that threshold, so a drop here and there stays
/// quiet and only a sustained loss is reported.
fn dropped_input_notice(bytes: usize) -> Option<String> {
    (bytes >= INPUT_DROP_NOTICE_BYTES).then(|| {
        format!("\r\n[-- input dropped: {bytes} bytes refused by the SSH input queue --]\r\n")
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DroppedInputWarning {
    bytes: u128,
    total_bytes: u128,
}

/// Accumulates queue-full bytes and emits at most one warning per interval.
/// The final flush reports any remainder so emitted byte totals stay exact.
#[derive(Debug, Default)]
struct DroppedInputWarnings {
    pending_bytes: u128,
    total_bytes: u128,
    last_warning_at: Option<Instant>,
}

impl DroppedInputWarnings {
    fn record(&mut self, bytes: usize, now: Instant) -> Option<DroppedInputWarning> {
        self.pending_bytes += bytes as u128;
        self.total_bytes += bytes as u128;
        let may_warn = match self.last_warning_at {
            None => true,
            Some(last) => now.saturating_duration_since(last) >= INPUT_DROP_WARNING_INTERVAL,
        };
        if may_warn { self.emit(now) } else { None }
    }

    fn flush(&mut self, now: Instant) -> Option<DroppedInputWarning> {
        self.emit(now)
    }

    fn emit(&mut self, now: Instant) -> Option<DroppedInputWarning> {
        if self.pending_bytes == 0 {
            return None;
        }
        self.last_warning_at = Some(now);
        Some(DroppedInputWarning {
            bytes: std::mem::take(&mut self.pending_bytes),
            total_bytes: self.total_bytes,
        })
    }
}

fn log_dropped_input_warning(warning: DroppedInputWarning) {
    tracing::warn!(
        "world ssh input queue full; dropped {} bytes ({} total; warning rate-limited)",
        warning.bytes,
        warning.total_bytes
    );
}

/// Count bytes the input queue refused on the counter shared between the
/// russh handler and the session I/O; returns the new total.
fn record_dropped_input(counter: &AtomicUsize, bytes: usize) -> usize {
    counter.fetch_add(bytes, Ordering::Relaxed) + bytes
}

/// Claim the pending dropped-input notice, if the shared counter has reached
/// [`INPUT_DROP_NOTICE_BYTES`]. Claiming subtracts only the observed bytes,
/// so drops counted while the notice is being handed to the viewer stay
/// counted for the next one. If the notice cannot be delivered, the caller
/// adds the claimed bytes back with `fetch_add`, so claimed drops are reset
/// only once the notice has actually reached the viewer: they are neither
/// double-counted nor lost between frames.
fn claim_dropped_input_notice(counter: &AtomicUsize) -> Option<(usize, String)> {
    let bytes = counter.load(Ordering::Relaxed);
    let notice = dropped_input_notice(bytes)?;
    counter.fetch_sub(bytes, Ordering::Relaxed);
    Some((bytes, notice))
}

/// Prepend the pending dropped-input notice to the explorer's next output,
/// claiming it from the shared counter. Returns the claimed byte count so
/// the caller can restore it with `fetch_add` if the output write fails —
/// the same reset-only-on-delivery rule as [`SshIo::send`]. Below the
/// threshold the output is left untouched and the drops stay counted.
fn prepend_dropped_input_notice(counter: &AtomicUsize, out: &mut Vec<u8>) -> Option<usize> {
    let (bytes, notice) = claim_dropped_input_notice(counter)?;
    let mut combined = notice.into_bytes();
    combined.append(out);
    *out = combined;
    Some(bytes)
}

mod client;
mod explorer;
mod form_io;
mod form_prompt;
mod kitty;

pub use client::{HostKeyCheck, HostKeyTrust, SshConnection, SshTarget, connect_frames};
use explorer::{
    Explorer, MAX_DOCUMENT_LIST_BYTES, MAX_DOCUMENT_LIST_ITEMS, MAX_RECORDS_TERMINAL_BYTES,
    MAX_RECORDS_TOTAL_BYTES, RecordsCursor, WorldCommand, WorldLineBuffer, records_cursor,
    render_documents_listing, render_records_value,
};
#[cfg(test)]
use explorer::{render_records, world_command};
use form_io::{
    FormBytes, FormInputProgress, consume_form_input, discard_form_input_line,
    discard_form_lf_after_cr, form_closed_aliases, form_retry_alias, form_view_is_unchanged,
    recv_bytes_through_probe, take_pending_form_answer,
};
use form_prompt::{terminal_form_answer_frame, terminal_form_input_manifest, terminal_form_prompt};

impl SshIo {
    async fn recv_input(&mut self) -> Option<SshInputFrame> {
        recv_input_frame(&mut self.frames, &self.pending_resize).await
    }

    /// Remember every token that may still appear in a guest's stale view.
    fn remember_closed_form(&mut self) {
        let Some((form_id, current_token)) = self.active_form.as_ref().and_then(|form| {
            form.presentation_token
                .as_ref()
                .map(|token| (form.form_id.clone(), token.clone()))
        }) else {
            return;
        };
        let aliases = form_closed_aliases(&form_id, &current_token, self.retry_form_token.as_ref());
        self.closed_form = Some((form_id, aliases));
    }

    /// Discard an invalid form-line suffix without turning it into a new answer.
    async fn discard_invalid_form_suffix(&mut self) -> Option<Inbound> {
        loop {
            if discard_form_input_line(&mut self.form_backlog, &mut self.form_after_cr) {
                self.discarding_form_line = false;
                return None;
            }
            match self.recv_form_bytes().await {
                FormBytes::Bytes(bytes) => self.form_backlog.extend(bytes),
                FormBytes::Resize(resize) => {
                    self.previous_screen = None;
                    return Some(Inbound::Text(raw_frame(&resize)));
                }
                FormBytes::Closed => return Some(Inbound::Closed),
            }
        }
    }

    /// Swallow a CR's optional LF before routing post-form bytes as world input.
    async fn clear_pending_form_lf(&mut self) -> Option<Inbound> {
        loop {
            if discard_form_lf_after_cr(&mut self.form_backlog, &mut self.form_after_cr) {
                return None;
            }
            match self.recv_form_bytes().await {
                FormBytes::Bytes(bytes) => self.form_backlog.extend(bytes),
                FormBytes::Resize(resize) => {
                    self.previous_screen = None;
                    return Some(Inbound::Text(raw_frame(&resize)));
                }
                FormBytes::Closed => return Some(Inbound::Closed),
            }
        }
    }

    /// Encode one complete form answer; malformed JSON stays local to the SSH prompt.
    fn form_answer_frame(&self, line: &str) -> Result<String, String> {
        let form = self
            .active_form
            .as_ref()
            .ok_or_else(|| "no form is active".to_owned())?;
        terminal_form_answer_frame(form, line)
    }

    /// Collect one bounded UTF-8 answer, echo edits, and retain packet bytes after its newline.
    async fn recv_form_answer(&mut self) -> Inbound {
        loop {
            if self.discarding_form_line {
                if let Some(inbound) = self.discard_invalid_form_suffix().await {
                    return inbound;
                }
                continue;
            }
            if self.form_backlog.is_empty() {
                match self.recv_form_bytes().await {
                    FormBytes::Bytes(bytes) => self.form_backlog.extend(bytes),
                    FormBytes::Resize(resize) => {
                        self.previous_screen = None;
                        return Inbound::Text(raw_frame(&resize));
                    }
                    FormBytes::Closed => return Inbound::Closed,
                }
            }
            let progress = consume_form_input(
                &mut self.form_backlog,
                &mut self.form_line,
                &mut self.form_after_cr,
                &mut self.form_echo_pending,
            );
            let (answer, invalid, echo) = match progress {
                FormInputProgress::Pending { echo } => (None, None, echo),
                FormInputProgress::Complete { line, echo } => (Some(line), None, echo),
                FormInputProgress::Invalid { message, echo } => (None, Some(message), echo),
            };
            if invalid.is_some() {
                self.discarding_form_line = true;
            }
            let mut answer_error = None;
            if let Some(answer) = answer {
                match String::from_utf8(answer)
                    .map_err(|_| "form response must be UTF-8".to_owned())
                    .and_then(|line| self.form_answer_frame(&line))
                {
                    Ok(frame) => self.pending_form_answer = Some(frame),
                    Err(message) => answer_error = Some(message),
                }
            }
            if !echo.is_empty() && self.handle.data(self.channel, echo).await.is_err() {
                return Inbound::Closed;
            }
            if let Some(frame) = self.pending_form_answer.take() {
                return Inbound::Text(frame);
            }
            if let Some(message) = invalid {
                let prompt = self
                    .active_form
                    .as_ref()
                    .map_or_else(String::new, terminal_form_prompt);
                if self
                    .handle
                    .data(
                        self.channel,
                        terminal_text(&format!("\r\n{message}\r\n{prompt}")),
                    )
                    .await
                    .is_err()
                {
                    return Inbound::Closed;
                }
                continue;
            }
            if let Some(message) = answer_error {
                let prompt = self
                    .active_form
                    .as_ref()
                    .map_or_else(String::new, terminal_form_prompt);
                if self
                    .handle
                    .data(
                        self.channel,
                        terminal_text(&format!("\r\n{message}\r\n{prompt}")),
                    )
                    .await
                    .is_err()
                {
                    return Inbound::Closed;
                }
            }
        }
    }

    /// Frame the session's display before the first session frame, per
    /// the negotiated mode (#14861 D2): the alternate modes enter the
    /// alternate screen (an explicit alternate also hides the cursor),
    /// primary homes and erases in the primary buffer and hides the
    /// cursor, and text writes nothing at all. Command mode writes
    /// nothing in any mode.
    async fn enter_display(&mut self) {
        if self.display_entered || matches!(self.mode, ShellMode::Command) {
            return;
        }
        let enter = display_enter_bytes(self.display_mode);
        if enter.is_empty() {
            return;
        }
        if self.handle.data(self.channel, enter).await.is_ok() {
            self.display_entered = true;
        }
    }

    /// Undo the display framing on every exit path and re-send the last
    /// error after the framing bytes, so a refused join stays readable
    /// (#14861 D2): alternate leaves its buffer (and shows the cursor it
    /// hid), primary shows the cursor and moves it below the final
    /// frame, which stays on show, and text has nothing to restore.
    async fn leave_display(&mut self) {
        // Restore presenter modes (synchronized output + SGR 1006 mouse) on
        // every exit path, before the display framing itself is undone (F13.4).
        let mut restore = String::new();
        if self.mouse_sgr_enabled {
            restore.push_str(SGR_MOUSE_DISABLE);
            self.mouse_sgr_enabled = false;
        }
        if let Some(presenter) = self.presenter.as_mut() {
            restore.push_str(&presenter.finish());
        }
        if !self.display_entered {
            if !restore.is_empty() {
                let _ = self.handle.data(self.channel, restore).await;
            }
            return;
        }
        self.display_entered = false;
        let exit = display_exit_bytes(self.display_mode, self.last_frame_rows);
        let text = match self.last_error.take() {
            Some(error) => format!("{restore}{exit}\r\n{error}\r\n"),
            None => format!("{restore}{exit}"),
        };
        let _ = self.handle.data(self.channel, text).await;
    }

    /// Send the one startup probe burst, never retried per feature (F13.4).
    ///
    /// Only a raw shell behind a PTY probes. A failed write leaves the
    /// session on the existing behavior with no probe window open, exactly
    /// like a caller that never had a terminal.
    async fn start_terminal_probe(&mut self) {
        if !self.probe_tty || self.probe.is_some() {
            return;
        }
        // A text session never probes: the probe burst is itself escape
        // bytes, and the mode already forces Tier 3, so the probe could
        // not change the painting (#14861 D2). Kitty keyboard therefore
        // never activates in text mode either; its input stays plain.
        if self.display_mode == DisplayMode::Text {
            return;
        }
        if self.handle.data(self.channel, PROBE_QUERIES).await.is_err() {
            return;
        }
        self.probe = Some(SshProbe {
            demux: ProbeDemux::new(),
            deadline: tokio::time::Instant::now() + PROBE_TIMEOUT,
        });
    }

    /// Close the probe window, returning any held bytes for replay.
    ///
    /// The outcome selects this session's tier presenter (F13.4 phases
    /// 3-4): Tier 1 and Tier 2 render the cell grid (Tier 1 bracketed in
    /// synchronized output), Tier 3 renders text deltas. A conflicted or
    /// empty outcome is the conservative Tier 3, per the classifier.
    fn close_terminal_probe(&mut self) -> Vec<u8> {
        let Some(mut probe) = self.probe.take() else {
            return Vec::new();
        };
        let outcome = probe.demux.outcome();
        let tier = outcome.tier();
        tracing::debug!(
            ?tier,
            "terminal capability probe closed; tier presenter selected"
        );
        self.presenter = Some(TierPresenter::from_outcome_for_mode(
            &outcome,
            self.display_mode,
        ));
        // Retained for the raw input path: kitty activation (Slice E of
        // #787) reads the detected support from here once the held
        // pre-activation bytes below have drained as legacy input.
        self.probe_outcome = Some(outcome);
        probe.demux.expire()
    }

    /// Enable SGR 1006 mouse tracking when the startup probe confirmed
    /// `mouse_sgr` and the session is an interactive non-Text raw shell.
    async fn maybe_enable_sgr_mouse(&mut self) {
        if self.mouse_sgr_enabled
            || self.display_mode == DisplayMode::Text
            || !matches!(self.mode, ShellMode::Raw)
        {
            return;
        }
        let mouse_sgr = self
            .probe_outcome
            .as_ref()
            .is_some_and(|outcome| outcome.profile.mouse_sgr && !outcome.conflicted);
        if mouse_sgr && self.handle.data(self.channel, SGR_MOUSE_ENABLE).await.is_ok() {
            self.mouse_sgr_enabled = true;
        }
    }

    /// Whether kitty activation may begin on this connection: the server
    /// opted in, the startup probe has closed with uncontradicted kitty
    /// keyboard support, and no held tokens are still draining.
    fn kitty_may_activate(&self) -> bool {
        self.kitty_opt_in
            && !self.kitty.is_engaged()
            && !self.kitty.has_held_tokens()
            && self.probe.is_none()
            && self
                .probe_outcome
                .as_ref()
                .is_some_and(|outcome| outcome.profile.kitty_keyboard && !outcome.conflicted)
    }

    /// Begin kitty activation when [`Self::kitty_may_activate`] holds:
    /// write the profile push and the flags query as one burst. A failed
    /// write retires the opt-in for this session — the terminal never saw
    /// a push, so no pop is owed and input stays legacy.
    async fn maybe_begin_kitty(&mut self) {
        if !self.kitty_may_activate() {
            return;
        }
        let mut burst = Vec::with_capacity(kitty::KITTY_PUSH.len() + kitty::KITTY_QUERY.len());
        burst.extend_from_slice(kitty::KITTY_PUSH);
        burst.extend_from_slice(kitty::KITTY_QUERY);
        if self.handle.data(self.channel, burst).await.is_err() {
            self.kitty_opt_in = false;
            return;
        }
        self.kitty_drop_baseline = self.dropped_input.load(Ordering::Relaxed);
        self.kitty_verify_deadline = Some(tokio::time::Instant::now() + kitty::VERIFY_TIMEOUT);
        self.kitty.begin_verify();
    }

    /// Pop the owned kitty push, if one is outstanding. Best effort, like
    /// every terminal restore: a dead transport cannot guarantee delivery.
    async fn pop_kitty(&mut self) {
        if !self.kitty.pushed() {
            return;
        }
        let _ = self.handle.data(self.channel, kitty::KITTY_POP).await;
        self.kitty.pop_written();
    }

    /// Abandon kitty activation after a failed or unanswered verification:
    /// pop the owned push and fall back to legacy input. Held tokens stay
    /// queued and drain as legacy frames — their bytes are untouched. The
    /// opt-in retires with the fallback: one negotiation attempt per
    /// connection, never a push/retry loop against a terminal that has
    /// already answered (or refused to).
    async fn kitty_fallback(&mut self) {
        self.kitty_opt_in = false;
        self.kitty_verify_deadline = None;
        self.pop_kitty().await;
        self.kitty.fallback();
        tracing::debug!("kitty keyboard verification failed; session stays on legacy input");
    }

    /// Session teardown: restore the terminal's keyboard mode by popping
    /// exactly the push this session owns, if any (#787 Slice E). Runs on
    /// every exit path of the raw session — normal return, refused join,
    /// error and cancellation all funnel through the spawn that calls
    /// this — before the alternate screen is left.
    async fn restore_kitty_keyboard(&mut self) {
        self.pop_kitty().await;
        self.kitty.reset();
    }

    /// Read the next unit of raw input while kitty is engaged.
    ///
    /// Verification answers are consumed by the assembler's filter and
    /// never surface here; a failed or timed-out verification pops the
    /// push and this call continues on the legacy path, so the caller
    /// always gets the next input unit (or closure) exactly once.
    async fn kitty_next(&mut self) -> KittyRead {
        loop {
            if let Some(token) = self.kitty.take_token() {
                return KittyRead::Token(token);
            }
            if !self.kitty.is_engaged() {
                // A fallback drained its held tokens: read one legacy
                // chunk so this call still returns the next input unit.
                return match self.recv_input().await {
                    Some(SshInputFrame::Bytes(bytes)) => KittyRead::Token(bytes),
                    Some(resize @ SshInputFrame::Resize(..)) => KittyRead::Resize(resize),
                    None => KittyRead::Closed,
                };
            }
            // Queue loss is fatal while engaged: bytes the assembler never
            // saw leave a gap no resynchronisation can repair (design
            // §4.2). The counter is shared with the russh handler, so only
            // growth past the activation baseline is this stream's loss.
            if self.dropped_input.load(Ordering::Relaxed) > self.kitty_drop_baseline {
                let error = self.kitty.queue_lost();
                tracing::warn!("world ssh kitty input: {error}; ending session");
                return KittyRead::Closed;
            }
            let verifying = self.kitty.phase() == kitty::KittyPhase::Verifying;
            let wake = match (verifying, self.kitty.has_partial_token()) {
                (true, _) => self.kitty_verify_deadline,
                (false, true) => Some(
                    tokio::time::Instant::now() + crate::input_framing::INCOMPLETE_TOKEN_DEADLINE,
                ),
                (false, false) => None,
            };
            let received = match wake {
                Some(deadline) => tokio::select! {
                    frame = self.recv_input() => Some(frame),
                    () = tokio::time::sleep_until(deadline) => None,
                },
                None => Some(self.recv_input().await),
            };
            match received {
                Some(Some(SshInputFrame::Bytes(bytes))) => {
                    if let Err(error) = self.kitty.feed(&bytes, std::time::Instant::now()) {
                        tracing::warn!("world ssh kitty input: {error}; ending session");
                        return KittyRead::Closed;
                    }
                    if self.kitty.verify_failed() {
                        self.kitty_fallback().await;
                    }
                }
                Some(Some(resize @ SshInputFrame::Resize(..))) => {
                    return KittyRead::Resize(resize);
                }
                Some(None) => {
                    if let Err(error) = self.kitty.finish() {
                        tracing::warn!(
                            "world ssh kitty input: {error}; ending session at end of input"
                        );
                    }
                    return KittyRead::Closed;
                }
                None => {
                    // A wake deadline passed with no new bytes.
                    if verifying
                        && self
                            .kitty_verify_deadline
                            .is_some_and(|deadline| tokio::time::Instant::now() >= deadline)
                    {
                        self.kitty_verify_deadline = None;
                        self.kitty_fallback().await;
                    } else if let Err(error) =
                        self.kitty.check_token_deadline(std::time::Instant::now())
                    {
                        tracing::warn!("world ssh kitty input: {error}; ending session");
                        return KittyRead::Closed;
                    }
                }
            }
        }
    }

    /// Fetch the next form-path byte unit: through the kitty assembler
    /// while it is engaged (form answers are terminal input too, and the
    /// stream must not desynchronise around them), otherwise through the
    /// probe-aware legacy fetch.
    async fn recv_form_bytes(&mut self) -> FormBytes {
        if self.kitty.is_engaged() {
            return match self.kitty_next().await {
                KittyRead::Token(bytes) => FormBytes::Bytes(bytes),
                KittyRead::Resize(resize) => FormBytes::Resize(resize),
                KittyRead::Closed => FormBytes::Closed,
            };
        }
        recv_bytes_through_probe(&mut self.frames, &mut self.probe, &mut self.probe_outcome).await
    }

    /// The full-repaint prefix for a frame this shell paints itself:
    /// home + erase, except in text mode, which never writes an escape
    /// byte (#14861 D2).
    fn repaint_prefix(&self) -> &'static str {
        if self.display_mode == DisplayMode::Text {
            ""
        } else {
            "\x1b[H\x1b[2J"
        }
    }
}

impl SessionIo for SshIo {
    async fn recv(&mut self) -> Inbound {
        if let Some(join) = self.first.take() {
            return Inbound::Text(join);
        }
        if let Some((width, height)) = self.first_resize.take() {
            self.previous_screen = None;
            return Inbound::Text(raw_frame(&SshInputFrame::Resize(width, height)));
        }
        if let Some(inbound) = take_pending_form_answer(&mut self.pending_form_answer) {
            return inbound;
        }
        if self.discarding_form_line
            && let Some(inbound) = self.discard_invalid_form_suffix().await
        {
            return inbound;
        }
        if self.active_form.is_none()
            && let Some(inbound) = self.clear_pending_form_lf().await
        {
            return inbound;
        }
        if self.active_form.is_none() && !self.form_backlog.is_empty() {
            let bytes: Vec<_> = self.form_backlog.drain(..).collect();
            match self.mode {
                ShellMode::Raw => return Inbound::Text(raw_frame(&SshInputFrame::Bytes(bytes))),
                ShellMode::Command | ShellMode::Text => {
                    self.commands.extend(self.lines.push(&bytes));
                }
            }
        }
        if self.active_form.is_some() {
            return self.recv_form_answer().await;
        }
        match self.mode {
            ShellMode::Raw => {
                // Kitty activation (#787 Slice E): once the probe has
                // closed with detected support on an opted-in server,
                // begin negotiation; while engaged, input arrives as
                // framed key tokens. Tokens held by a verification
                // fallback drain first, as legacy frames, bytes untouched.
                self.maybe_begin_kitty().await;
                if self.kitty.is_engaged() {
                    return match self.kitty_next().await {
                        KittyRead::Token(bytes) => {
                            Inbound::Text(raw_frame(&SshInputFrame::Bytes(bytes)))
                        }
                        KittyRead::Resize(resize) => {
                            self.previous_screen = None;
                            Inbound::Text(raw_frame(&resize))
                        }
                        KittyRead::Closed => Inbound::Closed,
                    };
                }
                if let Some(token) = self.kitty.take_token() {
                    return Inbound::Text(raw_frame(&SshInputFrame::Bytes(token)));
                }
                loop {
                    let Some(deadline) = self.probe.as_ref().map(|probe| probe.deadline) else {
                        return match self.frames.recv().await {
                            None => Inbound::Closed,
                            Some(SshInputFrame::Bytes(bytes)) => {
                                let translated = if self.mouse_sgr_enabled {
                                    translate_sgr_mouse_input(&bytes)
                                } else {
                                    bytes
                                };
                                Inbound::Text(raw_frame(&SshInputFrame::Bytes(translated)))
                            }
                            Some(SshInputFrame::Resize(w, h)) => {
                                self.viewport_cells = (
                                    u16::try_from(w.clamp(1, 500)).unwrap_or(80),
                                    u16::try_from(h.clamp(1, 200)).unwrap_or(24),
                                );
                                self.previous_screen = None;
                                Inbound::Text(raw_frame(&SshInputFrame::Resize(w, h)))
                            }
                        };
                    };
                    // Cancel-safe: the probe stays in place across the await, and
                    // bytes received in an earlier call are held in its demux.
                    let received = tokio::select! {
                        frame = self.recv_input() => Some(frame),
                        () = tokio::time::sleep_until(deadline) => None,
                    };
                    match received {
                        Some(Some(SshInputFrame::Bytes(bytes))) => {
                            let input = self
                                .probe
                                .as_mut()
                                .map_or_else(Vec::new, |probe| probe.demux.push(&bytes));
                            if !input.is_empty() {
                                return Inbound::Text(raw_frame(&SshInputFrame::Bytes(input)));
                            }
                        }
                        Some(Some(resize @ SshInputFrame::Resize(..))) => {
                            if let SshInputFrame::Resize(w, h) = resize {
                                self.viewport_cells = (
                                    u16::try_from(w.clamp(1, 500)).unwrap_or(80),
                                    u16::try_from(h.clamp(1, 200)).unwrap_or(24),
                                );
                            }
                            self.previous_screen = None;
                            return Inbound::Text(raw_frame(&resize));
                        }
                        Some(None) => return Inbound::Closed,
                        None => {
                            let held = self.close_terminal_probe();
                            self.maybe_enable_sgr_mouse().await;
                            if !held.is_empty() {
                                return Inbound::Text(raw_frame(&SshInputFrame::Bytes(held)));
                            }
                            // The probe has just closed, so kitty
                            // activation may newly hold (Slice E): check
                            // before the next iteration parks on a bare
                            // frame read, or the push would wait for
                            // input that is itself waiting on the push.
                            self.maybe_begin_kitty().await;
                            if self.kitty.is_engaged() {
                                return match self.kitty_next().await {
                                    KittyRead::Token(bytes) => {
                                        Inbound::Text(raw_frame(&SshInputFrame::Bytes(bytes)))
                                    }
                                    KittyRead::Resize(resize) => {
                                        self.previous_screen = None;
                                        Inbound::Text(raw_frame(&resize))
                                    }
                                    KittyRead::Closed => Inbound::Closed,
                                };
                            }
                        }
                    }
                }
            }
            // Text mode shares command mode's line parsing wholesale
            // (#14937): the same line buffer, the same commands, the
            // same shell-answered replies. Only painting differs.
            ShellMode::Command | ShellMode::Text => loop {
                if let Some(command) = self.commands.pop_front() {
                    if let Some(frame) = command_frame(&command, &self.capability) {
                        if let WorldCommand::Records { prefix } = &command {
                            self.records_prefix = Some(prefix.clone());
                            self.records_drained = 0;
                            self.records_after = None;
                        }
                        if let WorldCommand::Documents { prefix } = &command {
                            self.documents_prefix = Some(prefix.clone());
                            self.documents_names = Vec::new();
                            self.documents_drained = 0;
                            self.documents_after = None;
                        }
                        return Inbound::Text(frame);
                    }
                    // Everything else is answered by the shell itself.
                    match command {
                        WorldCommand::Help => {
                            let help = "World chat: type a line to chat. Commands: /input <hex>, /records [prefix], /stats, /logs, /caps, /documents [prefix], /document <name>, /anchor <target> [type], /anchor confirm <n>, /anchor list, /talk <target>, /anchors <target>, /resolve <thread> [into <target>], /queue, /flush, /help, /quit\r\nworld> ";
                            if self.handle.data(self.channel, help).await.is_err() {
                                return Inbound::Closed;
                            }
                        }
                        WorldCommand::Logs { seconds } => {
                            let window = match seconds {
                                Some(seconds) => {
                                    format!(" (the requested {seconds}s window is ignored here)")
                                }
                                None => String::new(),
                            };
                            let text = format!(
                                "event tailing is not available in command mode{window}; join in raw mode (no `cmd:` prefix) to see events live, or use `id world logs`\r\nworld> "
                            );
                            let text = text.as_str();
                            if self
                                .handle
                                .data(self.channel, terminal_text(text))
                                .await
                                .is_err()
                            {
                                return Inbound::Closed;
                            }
                        }
                        WorldCommand::Message(message) => {
                            let text = format!("{message}\r\nworld> ");
                            if self.handle.data(self.channel, text).await.is_err() {
                                return Inbound::Closed;
                            }
                        }
                        WorldCommand::Anchor { .. }
                        | WorldCommand::AnchorConfirm { .. }
                        | WorldCommand::AnchorList
                        | WorldCommand::Talk { .. }
                        | WorldCommand::Anchors { .. }
                        | WorldCommand::Resolve { .. }
                        | WorldCommand::Queue
                        | WorldCommand::Flush => {
                            // The flow verbs parse identically on every
                            // surface (#5873 section 3), but their
                            // operations (chat.anchor.v1, talk bindings,
                            // the outbox) are not wired into the SSH
                            // session yet; say so rather than forwarding
                            // a frame the world program cannot mean.
                            let text = "that command is recognised, but its operation is not available in this session yet\r\nworld> ";
                            if self.handle.data(self.channel, text).await.is_err() {
                                return Inbound::Closed;
                            }
                        }
                        WorldCommand::Quit => return Inbound::Closed,
                        WorldCommand::Chat(_)
                        | WorldCommand::Input(_)
                        | WorldCommand::Records { .. }
                        | WorldCommand::RecordsContinue { .. }
                        | WorldCommand::Documents { .. }
                        | WorldCommand::DocumentsContinue { .. }
                        | WorldCommand::Document(_)
                        | WorldCommand::Stats
                        | WorldCommand::Caps => {}
                    }
                }
                match self.recv_input().await {
                    Some(SshInputFrame::Bytes(bytes)) => {
                        self.commands.extend(self.lines.push(&bytes));
                    }
                    Some(resize @ SshInputFrame::Resize(..)) => {
                        self.previous_screen = None;
                        return Inbound::Text(raw_frame(&resize));
                    }
                    None => return Inbound::Closed,
                }
            },
        }
    }

    async fn send(&mut self, frame: String) -> bool {
        // Tell the viewer about dropped input before the frame it delayed.
        // The count is claimed from the shared counter first; if the notice
        // itself cannot be written, the claim is restored so the drops stay
        // counted instead of vanishing with the undelivered notice.
        if let Some((bytes, notice)) = claim_dropped_input_notice(&self.dropped_input) {
            if self.handle.data(self.channel, notice).await.is_err() {
                self.dropped_input.fetch_add(bytes, Ordering::Relaxed);
                return false;
            }
            self.previous_screen = None;
        }
        let Ok(value) = id_core::json_unique::parse_json_without_duplicate_keys(&frame) else {
            return true;
        };
        if value["type"] == "form_result_status" {
            let form_id = value["form_id"].as_str().unwrap_or_default();
            if self
                .active_form
                .as_ref()
                .is_some_and(|form| form.form_id == form_id)
            {
                if value["ok"].as_bool() == Some(true) {
                    self.remember_closed_form();
                    self.active_form = None;
                    self.form_line.clear();
                    self.retry_form_token = None;
                    let message = if matches!(self.mode, ShellMode::Command) {
                        "\r\nForm submitted.\r\nworld> ".to_owned()
                    } else {
                        "\r\nForm submitted.\r\n".to_owned()
                    };
                    return self.handle.data(self.channel, message).await.is_ok();
                }
                if let Some(token) = value["presentation_token"].as_str()
                    && let Some(form) = &mut self.active_form
                {
                    if let Some(previous_token) = form.presentation_token.clone() {
                        self.retry_form_token = Some(form_retry_alias(
                            self.retry_form_token.as_ref(),
                            &form.form_id,
                            &previous_token,
                            token,
                        ));
                    }
                    form.presentation_token = Some(token.to_owned());
                    self.form_line.clear();
                    let message = terminal_text(&format!(
                        "\r\nThat answer was not accepted; review the fields and try again.\r\n{}",
                        terminal_form_prompt(form)
                    ));
                    return self.handle.data(self.channel, message).await.is_ok();
                }
                let error = value["error"].as_str().unwrap_or("form_unavailable");
                let reason = value["reason"].as_str().unwrap_or("unknown");
                self.remember_closed_form();
                self.active_form = None;
                self.form_line.clear();
                self.retry_form_token = None;
                let message = terminal_text(&format!(
                    "\r\nForm closed ({error}: {reason}). Returning to world input.\r\n"
                ));
                return self.handle.data(self.channel, message).await.is_ok();
            }
            let message = terminal_text("\r\nForm response is no longer active.\r\n");
            return self.handle.data(self.channel, message).await.is_ok();
        }
        if value["type"] == "view"
            && let Some(surface) = value.get("surface")
            && let Ok(crate::world_presentation::WorldSurface::Form(mut form)) =
                serde_json::from_value(surface.clone())
        {
            self.previous_screen = None;
            if let Some((closed_id, closed_tokens)) = &self.closed_form
                && closed_id == &form.form_id
                && form
                    .presentation_token
                    .as_ref()
                    .is_some_and(|token| closed_tokens.contains(token))
            {
                return true;
            }
            if let Some((retry_id, old_token, new_token)) = &self.retry_form_token
                && retry_id == &form.form_id
                && form.presentation_token.as_ref() == Some(old_token)
            {
                // A redraw may still carry the program's old token after a
                // rejected answer. Keep the host-issued retry token active.
                form.presentation_token = Some(new_token.clone());
            } else if self
                .retry_form_token
                .as_ref()
                .is_some_and(|(id, _, _)| id == &form.form_id)
            {
                self.retry_form_token = None;
            }
            if form_view_is_unchanged(self.active_form.as_ref(), &form) {
                return true;
            }
            let input = terminal_form_input_manifest();
            // A text session cannot present an interactive form (its
            // prompt is painted with escape bytes), so it takes the
            // plain-text projection branch below (#14861 D2).
            let message = if form.presentation_token.is_some()
                && self.display_mode != DisplayMode::Text
                && form.validate_device_input(&input).is_ok()
            {
                let prompt = terminal_form_prompt(&form);
                let changed = self.active_form.as_ref().is_none_or(|active| {
                    active.form_id != form.form_id
                        || active.presentation_token != form.presentation_token
                });
                if changed {
                    self.form_line.clear();
                }
                self.closed_form = None;
                self.active_form = Some(form);
                format!("\x1b[H\x1b[2J{}", terminal_text(&prompt))
            } else {
                self.active_form = None;
                self.form_line.clear();
                self.retry_form_token = None;
                format!(
                    "\r\nThis terminal cannot safely present the current form.\r\n{}",
                    terminal_text(&form.text_projection())
                )
            };
            return self.handle.data(self.channel, message).await.is_ok();
        }
        if value["type"] == "program_changed" || value["type"] == "view" {
            self.active_form = None;
            self.form_line.clear();
            self.closed_form = None;
            self.retry_form_token = None;
        }
        let mut next_screen = None;
        let text = match value["type"].as_str() {
            Some("snapshot") => {
                if matches!(self.mode, ShellMode::Command | ShellMode::Text) {
                    "World chat: type a line to chat; /help lists commands.\r\nworld> ".to_owned()
                } else {
                    return true;
                }
            }
            Some("view") => {
                let rendered = if let Some(surface) = value.get("surface") {
                    match serde_json::from_value::<crate::world_presentation::WorldSurface>(
                        surface.clone(),
                    ) {
                        Ok(crate::world_presentation::WorldSurface::Screen(screen)) => {
                            // Raw and text sessions paint through the
                            // presenter path (text's presenter is the eager
                            // Tier 3 one its mode selected); command sessions
                            // take the plain full render below.
                            let raw_mode = matches!(self.mode, ShellMode::Raw | ShellMode::Text);
                            let rendered = if raw_mode {
                                if let Some(presenter) = self.presenter.as_mut() {
                                    Some(presenter.render_screen(&screen))
                                } else if self.display_mode == DisplayMode::Primary {
                                    let previous = self.previous_screen.as_ref().filter(|previous| {
                                        previous.width == screen.width
                                            && previous.height == screen.height
                                            && previous.version == screen.version
                                    });
                                    previous
                                        .and_then(|previous| screen.paint_primary(previous))
                                        .or_else(|| screen.paint_primary_full())
                                } else {
                                    self.previous_screen
                                        .as_ref()
                                        .and_then(|previous| screen.render_ansi_diff(previous))
                                        .or_else(|| screen.render_ansi())
                                }
                            } else {
                                screen.render_ansi()
                            };
                            if let Some(rendered) = rendered {
                                if raw_mode {
                                    next_screen = Some(screen);
                                }
                                rendered
                            } else if let Some(data) = value["data"].as_str() {
                                format!("{}{}", self.repaint_prefix(), terminal_text(data))
                            } else {
                                return true;
                            }
                        }
                        Ok(crate::world_presentation::WorldSurface::Media(media)) => {
                            let mut fetched: Vec<(blake3::Hash, Vec<u8>)> = Vec::new();
                            if self.presenter.as_ref().is_some_and(|p| {
                                p.profile().kitty_graphics || p.profile().sixel_graphics
                            }) {
                                for item in &media.items {
                                    if matches!(
                                        item.sort,
                                        crate::world_presentation::MediaSort::Image
                                            | crate::world_presentation::MediaSort::Video
                                    ) && let Some(hash) = parse_media_blake3(&item.artifact)
                                    {
                                        let blob_hash =
                                            iroh_blobs::Hash::from_bytes(*hash.as_bytes());
                                        if let Ok(bytes) =
                                            self.blobs.blobs().get_bytes(blob_hash).await
                                        {
                                            fetched.push((hash, bytes.to_vec()));
                                        }
                                    }
                                }
                            }
                            let rendered_media = render_media_surface_with_bytes(
                                &media,
                                self.presenter.as_mut(),
                                &fetched,
                                &mut self.next_media_image_id,
                                self.viewport_cells,
                            );
                            format!("{}{}", self.repaint_prefix(), rendered_media)
                        }
                        Ok(crate::world_presentation::WorldSurface::Semantic(sem)) => {
                            let ansi = self.display_mode != DisplayMode::Text;
                            let lowered = lower_semantic_terminal_ssh(&sem, ansi, self.unicode);
                            format!("{}{}", self.repaint_prefix(), lowered)
                        }
                        Ok(crate::world_presentation::WorldSurface::Audio(audio)) => {
                            let bell = ssh_bell_prefix(self.audio_bell, self.display_mode);
                            format!(
                                "{bell}{}{}",
                                self.repaint_prefix(),
                                terminal_text(&audio.text_projection())
                            )
                        }
                        _ => {
                            if let Some(data) = value["data"].as_str() {
                                format!("{}{}", self.repaint_prefix(), terminal_text(data))
                            } else {
                                return true;
                            }
                        }
                    }
                } else if let Some(data) = value["data"].as_str() {
                    format!("{}{}", self.repaint_prefix(), terminal_text(data))
                } else {
                    return true;
                };

                if matches!(self.mode, ShellMode::Command) {
                    format!(
                        "\x1b[H\x1b[2J{}\r\nType a line to chat; /help lists commands.\r\nworld> ",
                        rendered
                    )
                } else {
                    rendered
                }
            }
            Some("event") => {
                if value["event"]["kind"]["kind"].as_str() == Some("notification") {
                    let bell = ssh_bell_prefix(self.audio_bell, self.display_mode);
                    if bell.is_empty() {
                        return true;
                    }
                    bell.to_owned()
                } else {
                    return true;
                }
            }
            Some("error") => {
                self.errored = true;
                self.records_prefix = None;
                self.records_after = None;
                self.documents_prefix = None;
                self.documents_names = Vec::new();
                self.documents_after = None;
                let message = value["message"].as_str().unwrap_or("error");
                self.last_error = Some(format!("\r\n{}\r\n", terminal_text(message)));
                self.last_error.clone().unwrap_or_default()
            }
            Some("records") => {
                let records = value["records"].as_object();
                let sequence = value["sequence"].as_u64().unwrap_or_default();
                // Validate the cursor before trusting it (#6615): a
                // present-but-non-string `next_after` is a malformed page,
                // not a clean end-of-pages, and a cursor that does not
                // strictly advance past the one that produced this page
                // would re-request the same page until the byte cap stops
                // the drain (~18,700 re-requests in the filing's probe).
                // The advance rule is also why no page-count bound is
                // needed beside the byte bound below: every continuation
                // moves the cursor forward through the host's key space,
                // so pages cannot repeat, and the rendered-byte total
                // still caps the drain's size. Oracle: the `world_net`
                // records cursor contract (#6505/#6578).
                let produced_by = self.records_after.clone().unwrap_or_default();
                let (after, notice) = match records_cursor(value.get("next_after"), &produced_by) {
                    RecordsCursor::Advance(next) => (Some(next), None),
                    RecordsCursor::End => (None, None),
                    RecordsCursor::Malformed => (
                        None,
                        Some("[records truncated: host sent a malformed next-page cursor]\n"),
                    ),
                    RecordsCursor::Stalled => (
                        None,
                        Some("[records truncated: host cursor did not advance]\n"),
                    ),
                };
                let text = render_records_value(records, sequence, after.as_deref());
                // Bound the whole drain, not just each page: a world with many
                // records would otherwise keep fetching pages without limit.
                self.records_drained = self.records_drained.saturating_add(text.len());
                let next = match (&self.records_prefix, &after) {
                    (Some(prefix), Some(after))
                        if self.records_drained < MAX_RECORDS_TOTAL_BYTES =>
                    {
                        Some((prefix.clone(), after.clone()))
                    }
                    _ => None,
                };
                let truncated = after.is_some() && self.records_drained >= MAX_RECORDS_TOTAL_BYTES;
                if let Some((prefix, after)) = next {
                    self.records_after = Some(after.clone());
                    self.commands
                        .push_back(WorldCommand::RecordsContinue { prefix, after });
                } else {
                    self.records_prefix = None;
                    self.records_after = None;
                }
                if truncated {
                    format!(
                        "\r\n{}\r\n{}",
                        terminal_text(&text),
                        terminal_text("[records truncated: too much output]\n")
                    )
                } else if let Some(notice) = notice {
                    format!("\r\n{}\r\n{}", terminal_text(&text), terminal_text(notice))
                } else {
                    format!("\r\n{}", terminal_text(&text))
                }
            }
            Some("documents") => {
                // Drain pages like records: validate the cursor, accumulate
                // names under the list caps (512 items / 32 KiB of name
                // lines — the caps the shell-local listing enforced), and
                // render only the final page, in the shell-local format.
                let produced_by = self.documents_after.clone().unwrap_or_default();
                let (after, malformed) = match records_cursor(value.get("next_after"), &produced_by)
                {
                    RecordsCursor::Advance(next) => (Some(next), false),
                    RecordsCursor::End => (None, false),
                    RecordsCursor::Malformed | RecordsCursor::Stalled => (None, true),
                };
                let mut truncated = malformed;
                if let Some(names) = value["names"].as_array() {
                    for name in names.iter().filter_map(serde_json::Value::as_str) {
                        if self.documents_names.len() >= MAX_DOCUMENT_LIST_ITEMS
                            || self.documents_drained + name.len() + 1 > MAX_DOCUMENT_LIST_BYTES
                        {
                            truncated = true;
                            break;
                        }
                        self.documents_drained += name.len() + 1;
                        self.documents_names.push(name.to_owned());
                    }
                }
                let next = match (&self.documents_prefix, &after) {
                    (Some(prefix), Some(after)) if !truncated => {
                        Some((prefix.clone(), after.clone()))
                    }
                    _ => None,
                };
                if after.is_some() && next.is_none() {
                    truncated = true;
                }
                if let Some((prefix, after)) = next {
                    self.documents_after = Some(after.clone());
                    self.commands
                        .push_back(WorldCommand::DocumentsContinue { prefix, after });
                    String::new()
                } else {
                    let names = std::mem::take(&mut self.documents_names);
                    self.documents_prefix = None;
                    self.documents_after = None;
                    self.documents_drained = 0;
                    let text = render_documents_listing(&names, truncated);
                    format!("\r\n{}\r\nworld> ", terminal_text(&text))
                }
            }
            Some("document") => {
                let name = value["name"].as_str().unwrap_or_default();
                let size = value["size"].as_u64().unwrap_or_default();
                let text = value["text"].as_str().unwrap_or_default();
                let rendered = format!("--- {name} ({size} bytes; read-only) ---\n{text}");
                format!("\r\n{}\r\nworld> ", terminal_text(&rendered))
            }
            Some("caps") => {
                let report = value
                    .get("report")
                    .map(serde_json::to_string_pretty)
                    .transpose()
                    .unwrap_or_default()
                    .unwrap_or_else(|| "caps report unavailable".to_owned());
                format!("\r\n{report}\r\nworld> ")
            }
            Some("module_info") => {
                let info = serde_json::to_string_pretty(&value).unwrap_or_default();
                format!("\r\n{info}\r\nworld> ")
            }
            _ => return true,
        };
        if text.is_empty() {
            return true;
        }
        let written = self.handle.data(self.channel, text).await.is_ok();
        if written {
            // Non-view output invalidates the terminal baseline; a successfully
            // written screen view becomes the new baseline only now.
            if let Some(screen) = &next_screen {
                self.last_frame_rows = usize::from(screen.height);
            }
            self.previous_screen = next_screen;
        }
        written
    }
}

async fn run_explorer(
    mut explorer: Explorer,
    handle: Handle,
    channel: ChannelId,
    mut bytes: mpsc::Receiver<SshInputFrame>,
    dropped_input: Arc<AtomicUsize>,
) {
    let greeting = match explorer.act(DirectoryAction::View).await {
        Ok(outcome) => format!(
            "{}type help for commands\n{PROMPT}",
            render_text(&outcome.view)
        ),
        Err(error) => {
            tokio::time::sleep(REFUSED_SHELL_DELAY).await;
            let _ = handle
                .data(channel, terminal_text(&format!("{error:#}\n")))
                .await;
            let _ = handle.close(channel).await;
            return;
        }
    };
    if handle
        .data(channel, terminal_text(&greeting))
        .await
        .is_err()
    {
        return;
    }
    let mut typing = Typing::default();
    'input: while let Some(frame) = bytes.recv().await {
        let SshInputFrame::Bytes(chunk) = frame else {
            continue;
        };
        let mut out = Vec::new();
        let mut done = false;
        for byte in chunk {
            match typing.feed(byte) {
                Typed::Nothing => {}
                Typed::Echo(echo) => out.extend(echo),
                Typed::Submit(line) => {
                    out.extend_from_slice(b"\r\n");
                    let (text, quit) = explorer.execute(&line).await;
                    out.extend_from_slice(text.as_bytes());
                    if quit {
                        done = true;
                        break;
                    }
                    out.extend_from_slice(PROMPT.as_bytes());
                }
                Typed::Quit => {
                    out.extend_from_slice(b"\r\nbye\r\n");
                    done = true;
                    break;
                }
            }
        }
        // Tell the explorer viewer about dropped input before the output
        // it delayed, claiming the notice from the counter shared with the
        // handler. If the write fails, restore the claim so the drops stay
        // counted instead of vanishing with the undelivered notice.
        let claimed = prepend_dropped_input_notice(&dropped_input, &mut out);
        if !out.is_empty()
            && handle
                .data(channel, String::from_utf8_lossy(&out).into_owned())
                .await
                .is_err()
        {
            if let Some(bytes) = claimed {
                dropped_input.fetch_add(bytes, Ordering::Relaxed);
            }
            break 'input;
        }
        if done {
            break;
        }
    }
    let _ = handle.close(channel).await;
}

#[derive(Default)]
enum Escape {
    #[default]
    None,
    Start,
    Sequence,
}

enum Typed {
    Nothing,
    Echo(Vec<u8>),
    Submit(String),
    Quit,
}

/// Line editing for the explorer's terminal: printable keys are echoed and
/// kept, backspace removes one, and escape sequences such as arrow keys are
/// dropped.
#[derive(Default)]
struct Typing {
    line: Vec<u8>,
    escape: Escape,
    after_cr: bool,
}

impl Typing {
    fn feed(&mut self, byte: u8) -> Typed {
        match self.escape {
            Escape::Start => {
                self.escape = if matches!(byte, b'[' | b'O') {
                    Escape::Sequence
                } else {
                    Escape::None
                };
                return Typed::Nothing;
            }
            Escape::Sequence => {
                if (0x40..=0x7e).contains(&byte) {
                    self.escape = Escape::None;
                }
                return Typed::Nothing;
            }
            Escape::None => {}
        }
        let after_cr = std::mem::take(&mut self.after_cr);
        match byte {
            0x1b => {
                self.escape = Escape::Start;
                Typed::Nothing
            }
            b'\r' => {
                self.after_cr = true;
                self.submit()
            }
            b'\n' if after_cr => Typed::Nothing,
            b'\n' => self.submit(),
            0x7f | 0x08 => {
                if self.line.pop().is_some() {
                    Typed::Echo(b"\x08 \x08".to_vec())
                } else {
                    Typed::Nothing
                }
            }
            0x03 => Typed::Quit,
            0x04 if self.line.is_empty() => Typed::Quit,
            0x20..=0x7e | 0x80..=0xff => {
                if self.line.len() < MAX_LINE {
                    self.line.push(byte);
                    Typed::Echo(vec![byte])
                } else {
                    Typed::Nothing
                }
            }
            _ => Typed::Nothing,
        }
    }

    fn submit(&mut self) -> Typed {
        Typed::Submit(String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned())
    }
}

/// Terminal text from the world: control characters are dropped, so text from
/// one participant cannot drive another participant's terminal. Unicode
/// format characters (Cf, per the shared `crate::is_format_char` set) are
/// dropped for the same reason: a bidi override or zero-width character in
/// one participant's text could otherwise reorder or falsify the terminal
/// output around it (design #3455). The accepted cost is that `ZWJ`-joined
/// emoji render as separate glyphs here; the stored text is untouched.
fn terminal_text(data: &str) -> String {
    data.chars()
        .filter(|ch| (!ch.is_control() || matches!(ch, '\n' | '\t')) && !crate::is_format_char(*ch))
        .collect::<String>()
        .replace('\n', "\r\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world::{WorldCore, WorldHandle, WorldLimits};
    use crate::world_session::WorldService;
    use russh::{ChannelMsg, client, keys::PrivateKeyWithHashAlg};

    struct TrustAll;

    impl client::Handler for TrustAll {
        type Error = russh::Error;

        async fn check_server_key(
            &mut self,
            _key: &russh::keys::PublicKeyOrCertificate,
        ) -> Result<bool, russh::Error> {
            Ok(true)
        }
    }

    #[tokio::test]
    async fn test_concurrent_first_starts_converge_on_the_winners_host_key() {
        // All callers line up behind a barrier so their first reads race
        // the winner's create_new write: the losers must load the winner's
        // key (via the AlreadyExists winner-read and/or the parse retry),
        // never error and never end up with a different key.
        for _round in 0..3 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("ssh_host_key").display().to_string();
            let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(8));
            let mut handles = Vec::new();
            for _ in 0..8 {
                let barrier = std::sync::Arc::clone(&barrier);
                let path = path.clone();
                handles.push(tokio::spawn(async move {
                    barrier.wait().await;
                    load_or_create_host_key(&path).await
                }));
            }
            let mut fingerprints = Vec::new();
            for handle in handles {
                let key = handle.await.unwrap().unwrap();
                fingerprints.push(host_key_fingerprint(&key));
            }
            assert!(
                fingerprints.iter().all(|f| f == &fingerprints[0]),
                "concurrent first starts diverged: {fingerprints:?}"
            );
            let on_disk = load_or_create_host_key(&path).await.unwrap();
            assert_eq!(host_key_fingerprint(&on_disk), fingerprints[0]);
        }
    }

    #[tokio::test]
    async fn test_a_partially_written_host_key_pem_is_retried_until_it_parses() {
        // The interleaving from #3465: the reader observes the winner's
        // file between create_new and the completed write. The partial
        // PEM is already on disk before the load starts, so the first
        // read deterministically sees it; the load must retry until the
        // writer finishes, not fail with a parse error.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ssh_host_key");
        let winner = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let pem = winner.to_openssh(LineEnding::LF).unwrap();
        let pem_text = pem.as_str().to_owned();
        tokio::fs::write(&path, &pem_text[..pem_text.len() / 2])
            .await
            .unwrap();
        let completer_path = path.clone();
        let completer = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            tokio::fs::write(&completer_path, pem_text).await.unwrap();
        });
        let loaded = load_or_create_host_key(path.to_str().unwrap())
            .await
            .unwrap();
        completer.await.unwrap();
        assert_eq!(host_key_fingerprint(&loaded), host_key_fingerprint(&winner));
    }

    #[tokio::test]
    async fn test_an_unparseable_host_key_errors_and_is_never_regenerated() {
        // Past the creation-race deadline a bad PEM is corrupt, not
        // racing: the load errors and the file is left exactly as found.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ssh_host_key");
        let garbage =
            "-----BEGIN OPENSSH PRIVATE KEY-----\nnot-a-key\n-----END OPENSSH PRIVATE KEY-----\n";
        tokio::fs::write(&path, garbage).await.unwrap();
        let result = load_or_create_host_key(path.to_str().unwrap()).await;
        assert!(result.is_err(), "corrupt host key must error, not load");
        let after = tokio::fs::read_to_string(&path).await.unwrap();
        assert_eq!(after, garbage, "corrupt host key must never be regenerated");
    }

    async fn start(hub: WorldHub) -> (u16, tokio::task::JoinHandle<std::io::Result<()>>) {
        start_limited(hub, test_store(), MAX_CONNECTIONS).await
    }

    async fn start_limited(
        hub: WorldHub,
        blobs: iroh_blobs::api::Store,
        max_connections: usize,
    ) -> (u16, tokio::task::JoinHandle<std::io::Result<()>>) {
        start_with_options(hub, blobs, max_connections, SshServeOptions::default()).await
    }

    async fn start_with_options(
        hub: WorldHub,
        blobs: iroh_blobs::api::Store,
        max_connections: usize,
        options: SshServeOptions,
    ) -> (u16, tokio::task::JoinHandle<std::io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        (
            port,
            tokio::spawn(serve_limited(
                listener,
                hub,
                host_key,
                blobs,
                max_connections,
                options,
            )),
        )
    }

    async fn start_with_store(
        hub: WorldHub,
        blobs: iroh_blobs::api::Store,
    ) -> (u16, tokio::task::JoinHandle<std::io::Result<()>>) {
        start_limited(hub, blobs, MAX_CONNECTIONS).await
    }

    fn test_store() -> iroh_blobs::api::Store {
        iroh_blobs::store::mem::MemStore::new().into()
    }

    async fn connect(port: u16, password: &str) -> client::Handle<TrustAll> {
        connect_as(port, "", password).await
    }

    async fn connect_as(port: u16, user: &str, password: &str) -> client::Handle<TrustAll> {
        let config = Arc::new(client::Config::default());
        let mut session = client::connect(config, ("127.0.0.1", port), TrustAll)
            .await
            .unwrap();
        assert!(
            session
                .authenticate_password(user, password)
                .await
                .unwrap()
                .success()
        );
        session
    }

    async fn explorer(session: &client::Handle<TrustAll>) -> Channel<client::Msg> {
        let channel = session.channel_open_session().await.unwrap();
        channel.request_shell(true).await.unwrap();
        channel
    }

    async fn read_until_prompt(channel: &mut Channel<client::Msg>) -> String {
        let mut text = String::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while !text.ends_with(PROMPT) {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => {
                        text.push_str(&String::from_utf8_lossy(&data));
                    }
                    Some(_) => {}
                    None => panic!("explorer closed; got {text:?}"),
                }
            }
        })
        .await
        .expect("timed out waiting for the explorer prompt");
        text
    }

    async fn command(channel: &mut Channel<client::Msg>, line: &str) -> String {
        channel.data(format!("{line}\r").as_bytes()).await.unwrap();
        read_until_prompt(channel).await
    }

    async fn quit(channel: &mut Channel<client::Msg>) -> String {
        channel.data(&b"quit\r"[..]).await.unwrap();
        let mut text = String::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(message) = channel.wait().await {
                if let ChannelMsg::Data { data } = message {
                    text.push_str(&String::from_utf8_lossy(&data));
                }
            }
        })
        .await
        .expect("explorer did not close after quit");
        text
    }

    fn account_id(credential: &str) -> String {
        credential.split('.').nth(1).unwrap().to_owned()
    }

    fn credential_in(text: &str) -> String {
        text.split("credential (shown once): ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap()
            .to_owned()
    }

    fn group_id(text: &str, name: &str) -> String {
        text.lines()
            .find(|line| line.contains(name) && line.contains("you:"))
            .and_then(|line| line.split_whitespace().next())
            .unwrap()
            .to_owned()
    }

    #[tokio::test]
    async fn the_explorer_shows_the_directory_as_text_to_the_admin_and_anonymous() {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let signed = world
            .directory(
                Caller::default(),
                DirectoryAction::SignUp {
                    name: "Ada".to_owned(),
                },
                false,
            )
            .await
            .unwrap();
        let ada = signed.view.viewer.clone();
        let hub = WorldHub::single(WorldService::new(world, Some("admin".to_owned())));
        let (port, server) = start(hub).await;

        for (password, is_admin) in [("admin", true), ("", false)] {
            let session = connect_as(port, "explore:", password).await;
            let mut channel = explorer(&session).await;
            let text = read_until_prompt(&mut channel).await;
            assert!(text.contains(&ada) && text.contains("Ada"), "{text}");
            assert_eq!(text.contains("viewer: admin"), is_admin, "{text}");
            assert!(quit(&mut channel).await.contains("bye"));
        }
        server.abort();
    }

    #[tokio::test]
    async fn an_explorer_signs_up_and_reads_help_and_refuses_bad_lines() {
        let (port, server) = start(lobby_hub()).await;
        let session = connect_as(port, "explore:", "").await;
        let mut channel = explorer(&session).await;
        read_until_prompt(&mut channel).await;

        let text = command(&mut channel, "signup Cy").await;
        assert!(text.contains("credential (shown once): acct."), "{text}");
        assert!(text.contains("viewer: ") && text.contains("Cy"), "{text}");
        let text = command(&mut channel, "bogus").await;
        assert!(text.contains("error: unknown command bogus"), "{text}");
        let text = command(&mut channel, "group new").await;
        assert!(text.contains("error:"), "{text}");
        let text = command(&mut channel, "help").await;
        assert!(text.contains("commands:"), "{text}");
        let text = command(&mut channel, "group new - Club | Members only").await;
        assert!(
            text.contains("Club") && text.contains("Members only"),
            "{text}"
        );
        assert!(text.contains("you: admin"), "{text}");
        quit(&mut channel).await;
        server.abort();
    }

    #[tokio::test]
    async fn explorers_manage_friends_and_group_members_over_ssh() {
        let (port, server) = start(lobby_hub()).await;
        let ada_session = connect_as(port, "explore:", "").await;
        let mut ada = explorer(&ada_session).await;
        read_until_prompt(&mut ada).await;
        let ada_credential = credential_in(&command(&mut ada, "signup Ada").await);
        let ada_id = account_id(&ada_credential);
        let text = command(&mut ada, "group new - Club | Members only").await;
        let club = group_id(&text, "Club");

        let bo_session = connect_as(port, "explore:", "").await;
        let mut bo = explorer(&bo_session).await;
        read_until_prompt(&mut bo).await;
        let bo_credential = credential_in(&command(&mut bo, "signup Bo").await);
        let bo_id = account_id(&bo_credential);

        let text = command(&mut ada, &format!("friend request {bo_id}")).await;
        assert!(text.contains(&format!("requests out: {bo_id}")), "{text}");
        let text = command(&mut bo, &format!("friend accept {ada_id}")).await;
        assert!(text.contains(&format!("friends: {ada_id}")), "{text}");
        let text = command(&mut ada, &format!("friend remove {bo_id}")).await;
        assert!(!text.contains(&format!("friends: {bo_id}")), "{text}");

        let text = command(
            &mut ada,
            &format!("group member {club} account:{bo_id} read"),
        )
        .await;
        assert!(text.contains(&format!("account {bo_id}")), "{text}");
        let text = command(&mut bo, "view").await;
        assert!(
            text.contains("Club") && text.contains("you: read"),
            "{text}"
        );
        let text = command(&mut ada, "verify nobody").await;
        assert!(text.contains("error:"), "{text}");
        server.abort();
    }

    #[tokio::test]
    async fn a_key_login_signs_up_with_its_key_and_is_recognised_again() {
        let (port, server) = start(lobby_hub()).await;
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let hex = hex_encode(&key.public_key().key_data().ed25519().unwrap().0);

        let session = connect_key(port, "explore:", &key).await;
        let mut channel = explorer(&session).await;
        read_until_prompt(&mut channel).await;
        let text = command(&mut channel, "keysignup Kay").await;
        assert!(text.contains(&format!("viewer: {hex}")), "{text}");
        quit(&mut channel).await;

        let again = connect_key(port, "explore:", &key).await;
        let mut channel = explorer(&again).await;
        let text = read_until_prompt(&mut channel).await;
        assert!(
            text.contains(&format!("viewer: {hex}")) && text.contains("Kay"),
            "{text}"
        );

        let stranger = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let session = connect_key(port, "explore:", &stranger).await;
        let mut channel = explorer(&session).await;
        let text = read_until_prompt(&mut channel).await;
        assert!(text.contains("viewer: anonymous"), "{text}");
        server.abort();
    }

    async fn connect_key(port: u16, user: &str, key: &PrivateKey) -> client::Handle<TrustAll> {
        let config = Arc::new(client::Config::default());
        let mut session = client::connect(config, ("127.0.0.1", port), TrustAll)
            .await
            .unwrap();
        let result = session
            .authenticate_publickey(
                user,
                PrivateKeyWithHashAlg::new(Arc::new(key.clone()), None),
            )
            .await
            .unwrap();
        assert!(result.success());
        session
    }

    #[test]
    fn typing_edits_a_line_drops_escape_sequences_and_submits_once_per_enter() {
        let mut typing = Typing::default();
        let mut submitted = Vec::new();
        for byte in b"ab\x7fc\x1b[A\r\n" {
            if let Typed::Submit(line) = typing.feed(*byte) {
                submitted.push(line);
            }
        }
        assert_eq!(submitted, vec!["ac".to_owned()]);
        assert!(matches!(typing.feed(3), Typed::Quit));
    }

    async fn shell(session: &client::Handle<TrustAll>) -> Channel<client::Msg> {
        let channel = session.channel_open_session().await.unwrap();
        channel
            .request_pty(true, "xterm", 80, 24, 0, 0, &[])
            .await
            .unwrap();
        channel.request_shell(true).await.unwrap();
        channel
    }

    /// A shell that negotiates a display mode first, the way
    /// `ssh -o SetEnv=ID_DISPLAY=<value>` does (#14861 D3).
    async fn shell_with_display(
        session: &client::Handle<TrustAll>,
        value: &str,
    ) -> Channel<client::Msg> {
        let channel = session.channel_open_session().await.unwrap();
        channel
            .request_pty(true, "xterm", 80, 24, 0, 0, &[])
            .await
            .unwrap();
        channel
            .set_env(true, DisplayMode::ENV_NAME, value)
            .await
            .unwrap();
        channel.request_shell(true).await.unwrap();
        channel
    }

    async fn invite_capability(hub: &WorldHub, name: &str) -> String {
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), name.to_owned(), None, None)
            .await
            .unwrap();
        serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn read_until(
        channel: &mut Channel<client::Msg>,
        terminal: &mut vt100::Parser,
        needle: &str,
    ) {
        let _ = read_until_screen_bytes(channel, terminal, needle).await;
    }

    /// Read channel output, feeding the terminal, until the rendered
    /// screen contains `needle`; panics on timeout or close. Returns the
    /// raw bytes received along the way. Distinct from
    /// `read_until_bytes`, which matches the raw byte stream and never
    /// panics.
    async fn read_until_screen_bytes(
        channel: &mut Channel<client::Msg>,
        terminal: &mut vt100::Parser,
        needle: &str,
    ) -> Vec<u8> {
        let mut received = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while !terminal.screen().contents().contains(needle) {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => {
                        terminal.process(&data);
                        received.extend_from_slice(&data);
                    }
                    Some(_) => {}
                    None => panic!("shell closed before {needle:?}"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "timed out waiting for {needle:?}; screen: {:?}",
                terminal.screen().contents()
            )
        });
        received
    }

    fn lobby_hub() -> WorldHub {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        WorldHub::single(WorldService::new(world, Some("admin".to_owned())))
    }

    fn sequence_count(bytes: &[u8], sequence: &str) -> usize {
        bytes
            .windows(sequence.len())
            .filter(|window| *window == sequence.as_bytes())
            .count()
    }

    fn sequence_position(bytes: &[u8], sequence: &str) -> Option<usize> {
        bytes
            .windows(sequence.len())
            .position(|window| window == sequence.as_bytes())
    }

    #[tokio::test]
    async fn a_raw_shell_enters_and_leaves_the_alternate_screen() {
        let hub = lobby_hub();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-raw-alt".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        // The enter sequence must be the very first bytes on the channel:
        // a live, accepted session enters the alternate screen before its
        // first frame, not at teardown.
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while sequence_count(&bytes, ALT_SCREEN_ENTER) == 0 {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await
        .expect("timed out waiting for the alternate screen to open");
        assert_eq!(
            sequence_position(&bytes, ALT_SCREEN_ENTER),
            Some(0),
            "enter sequence was not the first output: {bytes:?}"
        );
        assert_eq!(sequence_count(&bytes, ALT_SCREEN_LEAVE), 0);

        drop(channel);
        drop(session);
        server.abort();
    }

    #[test]
    fn display_framing_bytes_follow_the_design_table() {
        // Oracle: design D2's mode table — auto is the pre-mode byte
        // stream exactly; alternate brackets with ?1049 and hides the
        // cursor; primary never touches ?1049, leaves the frame, and
        // exits below it; text writes nothing at either end.
        assert_eq!(display_enter_bytes(DisplayMode::Auto), ALT_SCREEN_ENTER);
        assert_eq!(display_exit_bytes(DisplayMode::Auto, 24), ALT_SCREEN_LEAVE);

        let enter = display_enter_bytes(DisplayMode::Alternate);
        assert!(enter.starts_with(ALT_SCREEN_ENTER), "{enter:?}");
        assert!(enter.ends_with(CURSOR_HIDE), "{enter:?}");
        assert_eq!(
            display_exit_bytes(DisplayMode::Alternate, 24),
            format!("{ALT_SCREEN_LEAVE}{CURSOR_SHOW}")
        );

        let enter = display_enter_bytes(DisplayMode::Primary);
        assert!(!enter.contains("?1049"), "{enter:?}");
        assert!(enter.starts_with(PRIMARY_ENTER), "{enter:?}");
        assert!(enter.ends_with(CURSOR_HIDE), "{enter:?}");
        assert_eq!(
            display_exit_bytes(DisplayMode::Primary, 24),
            format!("{CURSOR_SHOW}\x1b[25;1H")
        );

        assert_eq!(display_enter_bytes(DisplayMode::Text), "");
        assert_eq!(display_exit_bytes(DisplayMode::Text, 24), "");
    }

    #[tokio::test]
    async fn an_explicit_alternate_shell_hides_the_cursor_inside_the_alternate_screen() {
        let hub = lobby_hub();
        let capability = invite_capability(&hub, "ssh-raw-alternate").await;
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell_with_display(&session, "alternate").await;

        // Oracle: design D2 — an explicit alternate enters the alternate
        // screen exactly as auto does, then hides the cursor for the
        // session.
        let bytes = read_until_bytes(
            &mut channel,
            CURSOR_HIDE.as_bytes(),
            Duration::from_secs(10),
        )
        .await;
        assert_eq!(sequence_position(&bytes, ALT_SCREEN_ENTER), Some(0));
        assert_eq!(
            sequence_position(&bytes, CURSOR_HIDE),
            Some(ALT_SCREEN_ENTER.len())
        );

        drop(channel);
        drop(session);
        server.abort();
    }

    #[tokio::test]
    async fn a_primary_shell_paints_in_the_primary_buffer() {
        let hub = lobby_hub();
        let capability = invite_capability(&hub, "ssh-raw-primary").await;
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell_with_display(&session, "primary").await;

        // Oracle: design D2 — primary opens with home + erase + cursor
        // hide in the primary buffer and never enters or leaves the
        // alternate screen.
        let bytes = read_until_bytes(
            &mut channel,
            CURSOR_HIDE.as_bytes(),
            Duration::from_secs(10),
        )
        .await;
        assert!(
            bytes.starts_with(PRIMARY_ENTER.as_bytes()),
            "primary session did not open with home+erase: {bytes:?}"
        );
        assert_eq!(sequence_count(&bytes, ALT_SCREEN_ENTER), 0);
        assert_eq!(sequence_count(&bytes, ALT_SCREEN_LEAVE), 0);

        drop(channel);
        drop(session);
        server.abort();
    }

    #[tokio::test]
    async fn a_text_shell_never_writes_an_escape_byte() {
        let (port, server) = start(lobby_hub()).await;
        // A wrong capability is refused by the world inside the shell,
        // which deterministically produces session output (the refusal
        // text) without needing a world program.
        let session = connect(port, &"0".repeat(64)).await;
        let mut channel = shell_with_display(&session, "text").await;

        // Oracle: design D2 — in text mode no escape sequence is ever
        // written: no display framing, no probe burst, plain text only.
        let bytes = read_until_bytes(&mut channel, b"join denied", Duration::from_secs(10)).await;
        assert!(
            String::from_utf8_lossy(&bytes).contains("join denied"),
            "refusal never arrived: {bytes:?}"
        );
        assert!(
            !bytes.contains(&0x1b),
            "text session wrote an escape byte: {bytes:?}"
        );

        drop(channel);
        drop(session);
        server.abort();
    }

    #[tokio::test]
    async fn a_text_shell_parses_typed_lines_with_the_command_parsing() {
        let hub = lobby_hub();
        let world = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .world()
            .clone();
        let mut events = world.subscribe();
        let capability = invite_capability(&hub, "ssh-text-lines").await;
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell_with_display(&session, "text").await;

        // Oracle: issue #14937 — input in text mode stays line
        // oriented, parsed exactly like command mode's lines. The join
        // banner is the command mode's, in plain text.
        let banner = read_until_bytes(&mut channel, b"world> ", Duration::from_secs(10)).await;
        assert!(
            String::from_utf8_lossy(&banner).contains("world> "),
            "text session never showed its banner: {banner:?}"
        );
        assert!(
            !banner.contains(&0x1b),
            "text banner wrote an escape byte: {banner:?}"
        );

        // A typed line reaches the world as a chat line. Under raw
        // keystroke forwarding no Chat event would ever fire.
        channel.data(&b"hello from text mode\r"[..]).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(event) = events.recv().await {
                    if matches!(event.kind, crate::world::WorldEventKind::Chat { .. }) {
                        break;
                    }
                }
            }
        })
        .await
        .expect("typed line was not sent to the world as chat");

        // Slash commands are the shell's own, answered in plain text.
        channel.data(&b"/help\r"[..]).await.unwrap();
        let help = read_until_bytes(&mut channel, b"Commands:", Duration::from_secs(10)).await;
        assert!(
            String::from_utf8_lossy(&help).contains("Commands:"),
            "shell did not answer /help: {help:?}"
        );
        assert!(
            !help.contains(&0x1b),
            "text /help wrote an escape byte: {help:?}"
        );

        // And /quit ends the session, as in command mode.
        channel.data(&b"/quit\r"[..]).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match channel.wait().await {
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await
        .expect("text session did not close on /quit");

        drop(session);
        server.abort();
    }

    #[tokio::test]
    async fn an_unknown_display_value_refuses_the_join() {
        let hub = lobby_hub();
        let capability = invite_capability(&hub, "ssh-raw-bad-display").await;
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell_with_display(&session, "sideways").await;

        // Oracle: design D3 — an unknown value refuses the join with a
        // one-line message naming the four values (without echoing the
        // client's value), and the channel closes without ever entering
        // a display mode.
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await
        .expect("refused channel did not close");
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("must be one of: auto, alternate, primary, text"),
            "refusal did not name the four values: {text:?}"
        );
        assert!(
            !text.contains("sideways"),
            "refusal echoed the client's value: {text:?}"
        );
        assert_eq!(sequence_count(&bytes, ALT_SCREEN_ENTER), 0);

        drop(session);
        server.abort();
    }

    #[tokio::test]
    async fn a_raw_shell_probes_once_and_keeps_probe_replies_out_of_world_input() {
        let hub = lobby_hub();
        let world = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .world()
            .clone();
        let mut events = world.subscribe();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-probe".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        // The burst is written once, behind one deadline.
        let queries = String::from_utf8_lossy(PROBE_QUERIES).into_owned();
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while sequence_count(&bytes, &queries) == 0 {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await
        .expect("timed out waiting for the terminal probe");
        assert_eq!(
            sequence_count(&bytes, &queries),
            1,
            "probe burst must be written exactly once"
        );

        // Answer inside the window with user keys on both sides of replies.
        let reply = [
            b"j".as_slice(),
            b"\x1bP1+r436F=323536\x1b\\",
            b"k".as_slice(),
            b"\x1b[12;40R",
        ]
        .concat();
        channel.data(&reply[..]).await.unwrap();

        let mut typed = Vec::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while typed.len() < 2 {
                if let Ok(event) = events.recv().await
                    && let crate::world::WorldEventKind::Input(bytes) = event.kind
                {
                    typed.extend_from_slice(&bytes);
                }
            }
        })
        .await
        .expect("typed keys did not reach the world");
        assert_eq!(
            typed,
            b"jk".to_vec(),
            "only user keys belong in world input"
        );
        server.abort();
    }

    /// A lobby world with an event subscription and a join capability:
    /// the kitty tests' stage (#787 Slice E).
    async fn kitty_stage(
        hub: &WorldHub,
        name: &str,
    ) -> (
        tokio::sync::broadcast::Receiver<crate::world::WorldEvent>,
        String,
    ) {
        let world = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .world()
            .clone();
        let events = world.subscribe();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), name.to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        (events, capability)
    }

    fn count_bytes(bytes: &[u8], needle: &[u8]) -> usize {
        bytes
            .windows(needle.len())
            .filter(|window| *window == needle)
            .count()
    }

    /// Read channel output until `needle` appears or the timeout lapses;
    /// returns everything read either way.
    async fn read_until_bytes(
        channel: &mut Channel<client::Msg>,
        needle: &[u8],
        timeout: Duration,
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        let _ = tokio::time::timeout(timeout, async {
            while count_bytes(&bytes, needle) == 0 {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        bytes
    }

    /// Collect the next `want` world Input events (fewer on timeout).
    async fn collect_inputs(
        events: &mut tokio::sync::broadcast::Receiver<crate::world::WorldEvent>,
        want: usize,
    ) -> Vec<Vec<u8>> {
        let mut inputs = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), async {
            while inputs.len() < want {
                match events.recv().await {
                    Ok(event) => {
                        if let crate::world::WorldEventKind::Input(bytes) = event.kind {
                            inputs.push(bytes);
                        }
                    }
                    Err(_) => break,
                }
            }
        })
        .await;
        inputs
    }

    #[tokio::test]
    async fn kitty_opt_in_negotiates_verifies_and_frames_split_input() {
        let hub = lobby_hub();
        let (mut events, capability) = kitty_stage(&hub, "ssh-kitty").await;
        let (port, server) = start_with_options(
            hub,
            test_store(),
            MAX_CONNECTIONS,
            SshServeOptions {
                kitty_keyboard: true,
            },
        )
        .await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        // The F13.4 probe runs first; answer that the terminal speaks the
        // kitty keyboard protocol (flags currently 0).
        let probed = read_until_bytes(&mut channel, PROBE_QUERIES, Duration::from_secs(10)).await;
        assert_eq!(count_bytes(&probed, PROBE_QUERIES), 1);
        channel.data(b"\x1b[?0u".as_slice()).await.unwrap();

        // Detection precedes negotiation: only now may the push + verify
        // query burst appear, exactly once.
        let burst =
            read_until_bytes(&mut channel, kitty::KITTY_PUSH, Duration::from_secs(10)).await;
        assert_eq!(
            count_bytes(&burst, b"\x1b[>1u\x1b[?u"),
            1,
            "one push + verify burst after detection"
        );
        // The terminal applies the push and reports the flag back.
        channel.data(b"\x1b[?1u".as_slice()).await.unwrap();

        // A kitty key split across transport chunks, then Escape, Alt+x
        // and a plain key: four complete tokens, in order, with the
        // verification reply nowhere in world input.
        channel.data(b"\x1b[97;".as_slice()).await.unwrap();
        channel.data(b"5u".as_slice()).await.unwrap();
        channel.data(b"\x1b[27u".as_slice()).await.unwrap();
        channel.data(b"\x1b[120;3u".as_slice()).await.unwrap();
        channel.data(b"z".as_slice()).await.unwrap();
        let inputs = collect_inputs(&mut events, 4).await;
        assert_eq!(
            inputs,
            vec![
                b"\x1b[97;5u".to_vec(),
                b"\x1b[27u".to_vec(),
                b"\x1b[120;3u".to_vec(),
                b"z".to_vec(),
            ],
            "framed tokens, distinct Escape vs Alt, no reply bytes journaled"
        );

        // Teardown pops exactly the owned push before the channel closes.
        channel.eof().await.unwrap();
        let mut tail = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => tail.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        assert_eq!(
            count_bytes(&tail, kitty::KITTY_POP),
            1,
            "one pop restores the terminal on exit"
        );
        server.abort();
    }

    #[tokio::test]
    async fn kitty_opt_in_falls_back_when_the_push_does_not_take() {
        let hub = lobby_hub();
        let (mut events, capability) = kitty_stage(&hub, "ssh-kitty-fallback").await;
        let (port, server) = start_with_options(
            hub,
            test_store(),
            MAX_CONNECTIONS,
            SshServeOptions {
                kitty_keyboard: true,
            },
        )
        .await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        read_until_bytes(&mut channel, PROBE_QUERIES, Duration::from_secs(10)).await;
        channel.data(b"\x1b[?0u".as_slice()).await.unwrap();
        read_until_bytes(&mut channel, kitty::KITTY_PUSH, Duration::from_secs(10)).await;

        // A key typed during verification is held, then the flags answer
        // says the push did not take: the session must pop and fall back.
        channel.data(b"q".as_slice()).await.unwrap();
        channel.data(b"\x1b[?0u".as_slice()).await.unwrap();
        let popped =
            read_until_bytes(&mut channel, kitty::KITTY_POP, Duration::from_secs(10)).await;
        assert_eq!(
            count_bytes(&popped, kitty::KITTY_POP),
            1,
            "failed push is popped"
        );

        // The held key is delivered with its bytes untouched, and later
        // input keeps legacy chunk semantics.
        assert_eq!(collect_inputs(&mut events, 1).await, vec![b"q".to_vec()]);
        channel.data(b"hi".as_slice()).await.unwrap();
        assert_eq!(collect_inputs(&mut events, 1).await, vec![b"hi".to_vec()]);

        // And the fallback is final for this connection: no second push.
        let mut heard = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(700), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => heard.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        assert_eq!(
            count_bytes(&heard, kitty::KITTY_PUSH),
            0,
            "a refused terminal is not renegotiated"
        );
        server.abort();
    }

    #[tokio::test]
    async fn kitty_stays_off_without_the_server_opt_in() {
        let hub = lobby_hub();
        let (mut events, capability) = kitty_stage(&hub, "ssh-kitty-default").await;
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        read_until_bytes(&mut channel, PROBE_QUERIES, Duration::from_secs(10)).await;
        // The terminal would support kitty — but the default is legacy.
        channel.data(b"\x1b[?0u".as_slice()).await.unwrap();
        let mut heard = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(1200), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => heard.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        assert_eq!(
            count_bytes(&heard, kitty::KITTY_PUSH),
            0,
            "no negotiation without the opt-in"
        );
        channel.data(b"\x1b[97;5u".as_slice()).await.unwrap();
        assert_eq!(
            collect_inputs(&mut events, 1).await,
            vec![b"\x1b[97;5u".to_vec()],
            "legacy chunk forwarding is unchanged"
        );
        server.abort();
    }

    #[tokio::test]
    async fn kitty_stays_off_when_the_terminal_reports_no_support() {
        let hub = lobby_hub();
        let (mut events, capability) = kitty_stage(&hub, "ssh-kitty-unsupported").await;
        let (port, server) = start_with_options(
            hub,
            test_store(),
            MAX_CONNECTIONS,
            SshServeOptions {
                kitty_keyboard: true,
            },
        )
        .await;
        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;

        read_until_bytes(&mut channel, PROBE_QUERIES, Duration::from_secs(10)).await;
        // Only a cursor-position reply: no kitty keyboard evidence.
        channel.data(b"\x1b[12;40R".as_slice()).await.unwrap();
        let mut heard = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(1200), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => heard.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        assert_eq!(
            count_bytes(&heard, kitty::KITTY_PUSH),
            0,
            "no push on an unsupported terminal"
        );
        channel.data(b"ab".as_slice()).await.unwrap();
        assert_eq!(collect_inputs(&mut events, 1).await, vec![b"ab".to_vec()]);
        server.abort();
    }

    #[tokio::test]
    async fn a_shell_without_a_pty_sends_no_probe_bytes() {
        let hub = lobby_hub();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-no-pty".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;
        let session = connect(port, &capability).await;
        // No `request_pty`: the raw shell still works but owns no terminal.
        let mut channel = session.channel_open_session().await.unwrap();
        channel.request_shell(true).await.unwrap();

        let queries = String::from_utf8_lossy(PROBE_QUERIES).into_owned();
        let mut bytes = Vec::new();
        let _ = tokio::time::timeout(Duration::from_millis(600), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await;
        assert_eq!(
            sequence_count(&bytes, &queries),
            0,
            "a TTY-less caller must receive no probe bytes"
        );
        server.abort();
    }

    #[tokio::test]
    async fn a_refused_raw_shell_leaves_the_alternate_screen_and_repeats_its_error() {
        let (port, server) = start(lobby_hub()).await;
        let session = connect(port, &"0".repeat(64)).await;
        let mut channel = shell(&session).await;

        // A refused join ends the session server-side: the server writes the
        // leave sequence and closes the channel, so read until the close.
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => bytes.extend_from_slice(&data),
                    Some(_) => {}
                    None => break,
                }
            }
        })
        .await
        .expect("timed out waiting for the refused shell to close");

        assert_eq!(
            sequence_position(&bytes, ALT_SCREEN_ENTER),
            Some(0),
            "enter sequence was not the first output: {bytes:?}"
        );
        assert_eq!(
            sequence_count(&bytes, ALT_SCREEN_ENTER),
            1,
            "enter sequence must be written exactly once: {bytes:?}"
        );
        assert_eq!(
            sequence_count(&bytes, ALT_SCREEN_LEAVE),
            1,
            "leave sequence must be written exactly once: {bytes:?}"
        );
        let leave_at = sequence_position(&bytes, ALT_SCREEN_LEAVE).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let error_after_leave = text.rfind("join denied").expect("join error missing");
        assert!(
            error_after_leave > leave_at,
            "the last error must be re-sent after the leave sequence: {text:?}"
        );
        server.abort();
    }

    #[tokio::test]
    async fn a_command_shell_stays_on_the_primary_screen() {
        let hub = lobby_hub();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-cmd-alt".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;
        let session = connect_as(port, "cmd:", &capability).await;
        let mut channel = shell(&session).await;
        let mut text = String::new();
        tokio::time::timeout(Duration::from_secs(10), async {
            while text.len() < 32 {
                if let Some(ChannelMsg::Data { data }) = channel.wait().await {
                    text.push_str(&String::from_utf8_lossy(&data));
                }
            }
        })
        .await
        .expect("timed out waiting for the command prompt");
        assert!(
            !text
                .as_bytes()
                .windows(ALT_SCREEN_ENTER.len())
                .any(|window| window == ALT_SCREEN_ENTER.as_bytes())
        );
        assert!(
            !text
                .as_bytes()
                .windows(ALT_SCREEN_LEAVE.len())
                .any(|window| window == ALT_SCREEN_LEAVE.as_bytes())
        );
        server.abort();
    }

    #[test]
    fn dropped_input_notice_counts_and_quiet_zero() {
        assert_eq!(dropped_input_notice(0), None);
        // Below the threshold the viewer is not told yet: the drops stay
        // counted until they add up to a sustained loss.
        assert_eq!(dropped_input_notice(INPUT_DROP_NOTICE_BYTES - 1), None);
        let notice = dropped_input_notice(INPUT_DROP_NOTICE_BYTES).unwrap();
        assert!(notice.contains("1024"));
        assert!(notice.contains("dropped"));
    }

    #[test]
    fn dropped_input_notice_follows_the_shared_counter() {
        // Drive the counter exactly the way the russh handler does when the
        // queue refuses input mid-session: the shell must see those drops,
        // not the zero snapshot a copy taken at shell-open would hold.
        let counter = AtomicUsize::new(0);
        record_dropped_input(&counter, 600);
        assert_eq!(claim_dropped_input_notice(&counter), None);
        assert_eq!(
            counter.load(Ordering::Relaxed),
            600,
            "a below-threshold claim must leave the drops counted"
        );
        record_dropped_input(&counter, 600);
        let (bytes, notice) = claim_dropped_input_notice(&counter).unwrap();
        assert_eq!(bytes, 1200);
        assert!(notice.contains("1200"));
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        // The claim was the reset: nothing is reported twice.
        assert_eq!(claim_dropped_input_notice(&counter), None);
        // Drops counted after a claim are reported on their own.
        record_dropped_input(&counter, INPUT_DROP_NOTICE_BYTES);
        let (bytes, _) = claim_dropped_input_notice(&counter).unwrap();
        assert_eq!(bytes, INPUT_DROP_NOTICE_BYTES);
        // A notice that cannot be handed to the viewer restores its claim
        // (the send path adds the bytes back), so the same drops are
        // reported by the next successful claim instead of being lost.
        record_dropped_input(&counter, INPUT_DROP_NOTICE_BYTES);
        let (bytes, _) = claim_dropped_input_notice(&counter).unwrap();
        counter.fetch_add(bytes, Ordering::Relaxed);
        let (restored, _) = claim_dropped_input_notice(&counter).unwrap();
        assert_eq!(restored, INPUT_DROP_NOTICE_BYTES);
        assert_eq!(counter.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn a_full_ssh_input_queue_coalesces_and_delivers_the_latest_resize() {
        let (input, mut frames) = mpsc::channel(2);
        let pending_resize = Mutex::new(None);

        assert_eq!(
            queue_input_bytes(&input, &pending_resize, &[1]),
            InputQueueResult::Queued
        );
        assert_eq!(
            queue_input_bytes(&input, &pending_resize, &[2]),
            InputQueueResult::Queued
        );
        assert!(queue_resize(&input, &pending_resize, 80, 24));
        assert!(queue_resize(&input, &pending_resize, 120, 40));

        // Oracle: already-queued bytes remain first, the newest viewport is
        // delivered next, and later bytes resume after the resize.
        // New bytes cannot take the reserved slot and starve that viewport.
        assert_eq!(
            recv_input_frame(&mut frames, &pending_resize).await,
            Some(SshInputFrame::Bytes(vec![1]))
        );
        assert_eq!(
            queue_input_bytes(&input, &pending_resize, &[3]),
            InputQueueResult::Full
        );
        assert_eq!(
            recv_input_frame(&mut frames, &pending_resize).await,
            Some(SshInputFrame::Bytes(vec![2]))
        );
        assert_eq!(
            recv_input_frame(&mut frames, &pending_resize).await,
            Some(SshInputFrame::Resize(120, 40))
        );

        assert_eq!(
            queue_input_bytes(&input, &pending_resize, &[3]),
            InputQueueResult::Queued
        );
        assert_eq!(
            recv_input_frame(&mut frames, &pending_resize).await,
            Some(SshInputFrame::Bytes(vec![3]))
        );
    }

    #[test]
    fn dropped_input_warnings_rate_limit_a_flood_and_preserve_exact_totals() {
        // Oracle: a 10,000-packet flood produces two aggregate batches at most,
        // and both the warnings and viewer notice account for every byte.
        let start = Instant::now();
        let mut warnings = DroppedInputWarnings::default();
        let counter = AtomicUsize::new(0);
        let mut emitted = Vec::new();

        for _ in 0..10_000 {
            record_dropped_input(&counter, 16);
            if let Some(warning) = warnings.record(16, start) {
                emitted.push(warning);
            }
        }

        assert_eq!(emitted.len(), 1, "the flood must not log once per packet");
        if let Some(warning) = warnings.flush(start + INPUT_DROP_WARNING_INTERVAL) {
            emitted.push(warning);
        }
        let logged_bytes = emitted.iter().map(|warning| warning.bytes).sum::<u128>();
        assert_eq!(
            logged_bytes, 160_000,
            "warning batches preserve all lost bytes"
        );
        assert_eq!(emitted.last().unwrap().total_bytes, 160_000);
        assert!(
            emitted.len() <= 2,
            "the close-time flush adds at most one log"
        );

        let (noticed_bytes, notice) = claim_dropped_input_notice(&counter).unwrap();
        assert_eq!(
            noticed_bytes, 160_000,
            "the viewer notice keeps the exact total"
        );
        assert!(notice.contains("160000"));
    }

    proptest::proptest! {
        #[test]
        fn dropped_input_warning_batches_conserve_generated_packet_bytes(
            packets in proptest::collection::vec(1usize..4096, 0..1000)
        ) {
            // Oracle: every generated refused byte appears in one warning batch.
            let start = Instant::now();
            let mut warnings = DroppedInputWarnings::default();
            let mut emitted = Vec::new();
            for bytes in &packets {
                if let Some(warning) = warnings.record(*bytes, start) {
                    emitted.push(warning);
                }
            }
            if let Some(warning) = warnings.flush(start + INPUT_DROP_WARNING_INTERVAL) {
                emitted.push(warning);
            }

            let expected = packets.iter().map(|bytes| *bytes as u128).sum::<u128>();
            let logged = emitted.iter().map(|warning| warning.bytes).sum::<u128>();
            proptest::prop_assert_eq!(logged, expected);
            proptest::prop_assert_eq!(warnings.total_bytes, expected);
            proptest::prop_assert_eq!(warnings.pending_bytes, 0);
            proptest::prop_assert!(emitted.len() <= 2);
        }
    }

    #[test]
    fn explorer_notice_prepends_to_next_output_and_stays_quiet_below_threshold() {
        // Drive the shared counter exactly the way the russh handler does
        // for an explorer session whose input queue is full (#723).
        let counter = AtomicUsize::new(0);
        record_dropped_input(&counter, 600);
        let mut out = b"id> ".to_vec();
        assert_eq!(prepend_dropped_input_notice(&counter, &mut out), None);
        assert_eq!(out, b"id> ", "below-threshold drops stay quiet");
        assert_eq!(counter.load(Ordering::Relaxed), 600);

        record_dropped_input(&counter, 600);
        let mut out = b"id> ".to_vec();
        let claimed = prepend_dropped_input_notice(&counter, &mut out).unwrap();
        assert_eq!(claimed, 1200);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("[-- input dropped: 1200 bytes"), "{text}");
        assert!(text.ends_with("id> "), "notice precedes the next output");
        assert_eq!(counter.load(Ordering::Relaxed), 0);

        // A failed write restores the claim (run_explorer adds it back),
        // so the same drops are prepended again rather than lost.
        record_dropped_input(&counter, INPUT_DROP_NOTICE_BYTES);
        let mut out = Vec::new();
        let claimed = prepend_dropped_input_notice(&counter, &mut out).unwrap();
        counter.fetch_add(claimed, Ordering::Relaxed);
        let mut out = Vec::new();
        assert_eq!(
            prepend_dropped_input_notice(&counter, &mut out),
            Some(INPUT_DROP_NOTICE_BYTES)
        );
        assert!(!out.is_empty(), "notice alone is output worth sending");
    }

    #[tokio::test]
    async fn a_wrong_password_is_refused_inside_the_shell() {
        let (port, server) = start(lobby_hub()).await;

        let session = connect(port, &"0".repeat(64)).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        read_until(&mut channel, &mut terminal, "join denied").await;
        server.abort();
    }

    #[tokio::test]
    async fn a_shell_accepts_chat_and_reads_authorized_records_pages() {
        let hub = lobby_hub();
        let world = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .world()
            .clone();
        let mut events = world.subscribe();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-chat".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;
        let session = connect_as(port, "cmd:", &capability).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        read_until(&mut channel, &mut terminal, "world>").await;

        channel.data(&b"hello from SSH\r"[..]).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(event) = events.recv().await {
                    if matches!(event.kind, crate::world::WorldEventKind::Chat { .. }) {
                        break;
                    }
                }
            }
        })
        .await
        .expect("chat line was not sent to the world");
        channel.data(&b"/records\r"[..]).await.unwrap();
        read_until(&mut channel, &mut terminal, "records at sequence").await;
        server.abort();
    }

    #[tokio::test]
    async fn connections_over_the_limit_are_refused_at_auth() {
        let (port, server) = start_limited(lobby_hub(), test_store(), 1).await;

        let _first = connect(port, &"0".repeat(64)).await;
        let config = Arc::new(client::Config::default());
        let mut second = client::connect(config, ("127.0.0.1", port), TrustAll)
            .await
            .unwrap();
        assert!(
            !second
                .authenticate_password("", &"0".repeat(64))
                .await
                .unwrap()
                .success()
        );
        server.abort();
    }

    #[test]
    fn ssh_targets_parse_user_host_and_port() {
        let parse = |text: &str| text.parse::<SshTarget>();
        let target = |user: &str, host: &str, port| SshTarget {
            user: user.to_owned(),
            host: host.to_owned(),
            port,
        };
        assert_eq!(
            parse("example.org").unwrap(),
            target("id", "example.org", 22)
        );
        assert_eq!(
            parse("ada@example.org:2222").unwrap(),
            target("ada", "example.org", 2222)
        );
        assert_eq!(parse("[::1]:2022").unwrap(), target("id", "::1", 2022));
        assert_eq!(parse("me@[::1]").unwrap(), target("me", "::1", 22));
        assert_eq!(
            parse("me@[2001:db8::1]:2222").unwrap(),
            target("me", "2001:db8::1", 2222)
        );
        for bad in [
            "",
            "host:",
            "host:0",
            "[::1]:0",
            "host:+22",
            "host:-22",
            "host:٢٢",
            "host:99999",
            "::1",
            "[::1",
            "@host",
            "[::1]x",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // #3267: whitespace, control characters, and `/` in the user or
        // the host (the bracketed-IPv6 host included) refuse at parse
        // time instead of failing later inside russh.
        for bad in [
            "exam ple.org",
            "ada@exam ple.org",
            " @host",
            "ada @host",
            "ada@host ",
            "ada@ho/st",
            "a/b@example.org",
            "[:: 1]",
            "ada@[:: 1]",
            "ada@example.org\n.evil",
            "us\ter@host",
            "ada@ho\rst",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_exec_command_is_the_contracts_ssh_transport() {
        let contract = crate::shell_contract::ShellContract::embedded().unwrap();
        assert_eq!(
            contract.transports["ssh-exec"]["command"],
            WORLD_EXEC_COMMAND
        );
        assert_eq!(
            contract.transports["ssh-exec"]["envelope"],
            contract.transports["iroh"]["envelope"]
        );
    }

    /// A program whose view is the same for every viewer and every connection.
    struct Shown;

    impl crate::world::WorldProgram for Shown {
        fn view(&mut self, _viewer: &crate::world::Participant) -> anyhow::Result<Option<String>> {
            Ok(Some("shown".to_owned()))
        }
    }

    /// One world served over iroh and SSH at once.
    struct TwoTransports {
        world: WorldHandle,
        capability: String,
        port: u16,
        fingerprint: String,
        endpoint: iroh::Endpoint,
        addr: iroh::EndpointAddr,
        _router: iroh::protocol::Router,
        ssh: tokio::task::JoinHandle<std::io::Result<()>>,
    }

    async fn two_transports() -> TwoTransports {
        use iroh::endpoint::{RelayMode, presets};

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        world
            .install_program("ab".repeat(32), 5, Box::new(Shown))
            .await
            .unwrap();
        let (_, token) = world
            .issue("ada", crate::world::WorldScopes::GUEST)
            .await
            .unwrap();
        let hub = WorldHub::single(WorldService::new(world.clone(), Some("admin".to_owned())));

        let bind = || async {
            iroh::Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap()
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let fingerprint = host_key_fingerprint(&host_key);
        let host = bind().await;
        let router = iroh::protocol::Router::builder(host.clone())
            .accept(
                crate::world_net::WORLD_ALPN,
                crate::world_net::WorldProtocol::new(hub.clone()),
            )
            .accept(SSH_TUNNEL_ALPN, SshTunnelProtocol::with_port(port))
            .spawn();
        let addr = iroh::EndpointAddr::from_parts(
            host.id(),
            host.bound_sockets().iter().map(|a| {
                let ip = if a.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    a.ip()
                };
                iroh::TransportAddr::Ip(SocketAddr::new(ip, a.port()))
            }),
        );

        let ssh = tokio::spawn(serve_limited(
            listener,
            hub,
            host_key,
            test_store(),
            MAX_CONNECTIONS,
            SshServeOptions::default(),
        ));
        TwoTransports {
            world,
            capability: token.expose().to_owned(),
            port,
            fingerprint,
            endpoint: bind().await,
            addr,
            _router: router,
            ssh,
        }
    }

    impl TwoTransports {
        fn target(&self) -> SshTarget {
            SshTarget {
                user: "id".to_owned(),
                host: "127.0.0.1".to_owned(),
                port: self.port,
            }
        }

        fn trust(&self) -> HostKeyCheck {
            HostKeyCheck::Fingerprint(self.fingerprint.clone())
        }
    }

    /// The raw frame bodies a transport delivers, read in their own task so
    /// a test can wait for quiet without cancelling a read.
    struct RawFrames {
        frames: mpsc::UnboundedReceiver<Vec<u8>>,
    }

    impl RawFrames {
        fn read<R: tokio::io::AsyncRead + Unpin + Send + 'static>(mut recv: R) -> Self {
            let (tx, frames) = mpsc::unbounded_channel();
            tokio::spawn(async move {
                while let Ok(Some(body)) = crate::frames::read_frame_from(&mut recv).await {
                    if tx.send(body).is_err() {
                        break;
                    }
                }
            });
            Self { frames }
        }

        /// Every frame until the host has been quiet for a moment.
        async fn drain(&mut self) -> Vec<Vec<u8>> {
            let mut frames = Vec::new();
            while let Ok(Some(frame)) =
                tokio::time::timeout(Duration::from_millis(400), self.frames.recv()).await
            {
                frames.push(frame);
            }
            frames
        }
    }

    fn texts(frames: &[Vec<u8>]) -> Vec<String> {
        frames
            .iter()
            .map(|frame| String::from_utf8_lossy(frame).into_owned())
            .collect()
    }

    /// F13.2's exit test: one scripted session over iroh and over an SSH exec
    /// channel, in lockstep on one world, unwraps to the same frame bytes.
    #[tokio::test]
    async fn an_exec_channel_carries_the_same_frames_as_the_iroh_stream() {
        use crate::frames::{write_frame, write_frame_to};

        let host = two_transports().await;
        let iroh_client = crate::world_net::WorldClient::connect(&host.endpoint, host.addr.clone())
            .await
            .unwrap();
        let (conn, mut iroh_send, iroh_recv) = iroh_client.into_parts();
        let mut iroh_frames = RawFrames::read(iroh_recv);
        let (_connection, stream) = connect_frames(&host.target(), host.trust()).await.unwrap();
        let (ssh_recv, mut ssh_send) = tokio::io::split(stream);
        let mut ssh_frames = RawFrames::read(ssh_recv);

        let cap = &host.capability;
        let join = crate::world_net::route_frame(
            &serde_json::json!({
                "type": "join",
                "capability": cap,
                "expected_module_hash": "ab".repeat(32),
                "after": null
            }),
            Some("lobby"),
        );
        write_frame(&mut iroh_send, join.as_bytes()).await.unwrap();
        let iroh_joined = iroh_frames.drain().await;
        write_frame_to(&mut ssh_send, join.as_bytes())
            .await
            .unwrap();
        let ssh_joined = ssh_frames.drain().await;
        assert_eq!(texts(&iroh_joined), texts(&ssh_joined));
        assert!(
            iroh_frames.drain().await.is_empty(),
            "a second join is invisible"
        );

        // (who sends, frame): broadcasts reach both; replies go to whoever asked.
        let script = [
            (
                Some(true),
                serde_json::json!({"type": "chat", "text": "over iroh"}),
            ),
            (
                Some(false),
                serde_json::json!({"type": "input", "data_hex": "6869"}),
            ),
            (None, serde_json::json!({"type": "info", "capability": cap})),
            (
                None,
                serde_json::json!({"type": "records", "capability": cap}),
            ),
            (None, serde_json::json!({"type": "caps", "capability": cap})),
            (
                None,
                serde_json::json!({"type": "resize", "width": 40, "height": 10}),
            ),
            (
                None,
                serde_json::json!({"type": "chat", "text": "\u{1}bad"}),
            ),
            (None, serde_json::json!({"type": "teleport"})),
        ];
        let mut checked = 0;
        for (sender, frame) in script {
            let text = frame.to_string();
            if sender != Some(false) {
                write_frame(&mut iroh_send, text.as_bytes()).await.unwrap();
            }
            if sender != Some(true) {
                write_frame_to(&mut ssh_send, text.as_bytes())
                    .await
                    .unwrap();
            }
            let over_iroh = iroh_frames.drain().await;
            let over_ssh = ssh_frames.drain().await;
            assert!(!over_iroh.is_empty(), "{text}");
            assert_eq!(over_iroh, over_ssh, "{text}: {:?}", texts(&over_iroh));
            checked += over_iroh.len();
        }
        assert!(checked >= 10, "{checked}");
        // Only the chat and the input were journaled: the frames themselves
        // never touch it.
        let token = crate::world::JoinCapability::from_wire(cap.clone());
        let snapshot = host.world.snapshot(token.clone()).await.unwrap();
        // The install, the chat, the input, and each side's sanitized chat.
        assert_eq!(snapshot.current_sequence, 5);
        drop(ssh_send);
        drop(ssh_frames);
        conn.close(0_u32.into(), b"done");
        tokio::time::sleep(Duration::from_millis(200)).await;
        let after = host.world.snapshot(token).await.unwrap();
        assert_eq!(after.current_sequence, snapshot.current_sequence);
        host.ssh.abort();
    }

    #[tokio::test]
    async fn the_exec_transport_refuses_other_commands_untrusted_keys_and_oversized_frames() {
        let host = two_transports().await;

        // An unknown key is refused, and the error names its fingerprint.
        let Err(error) = connect_frames(
            &host.target(),
            HostKeyCheck::Fingerprint("SHA256:not-the-key".to_owned()),
        )
        .await
        else {
            panic!("an untrusted key was accepted");
        };
        let error = error.to_string();
        assert!(error.contains(&host.fingerprint), "{error}");
        let empty = tempfile::NamedTempFile::new().unwrap();
        assert!(
            connect_frames(
                &host.target(),
                HostKeyCheck::KnownHosts(empty.path().to_owned())
            )
            .await
            .is_err()
        );

        // Any other exec command, and a second session on one connection, fail.
        let session = connect(host.port, "").await;
        let mut channel = session.channel_open_session().await.unwrap();
        channel.exec(true, "sh -c id").await.unwrap();
        assert!(matches!(
            channel.wait().await,
            Some(russh::ChannelMsg::Failure)
        ));
        let mut channel = session.channel_open_session().await.unwrap();
        channel.exec(true, WORLD_EXEC_COMMAND).await.unwrap();
        assert!(matches!(
            channel.wait().await,
            Some(russh::ChannelMsg::Success)
        ));
        let mut second = session.channel_open_session().await.unwrap();
        second.exec(true, WORLD_EXEC_COMMAND).await.unwrap();
        assert!(matches!(
            second.wait().await,
            Some(russh::ChannelMsg::Failure)
        ));

        // A length over the frame limit ends the session unread, as on iroh.
        let too_long = u32::try_from(crate::frames::MAX_FRAME_BYTES + 1)
            .unwrap()
            .to_be_bytes();
        channel.data(&too_long[..]).await.unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match channel.wait().await {
                    Some(russh::ChannelMsg::Eof | russh::ChannelMsg::Close) | None => break,
                    Some(_) => {}
                }
            }
        })
        .await;
        assert!(ended.is_ok(), "the session did not end");

        // A login grants nothing on the frame channel: a bad capability is refused.
        let (_connection, stream) = connect_frames(&host.target(), host.trust()).await.unwrap();
        let (recv, mut send) = tokio::io::split(stream);
        let mut frames = RawFrames::read(recv);
        crate::frames::write_frame_to(&mut send, br#"{"type":"join","capability":"1.forged"}"#)
            .await
            .unwrap();
        let reply = frames.drain().await;
        assert_eq!(
            texts(&reply),
            [r#"{"type":"error","message":"join denied"}"#]
        );
        host.ssh.abort();
    }

    /// F13.3: an SSH client reaches the world SSH server through iroh only —
    /// no TCP route to it is used after the tunnel connects.
    #[tokio::test]
    async fn ssh_reaches_the_world_through_the_iroh_tunnel() {
        let host = two_transports().await;
        let conn = crate::connectivity::connect(&host.endpoint, host.addr.clone(), SSH_TUNNEL_ALPN)
            .await
            .unwrap();
        let (send, recv) = conn.open_bi().await.unwrap();
        let stream = tokio::io::join(recv, send);
        let config = Arc::new(client::Config::default());
        let mut session = client::connect_stream(config, stream, TrustAll)
            .await
            .unwrap();
        assert!(
            session
                .authenticate_password("", host.capability.as_str())
                .await
                .unwrap()
                .success()
        );
        // Inside the tunnel the frame transport works as usual.
        let mut channel = session.channel_open_session().await.unwrap();
        channel.exec(true, WORLD_EXEC_COMMAND).await.unwrap();
        assert!(matches!(
            channel.wait().await,
            Some(russh::ChannelMsg::Success)
        ));
        let join = crate::world_net::route_frame(
            &serde_json::json!({
                "type": "join",
                "capability": host.capability,
                "expected_module_hash": "ab".repeat(32),
                "after": null
            }),
            Some("lobby"),
        );
        channel
            .data(
                crate::frames::encode_frame(join.as_bytes())
                    .unwrap()
                    .as_slice(),
            )
            .await
            .unwrap();
        let mut buffer = crate::frames::FrameBuffer::default();
        let frame = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match channel.wait().await {
                    Some(russh::ChannelMsg::Data { data }) => {
                        buffer.push(&data);
                        if let Some(crate::frames::Decoded::Frame(body)) = buffer.next_frame() {
                            break String::from_utf8(body).unwrap();
                        }
                    }
                    other => panic!("tunnel closed early: {other:?}"),
                }
            }
        })
        .await
        .unwrap();
        assert!(frame.contains("\"type\":\"snapshot\""), "{frame}");
        conn.close(0_u32.into(), b"done");
        host.ssh.abort();
    }

    #[test]
    fn terminal_shell_frames_conform_to_the_shell_contract() {
        use crate::shell_contract::{Phase, ShellContract};
        let contract = ShellContract::embedded().unwrap();
        let check = |frame: &str, phase| {
            let value: serde_json::Value = serde_json::from_str(frame).unwrap();
            contract
                .check_client_frame(&value, phase)
                .map(str::to_owned)
                .unwrap_or_else(|error| panic!("{frame}: {error}"))
        };
        for (world, command_mode) in [(None, false), (Some("arena"), true)] {
            let login = Login {
                world: world.map(str::to_owned),
                capability: "cap".to_owned(),
                explore: false,
                command_mode,
                key: None,
            };
            assert_eq!(
                check(
                    &join_frame(&login, &ActiveModule::default()),
                    Phase::Opening
                ),
                "join"
            );
        }
        for input in [
            SshInputFrame::Bytes(b"\x1b[A".to_vec()),
            SshInputFrame::Resize(80, 24),
            SshInputFrame::Resize(0, 0),
            SshInputFrame::Resize(4000, 1000),
        ] {
            check(&raw_frame(&input), Phase::Joined);
        }
        let mut sent = Vec::new();
        for line in [
            "hello",
            "/input 00ff",
            "/records",
            "/records key-",
            "/stats",
            "/caps",
            "/logs",
            "/help",
            "/documents",
            "/document a.md",
            "/nope",
            "/quit",
        ] {
            let command = world_command(line).unwrap();
            if let Some(frame) = command_frame(&command, "cap") {
                sent.push(check(&frame, Phase::Joined));
            }
        }
        let more = WorldCommand::RecordsContinue {
            prefix: None,
            after: "k".to_owned(),
        };
        sent.push(check(&command_frame(&more, "cap").unwrap(), Phase::Joined));
        sent.push(check(
            &serde_json::json!({
                "type": "form_result",
                "form_id": "form-1",
                "presentation_token": "0123456789abcdef0123456789abcdef",
                "action": "submit",
                "values": {"name": "Ada"}
            })
            .to_string(),
            Phase::Joined,
        ));
        let more_documents = WorldCommand::DocumentsContinue {
            prefix: None,
            after: "a.md".to_owned(),
        };
        sent.push(check(
            &command_frame(&more_documents, "cap").unwrap(),
            Phase::Joined,
        ));
        assert_eq!(
            sent,
            [
                "chat",
                "input",
                "records",
                "records",
                "info",
                "caps",
                "documents",
                "document",
                "records",
                "form_result",
                "documents"
            ]
        );
        let status = serde_json::json!({
            "type": "form_result_status",
            "form_id": "form-1",
            "ok": false,
            "presentation_token": "fedcba9876543210fedcba9876543210",
            "error": "bad_args",
            "reason": "field_invalid",
        });
        assert_eq!(
            contract.check_server_frame(&status).unwrap(),
            "form_result_status"
        );
    }

    #[test]
    fn terminal_text_drops_control_characters_but_keeps_lines() {
        assert_eq!(
            terminal_text("a\x1b]52;c;AAAA\x07b\r\nc\td"),
            "a]52;c;AAAAb\r\nc\td"
        );
    }

    #[test]
    fn terminal_text_drops_format_characters_but_keeps_layout() {
        // Bidi overrides and zero-width characters never reach the terminal,
        // even without any control character present (#3455 Phase 3b).
        assert_eq!(terminal_text("a\u{202e}b"), "ab");
        assert_eq!(terminal_text("a\u{200b}b"), "ab");
        assert_eq!(terminal_text("a\u{feff}b"), "ab");
        // The shared Cf set is the gate, not a bidi-only subset.
        assert!(!terminal_text("\u{00ad}").chars().any(|c| c == '\u{00ad}'));
        // Layout survivors are unchanged: LF/TAB are kept (as CRLF/TAB).
        assert_eq!(terminal_text("a\nb\tc"), "a\r\nb\tc");
        // Ordinary text, including non-joiner emoji bases, is byte-identical.
        assert_eq!(terminal_text("naïve-✦サーバー"), "naïve-✦サーバー");
    }

    #[test]
    fn test_form_retry_alias_preserves_the_original_view_token_across_retries() {
        let first = form_retry_alias(None, "form-1", "T0", "T1");
        assert_eq!(
            first,
            ("form-1".to_owned(), "T0".to_owned(), "T1".to_owned())
        );
        // The guest still renders T0; a second rejection advances the
        // current token but must keep T0 as the view alias.
        let second = form_retry_alias(Some(&first), "form-1", "T1", "T2");
        assert_eq!(
            second,
            ("form-1".to_owned(), "T0".to_owned(), "T2".to_owned())
        );
        // A different form, or a rejected token that is not the current
        // retry token, starts a fresh alias from the rejected token.
        let other = form_retry_alias(Some(&second), "form-2", "T9", "T10");
        assert_eq!(
            other,
            ("form-2".to_owned(), "T9".to_owned(), "T10".to_owned())
        );
        let stale = form_retry_alias(Some(&second), "form-1", "T7", "T8");
        assert_eq!(
            stale,
            ("form-1".to_owned(), "T7".to_owned(), "T8".to_owned())
        );
    }

    #[test]
    fn test_unchanged_form_view_does_not_repaint_away_echoed_partial_answer() {
        let mut form = crate::world_presentation::FormSurface {
            version: 1,
            form_id: "form-1".to_owned(),
            revision: 1,
            presentation_token: Some("T0".to_owned()),
            title: "Profile".to_owned(),
            fields: vec![],
            branches: vec![],
            actions: vec![],
        };
        assert!(!form_view_is_unchanged(None, &form));
        assert!(form_view_is_unchanged(Some(&form), &form));
        form.presentation_token = Some("T1".to_owned());
        assert!(!form_view_is_unchanged(
            Some(&crate::world_presentation::FormSurface {
                version: 1,
                form_id: "form-1".to_owned(),
                revision: 1,
                presentation_token: Some("T0".to_owned()),
                title: "Profile".to_owned(),
                fields: vec![],
                branches: vec![],
                actions: vec![],
            }),
            &form
        ));
    }

    #[test]
    fn test_closed_retried_form_suppresses_original_view_token() {
        let first = form_retry_alias(None, "form-1", "T0", "T1");
        let retry = form_retry_alias(Some(&first), "form-1", "T1", "T2");
        let closed = form_closed_aliases("form-1", "T2", Some(&retry));

        assert!(closed.contains(&"T0".to_owned()));
        assert!(closed.contains(&"T2".to_owned()));
        assert!(!form_closed_aliases("form-2", "T2", Some(&retry)).contains(&"T0".to_owned()));
    }

    #[test]
    fn test_form_answer_frame_survives_recv_cancellation() {
        let mut pending = Some("encoded-form-result".to_owned());

        let inbound = take_pending_form_answer(&mut pending);

        assert!(
            matches!(inbound, Some(Inbound::Text(ref frame)) if frame == "encoded-form-result")
        );
        assert!(pending.is_none());
    }

    #[test]
    fn test_form_crlf_suppression_handles_split_packet_and_preserves_next_input() {
        let mut backlog = VecDeque::new();
        let mut after_cr = true;
        assert!(!discard_form_lf_after_cr(&mut backlog, &mut after_cr));
        assert!(after_cr);

        backlog.extend([b'\n', b'/']);
        assert!(discard_form_lf_after_cr(&mut backlog, &mut after_cr));
        assert!(!after_cr);
        assert_eq!(backlog, VecDeque::from([b'/']));

        let mut backlog = VecDeque::from([b'x']);
        let mut after_cr = true;
        assert!(discard_form_lf_after_cr(&mut backlog, &mut after_cr));
        assert!(!after_cr);
        assert_eq!(backlog, VecDeque::from([b'x']));
    }

    #[test]
    fn test_invalid_form_line_discards_suffix_before_next_answer() {
        let mut backlog: VecDeque<u8> = b"\x1b/can".iter().copied().collect();
        let mut line = Vec::new();
        let mut after_cr = false;
        let mut echo_pending = Vec::new();
        assert!(matches!(
            consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending),
            FormInputProgress::Invalid { .. }
        ));
        assert!(!discard_form_input_line(&mut backlog, &mut after_cr));
        backlog.extend(b"cel\n/help\n".iter().copied());
        assert!(discard_form_input_line(&mut backlog, &mut after_cr));
        assert_eq!(backlog, b"/help\n".iter().copied().collect::<VecDeque<_>>());
        let FormInputProgress::Complete { line, .. } =
            consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending)
        else {
            panic!("the next line should remain available")
        };
        assert_eq!(line, b"/help");
    }

    #[tokio::test]
    async fn form_input_fetch_filters_startup_probe_replies() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut probe = Some(SshProbe {
            demux: ProbeDemux::new(),
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
        });
        // A cursor-position reply arrives first, then the user's answer.
        tx.send(SshInputFrame::Bytes(b"\x1b[1;1R".to_vec()))
            .await
            .unwrap();
        tx.send(SshInputFrame::Bytes(b"{\"action\":\"submit\"}\n".to_vec()))
            .await
            .unwrap();
        match recv_bytes_through_probe(&mut rx, &mut probe, &mut None).await {
            FormBytes::Bytes(bytes) => {
                assert_eq!(bytes, b"{\"action\":\"submit\"}\n".to_vec())
            }
            _ => panic!("expected the filtered user bytes"),
        }
        assert!(
            probe.is_some(),
            "probe window stays open until its deadline"
        );

        // At the deadline the window closes and held partial-prefix
        // bytes are returned as input.
        let (tx2, mut rx2) = mpsc::channel(4);
        let mut probe2 = Some(SshProbe {
            demux: ProbeDemux::new(),
            deadline: tokio::time::Instant::now(),
        });
        tx2.send(SshInputFrame::Bytes(b"\x1b[".to_vec()))
            .await
            .unwrap();
        match recv_bytes_through_probe(&mut rx2, &mut probe2, &mut None).await {
            FormBytes::Bytes(bytes) => assert_eq!(bytes, b"\x1b[".to_vec()),
            _ => panic!("expected held bytes at probe expiry"),
        }
        assert!(probe2.is_none());
    }

    #[test]
    fn test_terminal_form_presenter_renders_and_encodes_submit_and_cancel() {
        use crate::world_presentation::{FormAction, FormActionKind, FormField, FormSurface};

        let form = FormSurface {
            version: 1,
            form_id: "ssh-form".to_owned(),
            revision: 1,
            presentation_token: Some("0123456789abcdef0123456789abcdef".to_owned()),
            title: "Profile".to_owned(),
            fields: vec![
                FormField::Text {
                    id: "user_name".to_owned(),
                    label: "Name".to_owned(),
                    required: true,
                    max_length: 30,
                },
                FormField::Choice {
                    id: "tool".to_owned(),
                    label: "Tool".to_owned(),
                    required: true,
                    options: vec!["👩‍💻".to_owned()],
                },
            ],
            branches: vec![],
            actions: vec![
                FormAction {
                    id: "submit".to_owned(),
                    label: "Save".to_owned(),
                    kind: FormActionKind::Submit,
                },
                FormAction {
                    id: "cancel".to_owned(),
                    label: "Cancel".to_owned(),
                    kind: FormActionKind::Cancel,
                },
            ],
        };
        let prompt = terminal_text(&terminal_form_prompt(&form));
        assert!(prompt.contains("Name — user_name [text; required=true; max_length=30]"));
        assert!(prompt.contains("\\u200d"));
        assert!(prompt.contains("cancel — Cancel (cancel)"));
        assert!(!prompt.contains('\u{001b}'));

        let submit = terminal_form_answer_frame(
            &form,
            r#"{"action":"submit","values":{"user_name":"Ada","tool":"👩‍💻"}}"#,
        )
        .unwrap();
        let submit: serde_json::Value = serde_json::from_str(&submit).unwrap();
        assert_eq!(submit["type"], "form_result");
        assert_eq!(submit["form_id"], "ssh-form");
        assert_eq!(
            submit["presentation_token"],
            "0123456789abcdef0123456789abcdef"
        );
        assert_eq!(submit["action"], "submit");
        assert_eq!(submit["values"]["user_name"], "Ada");
        assert_eq!(submit["values"]["tool"], "👩‍💻");

        let cancel = terminal_form_answer_frame(&form, "/cancel").unwrap();
        let cancel: serde_json::Value = serde_json::from_str(&cancel).unwrap();
        assert_eq!(cancel["action"], "cancel");
        assert_eq!(cancel["values"], serde_json::json!({}));
    }

    #[test]
    fn test_form_input_preserves_packet_remainder_and_edits_utf8_characters() {
        let mut backlog: VecDeque<u8> = b"/cancel\n/help\n".iter().copied().collect();
        let mut line = Vec::new();
        let mut after_cr = false;
        let mut echo_pending = Vec::new();
        let FormInputProgress::Complete { line: first, .. } =
            consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending)
        else {
            panic!("first complete line should be returned")
        };
        assert_eq!(first, b"/cancel");
        let FormInputProgress::Complete { line: second, .. } =
            consume_form_input(&mut backlog, &mut line, &mut after_cr, &mut echo_pending)
        else {
            panic!("the packet remainder should stay available")
        };
        assert_eq!(second, b"/help");

        let mut backlog: VecDeque<u8> = "é\u{8}x\n".as_bytes().iter().copied().collect();
        let mut after_cr = false;
        let FormInputProgress::Complete { line, echo } = consume_form_input(
            &mut backlog,
            &mut Vec::new(),
            &mut after_cr,
            &mut echo_pending,
        ) else {
            panic!("edited UTF-8 line should be complete")
        };
        assert_eq!(line, b"x");
        assert_eq!(echo, "é\x08 \x08x\r\n".as_bytes());

        let mut backlog: VecDeque<u8> = b"a\xe2\x08\n".iter().copied().collect();
        let mut after_cr = false;
        let mut echo_pending = Vec::new();
        let FormInputProgress::Complete { line, .. } = consume_form_input(
            &mut backlog,
            &mut Vec::new(),
            &mut after_cr,
            &mut echo_pending,
        ) else {
            panic!("backspace should remove only the incomplete UTF-8 scalar")
        };
        assert_eq!(line, b"a");
    }

    #[test]
    fn world_line_buffer_handles_fragmented_packets_and_crlf_once() {
        let mut input = WorldLineBuffer::default();
        assert_eq!(input.push(b"hel"), [] as [WorldCommand; 0]);
        assert_eq!(
            input.push(b"lo\r"),
            vec![WorldCommand::Chat("hello".into())]
        );
        assert_eq!(input.push(b"\n"), [] as [WorldCommand; 0]);
        assert_eq!(
            input.push(b"next\n"),
            vec![WorldCommand::Chat("next".into())]
        );
    }

    #[test]
    fn world_lines_map_commands_without_echoing_or_treating_empty_as_chat() {
        assert_eq!(world_command(""), None);
        assert_eq!(
            world_command("hi there"),
            Some(WorldCommand::Chat("hi there".into()))
        );
        assert_eq!(
            world_command("/input 00aF"),
            Some(WorldCommand::Input("00af".into()))
        );
        assert_eq!(
            world_command("/records abc"),
            Some(WorldCommand::Records {
                prefix: Some("abc".into())
            })
        );
        assert_eq!(
            world_command("/documents notes"),
            Some(WorldCommand::Documents {
                prefix: Some("notes".into())
            })
        );
        assert_eq!(
            world_command("/document notes.md"),
            Some(WorldCommand::Document("notes.md".into()))
        );
        assert_eq!(world_command("/help"), Some(WorldCommand::Help));
        assert_eq!(world_command("/quit"), Some(WorldCommand::Quit));
        assert_eq!(world_command("/stats"), Some(WorldCommand::Stats));
        assert_eq!(world_command("/caps"), Some(WorldCommand::Caps));
        assert_eq!(
            world_command("/logs"),
            Some(WorldCommand::Logs { seconds: None })
        );
        assert_eq!(
            world_command("/logs 5"),
            Some(WorldCommand::Logs { seconds: Some(5) })
        );
        assert_eq!(
            world_command("/input nope"),
            Some(WorldCommand::Message("usage: /input <hex>".into()))
        );
    }

    /// #5873 section 3 / #7616 acceptance: the flow verbs reach every surface
    /// through the same shared parser, so the SSH command mode sees exactly
    /// the actions the parser produced — and none of them is emitted as a
    /// chat message or a shell frame the world program cannot mean.
    #[test]
    fn the_flow_verbs_map_identically_on_the_ssh_surface() {
        use crate::world_line::parse_line;
        for line in [
            "/anchor id://abc",
            "/anchor id://abc anchored-to-part",
            "/anchor confirm 2",
            "/anchor list",
            "/talk id://abc",
            "/anchors the design doc",
            "/resolve thread-9",
            "/resolve thread-9 into id://abc",
            "/queue",
            "/flush",
        ] {
            let command = world_command(line).unwrap_or_else(|| panic!("{line}: no command"));
            // The surface is a faithful mirror of the shared parse.
            let expected = match parse_line(line).unwrap() {
                crate::world_line::WorldLine::Anchor { target, relation } => {
                    WorldCommand::Anchor { target, relation }
                }
                crate::world_line::WorldLine::AnchorConfirm { proposal } => {
                    WorldCommand::AnchorConfirm { proposal }
                }
                crate::world_line::WorldLine::AnchorList => WorldCommand::AnchorList,
                crate::world_line::WorldLine::Talk { target } => WorldCommand::Talk { target },
                crate::world_line::WorldLine::Anchors { target } => {
                    WorldCommand::Anchors { target }
                }
                crate::world_line::WorldLine::Resolve { thread, into } => {
                    WorldCommand::Resolve { thread, into }
                }
                crate::world_line::WorldLine::Queue => WorldCommand::Queue,
                crate::world_line::WorldLine::Flush => WorldCommand::Flush,
                other => panic!("{line}: parser produced {other:?}"),
            };
            assert_eq!(command, expected, "{line}");
            // And no flow verb is forwarded to the world program as a frame.
            assert_eq!(command_frame(&command, "cap"), None, "{line}");
        }
    }

    #[test]
    fn world_line_buffer_discards_overlong_line_until_newline() {
        let mut input = WorldLineBuffer::default();
        assert_eq!(
            input.push(&vec![b'x'; MAX_LINE + 1]),
            [] as [WorldCommand; 0]
        );
        assert_eq!(
            input.push(b"tail\nokay\n"),
            vec![WorldCommand::Chat("okay".into())]
        );
    }

    #[test]
    fn world_line_buffer_drops_fragmented_terminal_control_strings() {
        let mut input = WorldLineBuffer::default();
        assert_eq!(input.push(b"safe\x1b]52;c;secret"), [] as [WorldCommand; 0]);
        assert_eq!(
            input.push(b"\x07still safe\r\n"),
            vec![WorldCommand::Chat("safestill safe".into())]
        );
    }

    #[test]
    fn records_render_as_bounded_json_safe_terminal_text() {
        let records: crate::world::Records =
            serde_json::from_str(r#"{"a\u001b[31m":{"n":1},"b":"line\nvalue"}"#).unwrap();
        let text = render_records(&records, 7, Some("b"));
        assert!(text.contains("sequence 7"));
        assert!(text.contains("\"a\\u001b[31m\" = {\"n\":1}"));
        assert!(text.contains("\"b\" = \"line\\nvalue\""));
        assert!(text.contains("more records; fetching next page"));
        assert!(text.len() <= MAX_RECORDS_TERMINAL_BYTES);
    }

    /// The `/records` drain is bounded in total, not just per page: the per-page
    /// cap is [`MAX_RECORDS_TERMINAL_BYTES`], but a world with many records must
    /// also stop after [`MAX_RECORDS_TOTAL_BYTES`] across pages.
    #[test]
    fn the_records_drain_is_bounded_in_total_as_well_as_per_page() {
        // A single page is truncated at the per-page cap, so a page never
        // exceeds it...
        let one_page = render_records(&records_of(4096), 1, None);
        assert!(
            one_page.len() <= MAX_RECORDS_TERMINAL_BYTES + 64,
            "one page stays under the per-page cap: {}",
            one_page.len()
        );
        // ...and the whole drain has a larger, but still finite, total cap, so
        // a many-page world stops instead of streaming without bound.
        const {
            assert!(
                MAX_RECORDS_TOTAL_BYTES > MAX_RECORDS_TERMINAL_BYTES,
                "the total cap must exceed the per-page cap"
            )
        };
        const {
            assert!(
                MAX_RECORDS_TOTAL_BYTES < usize::MAX / 4,
                "the total cap must be finite"
            )
        };
    }

    #[test]
    fn records_cursor_must_be_a_string_that_advances() {
        // Issue #6615: the SSH /records drain trusted `next_after`
        // unchecked — a non-string cursor silently read as a complete
        // listing, and a repeated/empty cursor re-requested the same
        // page ~18,700 times until the rendered-byte cap stopped it.
        // Oracle: the world_net records cursor contract (#6505/#6578)
        // — the cursor must be a string and must strictly advance.
        let cursor =
            |value: serde_json::Value, produced_by: &str| records_cursor(Some(&value), produced_by);

        // Absent and null both mean the host has no more pages.
        assert_eq!(records_cursor(None, ""), RecordsCursor::End);
        assert_eq!(cursor(serde_json::Value::Null, "k1"), RecordsCursor::End);

        // A normal multi-page drain: each cursor advances past the
        // one that produced the page, then the listing ends.
        assert_eq!(
            cursor(serde_json::json!("k1"), ""),
            RecordsCursor::Advance("k1".to_owned())
        );
        assert_eq!(
            cursor(serde_json::json!("k2"), "k1"),
            RecordsCursor::Advance("k2".to_owned())
        );
        assert_eq!(records_cursor(None, "k2"), RecordsCursor::End);

        // Present but not a string: a malformed page, never End.
        for bad in [
            serde_json::json!(123),
            serde_json::json!(true),
            serde_json::json!({"key": "k1"}),
            serde_json::json!(["k1"]),
        ] {
            assert_eq!(
                cursor(bad, ""),
                RecordsCursor::Malformed,
                "non-string cursor must be malformed"
            );
        }

        // A cursor that does not advance stops the drain: the empty
        // cursor on the first page, a repeat of the producing
        // cursor, and a step backwards.
        assert_eq!(cursor(serde_json::json!(""), ""), RecordsCursor::Stalled);
        assert_eq!(
            cursor(serde_json::json!("k1"), "k1"),
            RecordsCursor::Stalled
        );
        assert_eq!(
            cursor(serde_json::json!("k0"), "k1"),
            RecordsCursor::Stalled
        );
    }

    #[cfg(test)]
    fn records_of(count: usize) -> crate::world::Records {
        (0..count)
            .map(|i| (format!("key-{i:04}"), serde_json::json!({"n": i})))
            .collect()
    }

    async fn put_document(store: &iroh_blobs::api::Store, name: &str, bytes: Vec<u8>) {
        let outcome = store.blobs().add_bytes(bytes).await.unwrap();
        store.tags().set(name, outcome.hash).await.unwrap();
    }

    #[tokio::test]
    async fn document_reader_limits_names_sizes_and_binary_content() {
        let store = test_store();
        put_document(&store, "notes.md", b"# hello\ntext".to_vec()).await;
        put_document(&store, "image.txt", vec![0xff, 0x00]).await;
        put_document(&store, "large.txt", vec![b'x'; MAX_DOCUMENT_BYTES + 1]).await;
        put_document(&store, ".private.md", b"hidden".to_vec()).await;
        put_document(&store, "evil\nworld.md", b"terminal injection".to_vec()).await;
        put_document(&store, "résumé.md", b"unicode ok".to_vec()).await;
        assert!(
            read_public_document(&store, "notes.md")
                .await
                .unwrap()
                .contains("# hello")
        );
        assert_eq!(
            read_public_document(&store, "missing.md").await,
            Err(DocumentError::Missing)
        );
        assert_eq!(
            read_public_document(&store, "image.txt").await,
            Err(DocumentError::Binary)
        );
        assert_eq!(
            read_public_document(&store, "large.txt").await,
            Err(DocumentError::TooLarge)
        );
        assert_eq!(
            read_public_document(&store, ".private.md").await,
            Err(DocumentError::InvalidName)
        );
        assert_eq!(
            read_public_document(&store, "../notes.md").await,
            Err(DocumentError::InvalidName)
        );
        assert_eq!(
            read_public_document(&store, "evil\nworld.md").await,
            Err(DocumentError::InvalidName)
        );
        assert!(
            read_public_document(&store, "résumé.md")
                .await
                .unwrap()
                .contains("unicode ok")
        );
        let listing = list_public_documents(&store, Some("notes")).await.unwrap();
        assert!(listing.contains("notes.md"));
        assert!(!listing.contains(".private.md"));
        assert!(!listing.contains("image.txt"));
        let all = list_public_documents(&store, None).await.unwrap();
        assert!(all.contains("résumé.md"));
        assert!(!all.contains("evil\nworld.md"));
    }

    #[tokio::test]
    async fn a_shell_lists_and_views_read_only_documents_from_its_server_store() {
        let store = test_store();
        put_document(
            &store,
            "guide.md",
            b"# SSH guide\nhello\x1b[2Jworld".to_vec(),
        )
        .await;
        put_document(&store, ".internal.md", b"hidden".to_vec()).await;
        let hub = lobby_hub();
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-docs".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start_with_store(hub, store).await;
        let session = connect_as(port, "cmd:", &capability).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        read_until(&mut channel, &mut terminal, "world>").await;
        channel.data(&b"/documents guide\r"[..]).await.unwrap();
        read_until(&mut channel, &mut terminal, "guide.md").await;
        assert!(!terminal.screen().contents().contains(".internal.md"));
        channel.data(&b"/document guide.md\r"[..]).await.unwrap();
        read_until(&mut channel, &mut terminal, "# SSH guide").await;
        assert!(!terminal.screen().contents().contains("\x1b[2J"));
        server.abort();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_shell_plays_the_world_with_incremental_ansi_views() {
        use iroh_blobs::store::mem::MemStore;

        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world, Some("admin".to_owned())).with_blob_store(blobs);
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = crate::world_session::module_hash(&wasm);
        service
            .install_wasm(Some("admin"), wasm, 99, &hash)
            .await
            .unwrap();
        let hub = WorldHub::single(service);
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(&invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;

        let session = connect(port, &capability).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        let initial = read_until_screen_bytes(&mut channel, &mut terminal, "count=0").await;
        assert!(initial.windows(3).any(|window| window == b"[2J"));
        channel.data(&b"inc"[..]).await.unwrap();
        // The initial PTY resize may still be queued after the first view and
        // correctly forces one more full repaint. Consume that recovery frame
        // before checking a stable, consecutive update.
        let _resize_recovery =
            read_until_screen_bytes(&mut channel, &mut terminal, "count=1").await;
        channel.data(&b"inc"[..]).await.unwrap();
        let update = read_until_screen_bytes(&mut channel, &mut terminal, "count=2").await;
        assert!(
            !update.windows(3).any(|window| window == b"[2J"),
            "subsequent screen update should not clear and repaint the terminal"
        );
        assert!(
            update.len() < initial.len(),
            "sparse update was {} bytes, initial full frame was {} bytes",
            update.len(),
            initial.len()
        );
        server.abort();
    }

    /// Proving test for tracker #796 item 9-6: an SSH `window-change`
    /// request must reach the session as a resize and refit the shell view
    /// to the new viewport size (drafted on #796 from task 6509; landed once
    /// the ssh feature compiled again after #3962).
    /// A program whose view is one fixed 4x2 ASCII screen.
    struct FixedScreenSsh;

    impl crate::world::WorldProgram for FixedScreenSsh {
        fn view(&mut self, _viewer: &crate::world::Participant) -> anyhow::Result<Option<String>> {
            Ok(Some(
                r#"{"kind":"screen","version":1,"width":4,"height":2,"rows":["abcd","wxyz"]}"#
                    .to_owned(),
            ))
        }
    }

    #[tokio::test]
    async fn a_window_change_refits_the_shell_view_to_the_new_size() {
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(FixedScreenSsh),
        );
        let (_, capability) = world
            .issue(
                "player".to_owned(),
                crate::world::WorldScopes::from_names(["join", "input"]).unwrap(),
            )
            .await
            .unwrap();
        let hub = WorldHub::single(WorldService::new(world, Some("admin".to_owned())));
        let (port, server) = start(hub).await;
        let session = connect(port, capability.expose()).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        // The pty opens at 80x24, so the whole 4x2 screen is shown first.
        read_until(&mut channel, &mut terminal, "wxyz").await;
        assert!(terminal.screen().contents().contains("abcd"));

        // A terminal window change must reach the session as a resize and
        // refit the view: 2x1 keeps only the first two cells of row one.
        channel.window_change(2, 1, 0, 0).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let contents = terminal.screen().contents();
                if contents.contains("ab") && !contents.contains("wxyz") {
                    break;
                }
                match channel.wait().await {
                    Some(ChannelMsg::Data { data }) => terminal.process(&data),
                    Some(_) => {}
                    None => panic!("shell closed before the refitted view"),
                }
            }
        })
        .await
        .expect("timed out waiting for the refitted view");
        let contents = terminal.screen().contents();
        assert!(contents.contains("ab"), "{contents:?}");
        assert!(!contents.contains("cd"), "{contents:?}");
        server.abort();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_shell_plays_the_world_in_command_mode_using_input_command() {
        use iroh_blobs::store::mem::MemStore;

        let blobs: iroh_blobs::api::Store = MemStore::new().into();
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world, Some("admin".to_owned())).with_blob_store(blobs);
        let wasm = include_bytes!("../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = crate::world_session::module_hash(&wasm);
        service
            .install_wasm(Some("admin"), wasm, 99, &hash)
            .await
            .unwrap();
        let hub = WorldHub::single(service);
        let invite = hub
            .lease(None, Some("admin"))
            .await
            .unwrap()
            .service()
            .invite(Some("admin"), "ssh-cmd".to_owned(), None, None)
            .await
            .unwrap();
        let capability = serde_json::to_value(&invite).unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let (port, server) = start(hub).await;

        let session = connect_as(port, "cmd:", &capability).await;
        let mut channel = shell(&session).await;
        let mut terminal = vt100::Parser::default();
        read_until(&mut channel, &mut terminal, "count=0").await;
        channel.data(&b"/input 696e63\r"[..]).await.unwrap();
        read_until(&mut channel, &mut terminal, "count=1").await;
        // `/stats` sends `info` from the joined session; the host answers it
        // (it used to refuse it as "already joined").
        channel.data(&b"/stats\r"[..]).await.unwrap();
        read_until(&mut channel, &mut terminal, "current_sequence").await;
        assert!(
            !terminal.screen().contents().contains("already joined"),
            "{}",
            terminal.screen().contents()
        );
        server.abort();
    }

    #[test]
    fn ssh_media_surface_renders_kitty_sixel_and_degrades_to_text_projection() {
        use crate::world_presentation::{MediaItem, MediaSort, MediaSurface};
        use crate::world_terminal::TerminalProfile;

        // Synthesize a valid 2x2 RGB PNG image blob.
        let img = image::RgbImage::from_fn(2, 2, |x, y| {
            image::Rgb([u8::try_from(x * 100).unwrap(), u8::try_from(y * 100).unwrap(), 180])
        });
        let mut png_bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();
        let hash = blake3::hash(&png_bytes);

        let media = MediaSurface {
            version: 1,
            title: Some("Gallery".to_owned()),
            items: vec![
                MediaItem {
                    id: "still-1".to_owned(),
                    label: "Hero".to_owned(),
                    sort: MediaSort::Image,
                    artifact: hash.to_hex().to_string(),
                    width: Some(2),
                    height: Some(2),
                    duration_ms: None,
                },
                MediaItem {
                    id: "clip-1".to_owned(),
                    label: "Intro Video".to_owned(),
                    sort: MediaSort::Video,
                    artifact: "video-no-blob".to_owned(),
                    width: Some(640),
                    height: Some(360),
                    duration_ms: Some(1500),
                },
            ],
        };
        let fetched = vec![(hash, png_bytes)];

        // 1. Kitty graphics presenter uses present_content_still (APC \x1b_G...).
        let mut kitty_presenter = TierPresenter::for_mode(
            TerminalProfile {
                kitty_graphics: true,
                kitty_png: true,
                synchronized_output: true,
                ..TerminalProfile::default()
            },
            DisplayMode::Auto,
        );
        let mut next_id = 1;
        let kitty_out = render_media_surface_with_bytes(
            &media,
            Some(&mut kitty_presenter),
            &fetched,
            &mut next_id,
            (80, 24),
        );
        assert!(kitty_out.contains("\x1b_G"), "expected Kitty APC sequence: {kitty_out:?}");
        assert!(kitty_out.contains("Intro Video"));

        // 2. Sixel presenter uses present_image (DCS \x1bPq...).
        let mut sixel_presenter = TierPresenter::for_mode(
            TerminalProfile {
                sixel_graphics: true,
                synchronized_output: true,
                ..TerminalProfile::default()
            },
            DisplayMode::Auto,
        );
        let sixel_out = render_media_surface_with_bytes(
            &media,
            Some(&mut sixel_presenter),
            &fetched,
            &mut next_id,
            (80, 24),
        );
        assert!(sixel_out.contains("\x1bPq"), "expected Sixel DCS sequence: {sixel_out:?}");

        // 3. No graphics capability degrades cleanly to text_projection with zero escapes.
        let fallback_out =
            render_media_surface_with_bytes(&media, None, &fetched, &mut next_id, (80, 24));
        assert!(!fallback_out.contains('\x1b'));
        assert!(fallback_out.contains("Gallery"));
        assert!(fallback_out.contains("Hero"));
        assert!(fallback_out.contains("Intro Video"));
    }

    #[test]
    fn ssh_semantic_lowering_honors_unicode_and_text_display_mode() {
        use crate::world_presentation::SemanticSurface;

        assert!(!ssh_unicode_enabled(
            DisplayMode::Text,
            Some("xterm-256color"),
            Some("en_US.UTF-8"),
            None
        ));
        assert!(ssh_unicode_enabled(
            DisplayMode::Auto,
            Some("xterm-256color"),
            Some("en_US.UTF-8"),
            None
        ));
        assert!(!ssh_unicode_enabled(
            DisplayMode::Auto,
            Some("xterm-256color"),
            Some("en_US.UTF-8"),
            Some("C")
        ));

        let sem: SemanticSurface = serde_json::from_value(serde_json::json!({
            "version": 1,
            "title": "Status",
            "root": {
                "kind": "page",
                "children": [
                    { "kind": "text", "text": "All systems nominal" },
                    { "kind": "list", "children": [{ "kind": "item", "text": "Node A" }] }
                ]
            },
            "actions": []
        }))
        .unwrap();

        let rich = lower_semantic_terminal_ssh(&sem, true, true);
        assert!(rich.contains('─'));
        assert!(rich.contains("\x1b[1m"));

        let text_mode = lower_semantic_terminal_ssh(&sem, false, false);
        assert!(!text_mode.contains('\x1b'));
        assert!(!text_mode.contains('─'));
        assert!(text_mode.contains("------"));
    }

    #[test]
    fn ssh_semantic_lowering_strips_ansi_osc_and_bidi_from_title_and_body() {
        use crate::world_presentation::SemanticSurface;

        let sem: SemanticSurface = serde_json::from_value(serde_json::json!({
            "version": 1,
            "title": "Alert\x1b]2;pwn\x07\x1b[31m\u{202E}Title",
            "root": {
                "kind": "page",
                "children": [
                    { "kind": "text", "text": "Body\x1b]2;pwn\x07\x1b[31m\u{202E}Safe" },
                    { "kind": "list", "children": [{ "kind": "item", "text": "Item\u{202E}\x1b]52;c;QUFB\x07" }] }
                ]
            },
            "actions": []
        }))
        .unwrap();

        // DisplayMode::Text (ansi = false, unicode = false): zero ESC, BEL, or format/bidi chars.
        let text_mode = lower_semantic_terminal_ssh(&sem, false, false);
        assert!(!text_mode.contains('\x1b'), "raw ESC leaked in text mode: {text_mode:?}");
        assert!(!text_mode.contains('\x07'), "raw BEL leaked in text mode: {text_mode:?}");
        assert!(
            !text_mode.chars().any(crate::is_format_char),
            "Unicode format/bidi char leaked in text mode: {text_mode:?}"
        );
        assert!(text_mode.contains("Alert"));
        assert!(text_mode.contains("Body"));

        // ANSI mode (ansi = true, unicode = true): only host bold wrapper escapes, zero BEL or format chars.
        let rich = lower_semantic_terminal_ssh(&sem, true, true);
        let without_host_bold = rich.replace("\x1b[1m", "").replace("\x1b[0m", "");
        assert!(
            !without_host_bold.contains('\x1b'),
            "guest ESC leaked in ANSI mode: {rich:?}"
        );
        assert!(!rich.contains('\x07'), "raw BEL leaked in ANSI mode: {rich:?}");
        assert!(
            !rich.chars().any(crate::is_format_char),
            "Unicode format/bidi char leaked in ANSI mode: {rich:?}"
        );
    }

    #[test]
    fn ssh_sgr_1006_mouse_parser_and_arrow_fallback() {
        let press = parse_sgr_mouse_packet(b"\x1b[<0;12;5M").unwrap();
        assert_eq!(
            press,
            SgrMouseEvent {
                button: 0,
                col: 12,
                row: 5,
                pressed: true
            }
        );
        let release = parse_sgr_mouse_packet(b"\x1b[<0;12;5m").unwrap();
        assert!(!release.pressed);

        // Scroll wheel up/down map to arrow keys for arrow-only apps.
        assert_eq!(translate_sgr_mouse_input(b"\x1b[<64;10;8M"), b"\x1b[A");
        assert_eq!(translate_sgr_mouse_input(b"\x1b[<65;10;8M"), b"\x1b[B");
        // Non-mouse input passes through unchanged.
        assert_eq!(translate_sgr_mouse_input(b"hello"), b"hello");
    }

    #[test]
    fn ssh_audio_bell_emits_bel_only_when_opted_in_and_not_text_mode() {
        assert_eq!(ssh_bell_prefix(false, DisplayMode::Auto), "");
        assert_eq!(ssh_bell_prefix(true, DisplayMode::Auto), "\x07");
        assert_eq!(ssh_bell_prefix(true, DisplayMode::Alternate), "\x07");
        assert_eq!(ssh_bell_prefix(true, DisplayMode::Text), "");
    }
}
