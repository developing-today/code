//! RFC 854 / 857 / 858 / 1073 / 1091 Telnet platform server (`roc-telnet`).
//!
//! Supports:
//! - IAC option negotiation (`ECHO`, `SGA`, `NAWS` window size, `TTYPE`).
//! - Interactive ANSI mode and NVT line mode (zero `0x1B` escapes).
//! - `#13929 Q4` plaintext security gate: refuses non-loopback plaintext binds
//!   or remote peers unless explicitly allowed for an encrypted overlay tunnel.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::{Result, ensure};
use id_core::world_presentation::{WorldSurface, parse_surface};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Telnet IAC command byte (255).
pub const IAC: u8 = 255;
/// Telnet WILL option negotiation byte (251).
pub const WILL: u8 = 251;
/// Telnet WONT option negotiation byte (252).
pub const WONT: u8 = 252;
/// Telnet DO option negotiation byte (253).
pub const DO: u8 = 253;
/// Telnet DONT option negotiation byte (254).
pub const DONT: u8 = 254;
/// Telnet subnegotiation begin byte (250).
pub const SB: u8 = 250;
/// Telnet subnegotiation end byte (240).
pub const SE: u8 = 240;

/// RFC 857 ECHO option.
pub const OPT_ECHO: u8 = 1;
/// RFC 858 Suppress Go Ahead option.
pub const OPT_SGA: u8 = 3;
/// RFC 1091 Terminal Type option.
pub const OPT_TTYPE: u8 = 24;
/// RFC 1073 Negotiate About Window Size option.
pub const OPT_NAWS: u8 = 31;

/// RFC 1091 `TTYPE` subnegotiation `IS` command byte (0).
pub const TTYPE_IS: u8 = 0;
/// RFC 1091 `TTYPE` subnegotiation `SEND` command byte (1).
pub const TTYPE_SEND: u8 = 1;

/// Security configuration enforcing the `#13929 Q4` plaintext Telnet gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelnetSecurityPolicy {
    /// Permit non-loopback peers ONLY when running behind an encrypted overlay
    /// (e.g., `WireGuard` / Tailscale / `ZeroTier`). Defaults to `false`.
    pub allow_encrypted_overlay_plaintext: bool,
}

impl TelnetSecurityPolicy {
    /// Validate that `addr` is permitted under the `#13929 Q4` plaintext gate.
    ///
    /// # Errors
    ///
    /// Rejects any non-loopback IP address when
    /// `allow_encrypted_overlay_plaintext` is `false`.
    pub fn check_peer(&self, addr: IpAddr) -> Result<()> {
        ensure!(
            addr.is_loopback() || self.allow_encrypted_overlay_plaintext,
            "refusing plaintext Telnet on non-loopback address {addr} (#13929 Q4 plaintext gate)"
        );
        Ok(())
    }
}

/// Negotiated Telnet client state (RFC 1073 NAWS + RFC 1091 TTYPE).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelnetClientState {
    /// Negotiated terminal width in columns.
    pub width: u16,
    /// Negotiated terminal height in rows.
    pub height: u16,
    /// Negotiated terminal type string, if reported via `TTYPE`.
    pub ttype: Option<String>,
    /// Line-oriented NVT mode (no ANSI escape bytes emitted).
    pub line_mode: bool,
}

impl Default for TelnetClientState {
    fn default() -> Self {
        Self {
            width: 80,
            height: 24,
            ttype: None,
            line_mode: false,
        }
    }
}

/// Initial server IAC negotiation greeting (`WILL ECHO`, `WILL SGA`,
/// `DO NAWS`, `DO TTYPE`).
#[must_use]
pub fn initial_iac_greeting(line_mode: bool) -> Vec<u8> {
    if line_mode {
        vec![IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE]
    } else {
        vec![
            IAC, WILL, OPT_ECHO, IAC, WILL, OPT_SGA, IAC, DO, OPT_NAWS, IAC, DO, OPT_TTYPE,
        ]
    }
}

const MAX_SB_BYTES: usize = 512;
const MAX_LINE_BYTES: usize = 65_536;

#[derive(Debug, Default)]
enum ParsePhase {
    #[default]
    Data,
    Iac,
    OptionCmd(u8),
    SbData,
    SbIac,
}

#[derive(Debug, Default)]
struct IacChunkOutcome {
    payload: Vec<u8>,
    request_ttype: bool,
    naws_updates: Vec<(u16, u16)>,
    ttype_updates: Vec<String>,
}

#[derive(Debug, Default)]
struct TelnetConnectionParser {
    phase: ParsePhase,
    sb_buf: Vec<u8>,
}

impl TelnetConnectionParser {
    fn feed(&mut self, raw: &[u8], state: &mut TelnetClientState) -> IacChunkOutcome {
        let mut outcome = IacChunkOutcome {
            payload: Vec::with_capacity(raw.len()),
            ..IacChunkOutcome::default()
        };
        for &b in raw {
            match self.phase {
                ParsePhase::Data => {
                    if b == IAC {
                        self.phase = ParsePhase::Iac;
                    } else {
                        outcome.payload.push(b);
                    }
                }
                ParsePhase::Iac => match b {
                    IAC => {
                        outcome.payload.push(IAC);
                        self.phase = ParsePhase::Data;
                    }
                    WILL | WONT | DO | DONT => {
                        self.phase = ParsePhase::OptionCmd(b);
                    }
                    SB => {
                        self.sb_buf.clear();
                        self.phase = ParsePhase::SbData;
                    }
                    _ => {
                        self.phase = ParsePhase::Data;
                    }
                },
                ParsePhase::OptionCmd(cmd) => {
                    if cmd == WILL && b == OPT_TTYPE {
                        outcome.request_ttype = true;
                    }
                    self.phase = ParsePhase::Data;
                }
                ParsePhase::SbData => {
                    if b == IAC {
                        self.phase = ParsePhase::SbIac;
                    } else if self.sb_buf.len() < MAX_SB_BYTES {
                        self.sb_buf.push(b);
                    }
                }
                ParsePhase::SbIac => match b {
                    IAC => {
                        if self.sb_buf.len() < MAX_SB_BYTES {
                            self.sb_buf.push(IAC);
                        }
                        self.phase = ParsePhase::SbData;
                    }
                    SE => {
                        self.finish_sb(state, &mut outcome);
                        self.sb_buf.clear();
                        self.phase = ParsePhase::Data;
                    }
                    _ => {
                        self.sb_buf.clear();
                        self.phase = ParsePhase::Data;
                    }
                },
            }
        }
        outcome
    }

    fn finish_sb(&self, state: &mut TelnetClientState, outcome: &mut IacChunkOutcome) {
        let Some((&opt, payload)) = self.sb_buf.split_first() else {
            return;
        };
        if opt == OPT_NAWS && payload.len() >= 4 {
            let w = u16::from_be_bytes([payload[0], payload[1]]);
            let h = u16::from_be_bytes([payload[2], payload[3]]);
            if w > 0 {
                state.width = w.min(240);
            }
            if h > 0 {
                state.height = h.min(100);
            }
            if w > 0 || h > 0 {
                outcome.naws_updates.push((state.width, state.height));
            }
        } else if opt == OPT_TTYPE && payload.len() >= 2 && payload[0] == TTYPE_IS {
            let clean: String = String::from_utf8_lossy(&payload[1..])
                .chars()
                .filter(|&c| !c.is_control())
                .collect();
            let name = clean.trim().to_owned();
            if !name.is_empty() {
                state.ttype = Some(name.clone());
                outcome.ttype_updates.push(name);
            }
        }
    }
}

/// Strip RFC 854 IAC command and subnegotiation sequences from `raw`, updating
/// `state` on `NAWS` (`OPT_NAWS`) and `TTYPE` (`OPT_TTYPE`) subnegotiations and
/// returning clean payload bytes.
#[must_use]
pub fn parse_iac_stream(raw: &[u8], state: &mut TelnetClientState) -> Vec<u8> {
    let mut parser = TelnetConnectionParser::default();
    parser.feed(raw, state).payload
}

/// Pure app callback for a standalone Telnet world session.
pub trait TelnetAppDriver: Send + Sync {
    /// Return initial view string.
    fn init_view(&self) -> String;
    /// Apply one UTF-8 input chunk or line and return updated view string.
    fn handle_input(&self, input: &str) -> String;
    /// Optional callback invoked on every valid RFC 1073 `NAWS` window-size frame.
    fn on_resize(&self, _width: u16, _height: u16) -> Option<String> {
        None
    }
    /// Optional callback invoked on every valid RFC 1091 `TTYPE IS` frame.
    fn on_ttype(&self, _ttype: &str) -> Option<String> {
        None
    }
}

fn strip_ansi_and_controls(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let _ = chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            let _ = chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if ch == '\u{009b}' {
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
            continue;
        }
        if !ch.is_control() || ch == ' ' {
            out.push(ch);
        }
    }
    out
}

/// Format a view string for NVT/Telnet transmission (using CRLF newlines;
/// strictly escape-free when `line_mode` is `true`).
#[must_use]
pub fn format_telnet_view(raw_view: &str, line_mode: bool) -> String {
    let text = match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Screen(screen))) if !line_mode => screen.text_projection(),
        Ok(Some(surface)) => surface.text_projection(),
        _ => raw_view.to_owned(),
    };
    let mut out = String::new();
    for line in text.lines() {
        let clean = if line_mode {
            strip_ansi_and_controls(line)
        } else {
            line.to_owned()
        };
        out.push_str(&clean);
        out.push_str("\r\n");
    }
    out
}

struct SharedTelnetDriver(Arc<dyn TelnetAppDriver>);

impl TelnetAppDriver for SharedTelnetDriver {
    fn init_view(&self) -> String {
        self.0.init_view()
    }

    fn handle_input(&self, input: &str) -> String {
        self.0.handle_input(input)
    }

    fn on_resize(&self, width: u16, height: u16) -> Option<String> {
        self.0.on_resize(width, height)
    }

    fn on_ttype(&self, ttype: &str) -> Option<String> {
        self.0.on_ttype(ttype)
    }
}

/// Serve Telnet connections on `listener` with a fresh per-connection
/// [`TelnetAppDriver`] constructed by `factory`, enforcing `policy` on both
/// bind address and every accepted peer.
pub async fn serve_telnet_sessions<F>(
    listener: TcpListener,
    factory: F,
    policy: TelnetSecurityPolicy,
    line_mode: bool,
) -> Result<()>
where
    F: Fn() -> Box<dyn TelnetAppDriver> + Send + Sync + 'static,
{
    let local_addr = listener.local_addr()?;
    policy.check_peer(local_addr.ip())?;

    loop {
        let (mut stream, peer) = listener.accept().await?;
        if policy.check_peer(peer.ip()).is_err() {
            let _ = stream.shutdown().await;
            continue;
        }
        let drv = factory();
        tokio::spawn(handle_telnet_connection(stream, drv, line_mode));
    }
}

/// Serve Telnet connections on `listener`, enforcing `policy` on both bind
/// address and every accepted peer.
pub async fn serve_telnet(
    listener: TcpListener,
    driver: Arc<dyn TelnetAppDriver>,
    policy: TelnetSecurityPolicy,
    line_mode: bool,
) -> Result<()> {
    serve_telnet_sessions(
        listener,
        move || -> Box<dyn TelnetAppDriver> { Box::new(SharedTelnetDriver(Arc::clone(&driver))) },
        policy,
        line_mode,
    )
    .await
}

async fn handle_telnet_connection(
    mut stream: TcpStream,
    driver: Box<dyn TelnetAppDriver>,
    line_mode: bool,
) {
    let mut state = TelnetClientState {
        line_mode,
        ..TelnetClientState::default()
    };
    if stream
        .write_all(&initial_iac_greeting(line_mode))
        .await
        .is_err()
    {
        let _ = stream.shutdown().await;
        return;
    }
    let opening = format_telnet_view(&driver.init_view(), line_mode);
    if stream.write_all(opening.as_bytes()).await.is_err() {
        let _ = stream.shutdown().await;
        return;
    }

    let mut parser = TelnetConnectionParser::default();
    let mut ttype_requested = false;
    let mut line_buf = Vec::new();
    let mut dropping_oversize_line = false;
    let mut buf = [0u8; 2048];

    'session: loop {
        let Ok(n) = stream.read(&mut buf).await else {
            break 'session;
        };
        if n == 0 {
            if !dropping_oversize_line && !line_buf.is_empty() {
                let input = String::from_utf8_lossy(&line_buf)
                    .trim_end_matches(['\r', '\n', '\0'])
                    .to_owned();
                if !input.is_empty() && !input.eq_ignore_ascii_case("/quit") {
                    let view = format_telnet_view(&driver.handle_input(&input), line_mode);
                    let _ = stream.write_all(view.as_bytes()).await;
                }
            }
            break 'session;
        }

        let outcome = parser.feed(&buf[..n], &mut state);
        if outcome.request_ttype && !ttype_requested {
            if stream
                .write_all(&[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE])
                .await
                .is_err()
            {
                break 'session;
            }
            ttype_requested = true;
        }
        for (w, h) in outcome.naws_updates {
            if let Some(msg) = driver.on_resize(w, h) {
                let view = format_telnet_view(&msg, line_mode);
                if stream.write_all(view.as_bytes()).await.is_err() {
                    break 'session;
                }
            }
        }
        for ttype in outcome.ttype_updates {
            if let Some(msg) = driver.on_ttype(&ttype) {
                let view = format_telnet_view(&msg, line_mode);
                if stream.write_all(view.as_bytes()).await.is_err() {
                    break 'session;
                }
            }
        }

        if outcome.payload.is_empty() {
            continue;
        }
        let mut slice = outcome.payload.as_slice();
        while !slice.is_empty() {
            if dropping_oversize_line {
                if let Some(pos) = slice.iter().position(|&b| b == b'\n') {
                    dropping_oversize_line = false;
                    slice = &slice[pos + 1..];
                } else {
                    break;
                }
                continue;
            }

            if let Some(nl_pos) = slice.iter().position(|&b| b == b'\n') {
                if line_buf.len().saturating_add(nl_pos) <= MAX_LINE_BYTES {
                    line_buf.extend_from_slice(&slice[..nl_pos]);
                    slice = &slice[nl_pos + 1..];
                    let input = String::from_utf8_lossy(&line_buf)
                        .trim_end_matches(['\r', '\n', '\0'])
                        .to_owned();
                    line_buf.clear();
                    if input.eq_ignore_ascii_case("/quit") {
                        break 'session;
                    }
                    let view = format_telnet_view(&driver.handle_input(&input), line_mode);
                    if stream.write_all(view.as_bytes()).await.is_err() {
                        break 'session;
                    }
                } else {
                    line_buf.clear();
                    line_buf.shrink_to(1024);
                    slice = &slice[nl_pos + 1..];
                    let err_view =
                        format_telnet_view("ERROR: input line exceeds maximum length", line_mode);
                    if stream.write_all(err_view.as_bytes()).await.is_err() {
                        break 'session;
                    }
                }
            } else if line_buf.len().saturating_add(slice.len()) <= MAX_LINE_BYTES {
                line_buf.extend_from_slice(slice);
                break;
            } else {
                line_buf.clear();
                line_buf.shrink_to(1024);
                dropping_oversize_line = true;
                let err_view =
                    format_telnet_view("ERROR: input line exceeds maximum length", line_mode);
                if stream.write_all(err_view.as_bytes()).await.is_err() {
                    break 'session;
                }
                break;
            }
        }
    }
    let _ = stream.shutdown().await;
}

/// Line-delimited world-session transport over a Telnet connection
/// (#18621): each NVT line is one session frame (the JSON one-object-per-
/// frame protocol of [`crate::world_session`]), with IAC negotiation
/// sequences stripped on receipt via [`parse_iac_stream`]. Unlike the
/// standalone app driver above, this carrier runs the real world
/// session: the peer joins with a capability and shares the world's
/// authority and journal, exactly as on WebSocket, Iroh or SSH.
pub struct TelnetSessionIo {
    reader: tokio::io::BufReader<tokio::io::ReadHalf<TcpStream>>,
    writer: tokio::io::WriteHalf<TcpStream>,
    state: TelnetClientState,
}

impl TelnetSessionIo {
    /// Wrap one accepted Telnet stream as a world-session transport.
    #[must_use]
    pub fn new(stream: TcpStream) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            reader: tokio::io::BufReader::new(read_half),
            writer: write_half,
            state: TelnetClientState {
                line_mode: true,
                ..TelnetClientState::default()
            },
        }
    }
}

impl crate::world_session::SessionIo for TelnetSessionIo {
    fn recv(&mut self) -> impl std::future::Future<Output = crate::world_session::Inbound> + Send {
        use tokio::io::AsyncBufReadExt as _;
        async move {
            let mut raw = Vec::new();
            match self.reader.read_until(b'\n', &mut raw).await {
                Ok(0) => crate::world_session::Inbound::Closed,
                Ok(_) => {
                    let payload = parse_iac_stream(&raw, &mut self.state);
                    let text = String::from_utf8_lossy(&payload).into_owned();
                    let text = text.trim_end_matches(['\r', '\n']).to_owned();
                    if text.len() > crate::frames::MAX_FRAME_BYTES {
                        crate::world_session::Inbound::Oversized
                    } else if text.is_empty() {
                        // A bare negotiation/keepalive line carries no
                        // frame; read the next line instead.
                        Box::pin(self.recv()).await
                    } else {
                        crate::world_session::Inbound::Text(text)
                    }
                }
                Err(_) => crate::world_session::Inbound::Closed,
            }
        }
    }

    fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
        async move {
            let mut bytes = frame.into_bytes();
            bytes.extend_from_slice(b"\r\n");
            self.writer.write_all(&bytes).await.is_ok() && self.writer.flush().await.is_ok()
        }
    }
}

/// Serve world sessions on a Telnet `listener` (#18621): every accepted
/// connection runs [`crate::world_session::run_session_with`] against
/// `hub` with `carrier = Telnet`, so the world's declared
/// [`crate::multi_transport::WorldJoinPolicy`] gates its joins — a world
/// requiring a higher tier refuses Telnet joins with the policy's named
/// reason, or admits them read-only when it allows that. The `#13929 Q4`
/// plaintext gate (`policy`) is enforced on the bind address and every
/// peer, exactly as for the standalone app listener.
///
/// # Errors
///
/// Returns an error when the Q4 gate rejects the bind address, or when
/// the listener itself fails.
pub async fn serve_telnet_world_sessions(
    listener: TcpListener,
    hub: crate::world_hub::WorldHub,
    policy: TelnetSecurityPolicy,
    join_policy: Option<crate::multi_transport::WorldJoinPolicy>,
) -> Result<()> {
    let local_addr = listener.local_addr()?;
    policy.check_peer(local_addr.ip())?;
    loop {
        let (stream, peer) = listener.accept().await?;
        if policy.check_peer(peer.ip()).is_err() {
            continue;
        }
        let hub = hub.clone();
        tokio::spawn(async move {
            let mut io = TelnetSessionIo::new(stream);
            let config = crate::world_session::SessionConfig {
                carrier: Some(crate::multi_transport::CarrierKind::Telnet),
                join_policy,
                ..crate::world_session::SessionConfig::default()
            };
            crate::world_session::run_session_with(&hub, &mut io, config).await;
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    #[test]
    fn enforces_q4_plaintext_non_loopback_gate() {
        let strict = TelnetSecurityPolicy::default();
        assert!(strict.check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST)).is_ok());
        assert!(strict.check_peer(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_ok());
        assert!(
            strict
                .check_peer(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)))
                .is_err()
        );

        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };
        assert!(
            overlay
                .check_peer(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)))
                .is_ok()
        );
    }

    #[test]
    fn parses_naws_and_ttype_iac_subnegotiations() {
        let mut state = TelnetClientState::default();
        let mut bytes = vec![
            IAC, SB, OPT_NAWS, 0, 120, 0, 40, IAC, SE, IAC, SB, OPT_TTYPE, 0,
        ];
        bytes.extend_from_slice(b"xterm-256color");
        bytes.extend_from_slice(&[IAC, SE]);
        bytes.extend_from_slice(b"hello");
        let payload = parse_iac_stream(&bytes, &mut state);
        assert_eq!(payload, b"hello");
        assert_eq!(state.width, 120);
        assert_eq!(state.height, 40);
        assert_eq!(state.ttype.as_deref(), Some("xterm-256color"));
    }

    #[test]
    fn line_mode_emits_zero_ansi_escape_bytes() {
        let out = format_telnet_view("\x1b[31mHello\x1b[0m\nWorld", true);
        assert!(!out.contains('\x1b'));
        assert!(out.contains("World\r\n"));
    }

    #[test]
    fn streaming_parser_handles_chunk_splits_and_iac_escaping_in_sb() {
        let mut parser = TelnetConnectionParser::default();
        let mut state = TelnetClientState::default();
        // Width 255 (0x00, 0xFF escaped as 0xFF 0xFF -> clamped to 240), Height 30, plus WILL TTYPE.
        let wire = [
            IAC, WILL, OPT_TTYPE, IAC, SB, OPT_NAWS, 0, IAC, IAC, 0, 30, IAC, SE, b'o', b'k',
        ];
        let mut payload = Vec::new();
        let mut saw_ttype_req = false;
        let mut naws_events = Vec::new();
        for chunk in wire.chunks(2) {
            let outcome = parser.feed(chunk, &mut state);
            payload.extend_from_slice(&outcome.payload);
            saw_ttype_req |= outcome.request_ttype;
            naws_events.extend(outcome.naws_updates);
        }
        assert!(saw_ttype_req);
        assert_eq!(naws_events, vec![(240, 30)]);
        assert_eq!(payload, b"ok");
        assert_eq!(state.width, 240);
        assert_eq!(state.height, 30);
    }

    struct IsolatedSessionDriver {
        count: AtomicU32,
    }

    impl IsolatedSessionDriver {
        const fn new() -> Self {
            Self {
                count: AtomicU32::new(0),
            }
        }
    }

    impl TelnetAppDriver for IsolatedSessionDriver {
        fn init_view(&self) -> String {
            "\x1b[32mWELCOME\x1b[0m".to_owned()
        }

        fn handle_input(&self, input: &str) -> String {
            let next = self.count.fetch_add(1, Ordering::Relaxed) + 1;
            format!("count={next}:{input}")
        }

        fn on_resize(&self, width: u16, height: u16) -> Option<String> {
            Some(format!("NAWS={width}x{height}"))
        }

        fn on_ttype(&self, ttype: &str) -> Option<String> {
            Some(format!("TTYPE={ttype}"))
        }
    }

    async fn read_until_contains(stream: &mut TcpStream, acc: &mut Vec<u8>, needle: &[u8]) {
        let mut buf = [0u8; 1024];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while !acc.windows(needle.len()).any(|w| w == needle) {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let n = tokio::time::timeout(remaining, stream.read(&mut buf))
                .await
                .expect("timed out waiting for telnet bytes")
                .unwrap();
            assert!(n > 0, "unexpected EOF before finding {needle:?}");
            acc.extend_from_slice(&buf[..n]);
        }
    }

    #[tokio::test]
    async fn serve_telnet_sessions_handshake_80x24_ttype_isolation_and_q4_gate() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_telnet_sessions(
            listener,
            || -> Box<dyn TelnetAppDriver> { Box::new(IsolatedSessionDriver::new()) },
            TelnetSecurityPolicy::default(),
            true,
        ));

        let mut c1 = TcpStream::connect(addr).await.unwrap();
        let mut r1 = Vec::new();
        read_until_contains(&mut c1, &mut r1, b"WELCOME\r\n").await;
        assert!(r1.windows(3).any(|w| w == [IAC, DO, OPT_NAWS]));
        assert!(r1.windows(3).any(|w| w == [IAC, DO, OPT_TTYPE]));

        // Send WILL NAWS + 80x24 (matches default!) + WILL TTYPE with zero payload text.
        c1.write_all(&[
            IAC, WILL, OPT_NAWS, IAC, SB, OPT_NAWS, 0, 80, 0, 24, IAC, SE, IAC, WILL, OPT_TTYPE,
        ])
        .await
        .unwrap();
        read_until_contains(&mut c1, &mut r1, &[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE]).await;
        read_until_contains(&mut c1, &mut r1, b"NAWS=80x24\r\n").await;

        // Reply with RFC 1091 TTYPE IS and a subsequent 120x40 resize.
        let mut ttype_and_resize = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        ttype_and_resize.extend_from_slice(b"xterm-256color");
        ttype_and_resize.extend_from_slice(&[IAC, SE, IAC, SB, OPT_NAWS, 0, 120, 0, 40, IAC, SE]);
        c1.write_all(&ttype_and_resize).await.unwrap();
        read_until_contains(&mut c1, &mut r1, b"TTYPE=xterm-256color\r\n").await;
        read_until_contains(&mut c1, &mut r1, b"NAWS=120x40\r\n").await;

        // Split input line across two writes.
        c1.write_all(b"hel").await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        c1.write_all(b"lo\r\n").await.unwrap();
        read_until_contains(&mut c1, &mut r1, b"count=1:hello\r\n").await;

        // Verify line_mode emitted zero ESC bytes.
        assert!(!r1.contains(&0x1b));

        // Second independent connection must start with its own fresh count=1 state.
        let mut c2 = TcpStream::connect(addr).await.unwrap();
        let mut r2 = Vec::new();
        read_until_contains(&mut c2, &mut r2, b"WELCOME\r\n").await;
        c2.write_all(b"ping\r\n/quit\r\n").await.unwrap();
        read_until_contains(&mut c2, &mut r2, b"count=1:ping\r\n").await;
        assert!(!r2.contains(&0x1b));

        c1.write_all(b"/quit\r\n").await.unwrap();
        handle.abort();

        // #13929 Q4: non-loopback bind is rejected under default policy.
        let non_loopback = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let err = serve_telnet_sessions(
            non_loopback,
            || -> Box<dyn TelnetAppDriver> { Box::new(IsolatedSessionDriver::new()) },
            TelnetSecurityPolicy::default(),
            true,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("#13929 Q4 plaintext gate"));
    }

    #[tokio::test]
    async fn oversized_line_without_newline_recovers_cleanly_without_wedging() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_telnet_sessions(
            listener,
            || -> Box<dyn TelnetAppDriver> { Box::new(IsolatedSessionDriver::new()) },
            TelnetSecurityPolicy::default(),
            true,
        ));

        let mut client = TcpStream::connect(addr).await.unwrap();
        let mut acc = Vec::new();
        read_until_contains(&mut client, &mut acc, b"WELCOME\r\n").await;

        // Send 66,000 'A' bytes with NO newline (> MAX_LINE_BYTES = 65,536).
        let oversize = vec![b'A'; 66_000];
        client.write_all(&oversize).await.unwrap();
        read_until_contains(
            &mut client,
            &mut acc,
            b"ERROR: input line exceeds maximum length\r\n",
        )
        .await;

        // Terminate the oversized line, then send a normal command and /quit.
        client
            .write_all(b"\r\nrecovered\r\n/quit\r\n")
            .await
            .unwrap();
        read_until_contains(&mut client, &mut acc, b"count=1:recovered\r\n").await;

        // Server must close the connection cleanly after /quit (no wedge).
        let mut eof_buf = [0u8; 64];
        let eof_read = tokio::time::timeout(Duration::from_secs(3), client.read(&mut eof_buf))
            .await
            .expect("timed out waiting for clean EOF after /quit")
            .unwrap();
        assert_eq!(eof_read, 0, "expected clean EOF after /quit");
        assert!(!acc.contains(&0x1b));

        handle.abort();
    }

    #[tokio::test]
    async fn telnet_listener_carries_a_world_session() {
        // Oracle: #18621 acceptance — the Telnet listener carries the
        // world session: a client joins with a capability over Telnet
        // and receives the world snapshot, as on any session transport.
        use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
        use crate::world_hub::WorldHub;
        use crate::world_session::WorldService;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let hub = WorldHub::single(WorldService::new(world, None));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_telnet_world_sessions(
            listener,
            hub,
            TelnetSecurityPolicy::default(),
            None,
        ));

        let mut client = TcpStream::connect(addr).await.unwrap();
        let join = format!(
            "{{\"type\":\"join\",\"capability\":\"{}\"}}\r\n",
            capability.expose()
        );
        client.write_all(join.as_bytes()).await.unwrap();
        let mut acc = Vec::new();
        read_until_contains(&mut client, &mut acc, b"\"type\":\"snapshot\"").await;
        handle.abort();
    }

    #[tokio::test]
    async fn telnet_join_refused_when_world_requires_a_higher_tier() {
        // Oracle: #18621 acceptance — a world whose join policy requires
        // HTTPS refuses a Telnet join with the named carrier-downgrade
        // reason, delivered over the Telnet carrier itself.
        use crate::multi_transport::{CarrierKind, WorldJoinPolicy};
        use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
        use crate::world_hub::WorldHub;
        use crate::world_session::WorldService;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let hub = WorldHub::single(WorldService::new(world, None));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_telnet_world_sessions(
            listener,
            hub,
            TelnetSecurityPolicy::default(),
            Some(WorldJoinPolicy {
                min_join_carrier: CarrierKind::Https,
                allow_read_only_below_min: false,
            }),
        ));

        let mut client = TcpStream::connect(addr).await.unwrap();
        let join = format!(
            "{{\"type\":\"join\",\"capability\":\"{}\"}}\r\n",
            capability.expose()
        );
        client.write_all(join.as_bytes()).await.unwrap();
        let mut acc = Vec::new();
        read_until_contains(&mut client, &mut acc, b"carrier downgrade refused").await;
        handle.abort();
    }

    #[allow(clippy::panic)]
    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        fn push_iac_escaped(dst: &mut Vec<u8>, bytes: &[u8]) {
            for &b in bytes {
                dst.push(b);
                if b == IAC {
                    dst.push(IAC);
                }
            }
        }

        proptest! {
            #[test]
            fn telnet_parser_is_invariant_to_chunk_boundaries(
                raw in proptest::collection::vec(any::<u8>(), 0..=256),
                chunk_size in 1usize..=32,
            ) {
                let mut whole_state = TelnetClientState::default();
                let mut whole_parser = TelnetConnectionParser::default();
                let whole = whole_parser.feed(&raw, &mut whole_state);

                let mut chunk_state = TelnetClientState::default();
                let mut chunk_parser = TelnetConnectionParser::default();
                let mut payload = Vec::new();
                let mut request_ttype = false;
                let mut naws_updates = Vec::new();
                let mut ttype_updates = Vec::new();
                for chunk in raw.chunks(chunk_size) {
                    let part = chunk_parser.feed(chunk, &mut chunk_state);
                    payload.extend_from_slice(&part.payload);
                    request_ttype |= part.request_ttype;
                    naws_updates.extend(part.naws_updates);
                    ttype_updates.extend(part.ttype_updates);
                }

                prop_assert_eq!(payload, whole.payload);
                prop_assert_eq!(request_ttype, whole.request_ttype);
                prop_assert_eq!(naws_updates, whole.naws_updates);
                prop_assert_eq!(ttype_updates, whole.ttype_updates);
                prop_assert_eq!(chunk_state, whole_state);
            }

            #[test]
            fn naws_subnegotiation_clamps_dimensions_and_ignores_zero(
                w in any::<u16>(),
                h in any::<u16>(),
            ) {
                let mut wire = vec![IAC, SB, OPT_NAWS];
                push_iac_escaped(&mut wire, &w.to_be_bytes());
                push_iac_escaped(&mut wire, &h.to_be_bytes());
                wire.extend_from_slice(&[IAC, SE]);

                let mut state = TelnetClientState::default();
                let initial_w = state.width;
                let initial_h = state.height;
                let mut parser = TelnetConnectionParser::default();
                let outcome = parser.feed(&wire, &mut state);

                prop_assert!(outcome.payload.is_empty());
                let expected_w = if w > 0 { w.min(240) } else { initial_w };
                let expected_h = if h > 0 { h.min(100) } else { initial_h };
                prop_assert_eq!(state.width, expected_w);
                prop_assert_eq!(state.height, expected_h);
                if w > 0 || h > 0 {
                    prop_assert_eq!(outcome.naws_updates, vec![(expected_w, expected_h)]);
                } else {
                    prop_assert!(outcome.naws_updates.is_empty());
                }
            }

            #[test]
            fn format_telnet_view_line_mode_is_strictly_escape_free(
                prefix in "[a-zA-Z0-9 ]{0,24}",
                ansi_param in "[0-9;]{0,8}",
                osc_title in "[a-zA-Z0-9 _-]{0,16}",
                suffix in "[a-zA-Z0-9 ]{0,24}",
            ) {
                let raw = format!(
                    "{prefix}\x1b[{ansi_param}m\x1b]0;{osc_title}\x07\u{009b}2J{suffix}\nline2"
                );
                let formatted = format_telnet_view(&raw, true);
                prop_assert!(!formatted.contains('\x1b'));
                prop_assert!(!formatted.contains('\u{009b}'), "CSI control must be stripped");
                for ch in formatted.chars() {
                    if ch.is_control() {
                        prop_assert!(ch == '\r' || ch == '\n');
                    }
                }
                prop_assert!(formatted.ends_with("\r\n"));
            }

            #[test]
            fn security_policy_enforces_ipv4_loopback_gate(
                a in any::<u8>(),
                b in any::<u8>(),
                c in any::<u8>(),
                d in any::<u8>(),
                allow_overlay in any::<bool>(),
            ) {
                let policy = TelnetSecurityPolicy {
                    allow_encrypted_overlay_plaintext: allow_overlay,
                };
                let addr = IpAddr::V4(Ipv4Addr::new(a, b, c, d));
                prop_assert_eq!(policy.check_peer(addr).is_ok(), a == 127 || allow_overlay);
            }
        }
    }
}
