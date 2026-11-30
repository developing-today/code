//! RFC 854 / 857 / 858 / 1073 / 1091 Telnet platform server (`roc-telnet`).
//!
//! Supports:
//! - IAC option negotiation (`ECHO`, `SGA`, `NAWS` window size, `TTYPE`).
//! - Interactive ANSI mode and NVT line mode (zero `0x1B` escapes).
//! - `#13929 Q4` plaintext security gate: refuses non-loopback plaintext binds
//!   or remote peers unless explicitly allowed for an encrypted overlay tunnel.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use anyhow::{Result, ensure};
use id_core::world_presentation::{WorldSurface, parse_surface};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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

/// Security configuration enforcing the `#13929 Q4` plaintext Telnet gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelnetSecurityPolicy {
    /// Permit non-loopback peers ONLY when running behind an encrypted overlay
    /// (e.g., WireGuard / Tailscale / ZeroTier). Defaults to `false`.
    pub allow_encrypted_overlay_plaintext: bool,
}

impl Default for TelnetSecurityPolicy {
    fn default() -> Self {
        Self {
            allow_encrypted_overlay_plaintext: false,
        }
    }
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

/// Strip RFC 854 IAC command and subnegotiation sequences from `raw`, updating
/// `state` on `NAWS` (`OPT_NAWS`) and `TTYPE` (`OPT_TTYPE`) subnegotiations and
/// returning clean payload bytes.
#[must_use]
pub fn parse_iac_stream(raw: &[u8], state: &mut TelnetClientState) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        let b = raw[i];
        if b != IAC {
            out.push(b);
            i += 1;
            continue;
        }
        if i + 1 >= raw.len() {
            break;
        }
        let cmd = raw[i + 1];
        match cmd {
            IAC => {
                out.push(IAC);
                i += 2;
            }
            WILL | WONT | DO | DONT => {
                i = (i + 3).min(raw.len());
            }
            SB => {
                let start = i + 2;
                let mut end = start;
                while end + 1 < raw.len() {
                    if raw[end] == IAC && raw[end + 1] == SE {
                        break;
                    }
                    end += 1;
                }
                if start < end {
                    let opt = raw[start];
                    let payload = &raw[start + 1..end];
                    if opt == OPT_NAWS && payload.len() >= 4 {
                        let w = u16::from_be_bytes([payload[0], payload[1]]);
                        let h = u16::from_be_bytes([payload[2], payload[3]]);
                        if w > 0 {
                            state.width = w.min(240);
                        }
                        if h > 0 {
                            state.height = h.min(100);
                        }
                    } else if opt == OPT_TTYPE && payload.len() >= 2 && payload[0] == 0 {
                        let name = String::from_utf8_lossy(&payload[1..]).trim().to_owned();
                        if !name.is_empty() {
                            state.ttype = Some(name);
                        }
                    }
                }
                i = (end + 2).min(raw.len());
            }
            _ => {
                i = (i + 2).min(raw.len());
            }
        }
    }
    out
}

/// Pure app callback for a standalone Telnet world session.
pub trait TelnetAppDriver: Send + Sync {
    /// Return initial view string.
    fn init_view(&self) -> String;
    /// Apply one UTF-8 input chunk or line and return updated view string.
    fn handle_input(&self, input: &str) -> String;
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
        let clean: String = if line_mode {
            line.chars().filter(|&c| !c.is_control() || c == ' ').collect()
        } else {
            line.to_owned()
        };
        out.push_str(&clean);
        out.push_str("\r\n");
    }
    out
}

/// Serve Telnet connections on `listener`, enforcing `policy` on both bind
/// address and every accepted peer.
pub async fn serve_telnet(
    listener: TcpListener,
    driver: Arc<dyn TelnetAppDriver>,
    policy: TelnetSecurityPolicy,
    line_mode: bool,
) -> Result<()> {
    let local_addr: SocketAddr = listener.local_addr()?;
    policy.check_peer(local_addr.ip())?;

    loop {
        let (mut stream, peer) = listener.accept().await?;
        if policy.check_peer(peer.ip()).is_err() {
            let _ = stream.shutdown().await;
            continue;
        }
        let drv = Arc::clone(&driver);
        tokio::spawn(async move {
            let mut state = TelnetClientState {
                line_mode,
                ..TelnetClientState::default()
            };
            let _ = stream.write_all(&initial_iac_greeting(line_mode)).await;
            let opening = format_telnet_view(&drv.init_view(), line_mode);
            let _ = stream.write_all(opening.as_bytes()).await;

            let mut buf = [0u8; 2048];
            while let Ok(n) = stream.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let cleaned = parse_iac_stream(&buf[..n], &mut state);
                if cleaned.is_empty() {
                    continue;
                }
                let input = String::from_utf8_lossy(&cleaned)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                if input.eq_ignore_ascii_case("/quit") {
                    break;
                }
                let view = format_telnet_view(&drv.handle_input(&input), line_mode);
                if stream.write_all(view.as_bytes()).await.is_err() {
                    break;
                }
            }
            let _ = stream.shutdown().await;
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn enforces_q4_plaintext_non_loopback_gate() {
        let strict = TelnetSecurityPolicy::default();
        assert!(strict.check_peer(IpAddr::V4(Ipv4Addr::LOCALHOST)).is_ok());
        assert!(strict.check_peer(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_ok());
        assert!(strict.check_peer(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))).is_err());

        let overlay = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: true,
        };
        assert!(overlay.check_peer(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))).is_ok());
    }

    #[test]
    fn parses_naws_and_ttype_iac_subnegotiations() {
        let mut state = TelnetClientState::default();
        let mut bytes = vec![
            IAC, SB, OPT_NAWS, 0, 120, 0, 40, IAC, SE,
            IAC, SB, OPT_TTYPE, 0,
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
}
