//! RFC 5424 / RFC 5425 / RFC 6587 syslog transport verification
//! (issue #25178).
//!
//! Two halves, matching the issue's two asks:
//!
//! - **Configuration policy.** A syslog forwarder or collector
//!   config is compliant only when it speaks TLS to the
//!   registered syslog-over-TLS port 6514 (RFC 5425 §3), with
//!   mutual certificate authentication — the sender presents a
//!   client certificate and both sides verify the peer against a
//!   configured trust anchor (RFC 5425 §5) — and with no
//!   plaintext fallback path.
//! - **Octet-counting framing (RFC 6587 §3.4.1).** On a TLS
//!   session the framing is `MSG-LEN SP SYSLOG-MSG`, where
//!   MSG-LEN is the decimal octet count of the message, led by a
//!   NONZERO digit. Because the length is explicit, a message
//!   containing newlines (a multi-line log record) travels as
//!   exactly one frame and is never split — unlike the
//!   non-transparent (newline-delimited) framing of RFC 6587
//!   §3.4.2, which this policy rejects for TLS transport.
//!
//! The codec is a streaming decoder: bytes are pushed in as they
//! arrive and complete frames are drained out, so a frame split
//! across arbitrary transport chunks is reassembled whole.

/// The IANA-registered port for syslog over TLS (RFC 5425 §3).
pub const SYSLOG_TLS_PORT: u16 = 6514;

/// The IANA-registered port for plaintext syslog over UDP/TCP —
/// never compliant for this policy.
pub const SYSLOG_PLAINTEXT_PORT: u16 = 514;

/// How messages are framed on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    /// RFC 6587 §3.4.1: `MSG-LEN SP SYSLOG-MSG`.
    OctetCounting,
    /// RFC 6587 §3.4.2: messages delimited by a trailing LF.
    /// Forbidden on TLS sessions by this policy: a multi-line
    /// message is indistinguishable from several messages.
    NonTransparent,
}

/// A syslog forwarder/collector transport configuration, reduced
/// to the fields this policy judges.
#[derive(Clone, Debug)]
pub struct SyslogTransportConfig {
    /// Destination (collector) or listen (forwarder peer) port.
    pub port: u16,
    /// TLS is in use at all.
    pub tls_enabled: bool,
    /// Path/identity of the certificate this side presents to
    /// the peer; `None` means no client certificate is offered.
    pub client_certificate: Option<String>,
    /// The peer's certificate is verified against a trust anchor.
    pub verify_peer: bool,
    /// A trust anchor (CA bundle) is configured for that
    /// verification; verification without an anchor is vacuous.
    pub trust_anchor_configured: bool,
    /// On TLS failure the sender retries in plaintext.
    pub plaintext_fallback: bool,
    pub framing: Framing,
}

/// One way a configuration fails the policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyslogPolicyViolation {
    /// TLS is not enabled (RFC 5425 transport is mandatory here).
    TlsDisabled,
    /// The port is not the registered syslog-over-TLS port.
    WrongPort { found: u16 },
    /// No client certificate: TLS is server-authenticated only,
    /// not mutual (RFC 5425 §5).
    MissingClientCertificate,
    /// The peer certificate is not verified.
    PeerNotVerified,
    /// Peer verification has no trust anchor to verify against.
    NoTrustAnchor,
    /// A plaintext fallback silently downgrades the transport.
    PlaintextFallback,
    /// Newline-delimited framing on a TLS session splits
    /// multi-line messages (RFC 6587 §3.4.2 hazard).
    NonOctetFraming,
}

/// Judge a configuration: every violation found, in policy
/// order. An empty result is a compliant configuration.
pub fn verify_config(config: &SyslogTransportConfig) -> Vec<SyslogPolicyViolation> {
    let mut violations = Vec::new();
    if !config.tls_enabled {
        violations.push(SyslogPolicyViolation::TlsDisabled);
    }
    if config.port != SYSLOG_TLS_PORT {
        violations.push(SyslogPolicyViolation::WrongPort { found: config.port });
    }
    if config.client_certificate.is_none() {
        violations.push(SyslogPolicyViolation::MissingClientCertificate);
    }
    if !config.verify_peer {
        violations.push(SyslogPolicyViolation::PeerNotVerified);
    }
    if !config.trust_anchor_configured {
        violations.push(SyslogPolicyViolation::NoTrustAnchor);
    }
    if config.plaintext_fallback {
        violations.push(SyslogPolicyViolation::PlaintextFallback);
    }
    if config.framing != Framing::OctetCounting {
        violations.push(SyslogPolicyViolation::NonOctetFraming);
    }
    violations
}

/// Why a frame cannot be encoded or decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// An empty message has no legal MSG-LEN (the length is led
    /// by a NONZERO digit, RFC 6587 §3.4.1).
    EmptyMessage,
    /// The length field is malformed: empty, non-decimal, led by
    /// zero, or too large to parse.
    BadLength,
    /// The byte after MSG-LEN is not the required SP.
    MissingSpace,
    /// The declared length exceeds the configured maximum frame
    /// size, so the stream is desynchronised or hostile.
    OversizedFrame { declared: usize, max: usize },
}

/// Encode one message as an octet-counted frame
/// (RFC 6587 §3.4.1): decimal length, one space, the message
/// bytes verbatim — newlines included, counted, never escaped.
pub fn encode_frame(message: &[u8]) -> Result<Vec<u8>, FrameError> {
    if message.is_empty() {
        return Err(FrameError::EmptyMessage);
    }
    let mut out = message.len().to_string().into_bytes();
    out.push(b' ');
    out.extend_from_slice(message);
    Ok(out)
}

/// Streaming octet-counting decoder. Push received bytes with
/// [`FrameDecoder::push`]; take each complete message with
/// [`FrameDecoder::next_frame`]. An incomplete trailing frame
/// (header or body still in flight) is held, never emitted
/// partial — that is the property that keeps multi-line and
/// chunk-split messages whole.
pub struct FrameDecoder {
    buffer: Vec<u8>,
    max_frame: usize,
}

impl FrameDecoder {
    /// `max_frame` bounds one message's declared length; a
    /// larger declaration is a stream error, not a wait.
    pub fn new(max_frame: usize) -> Self {
        FrameDecoder {
            buffer: Vec::new(),
            max_frame,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next complete message, `Ok(None)` when the buffered
    /// bytes are a strict prefix of a frame.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        // Header: 1*DIGIT led by NONZERO-DIGIT, then SP.
        if self.buffer.is_empty() {
            return Ok(None);
        }
        let first = self.buffer[0];
        if !first.is_ascii_digit() || first == b'0' {
            return Err(FrameError::BadLength);
        }
        let mut idx = 0;
        while idx < self.buffer.len() && self.buffer[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == self.buffer.len() {
            return Ok(None); // length digits still arriving
        }
        if self.buffer[idx] != b' ' {
            return Err(FrameError::MissingSpace);
        }
        let len_str = std::str::from_utf8(&self.buffer[..idx])
            .map_err(|_| FrameError::BadLength)?;
        let declared: usize = len_str.parse().map_err(|_| FrameError::BadLength)?;
        if declared == 0 {
            return Err(FrameError::BadLength);
        }
        if declared > self.max_frame {
            return Err(FrameError::OversizedFrame {
                declared,
                max: self.max_frame,
            });
        }
        let body_start = idx + 1;
        if self.buffer.len() < body_start + declared {
            return Ok(None); // body still arriving
        }
        let message = self.buffer[body_start..body_start + declared].to_vec();
        self.buffer.drain(..body_start + declared);
        Ok(Some(message))
    }
}
