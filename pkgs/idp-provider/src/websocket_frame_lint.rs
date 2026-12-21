//! RFC 6455 WebSocket protocol verifier (issue #25385).
//!
//! Oracles: the opening handshake's `Sec-WebSocket-Accept` is
//! base64(SHA-1(key + GUID)) — the RFC's worked example maps
//! `dGhlIHNhbXBsZSBub25jZQ==` to `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`.
//! Client-to-server frames MUST be masked (an unmasked client
//! frame is closed with 1002), server frames MUST NOT be masked,
//! an `Origin` outside the allowlist is rejected outright
//! (CSWSH), and a message whose (possibly fragmented) payload
//! exceeds the cap is closed with 1009.

/// The RFC 6455 handshake GUID.
pub const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

// --- minimal SHA-1 (FIPS 180-1), std-only -----------------------

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bitlen = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        out.push(ALPHA[(n >> 18) as usize & 63] as char);
        out.push(ALPHA[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHA[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHA[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Compute the expected `Sec-WebSocket-Accept` for a client key.
#[must_use]
pub fn expected_accept(key: &str) -> String {
    let mut joined = String::with_capacity(key.len() + WS_GUID.len());
    joined.push_str(key);
    joined.push_str(WS_GUID);
    base64_encode(&sha1(joined.as_bytes()))
}

/// Verify a handshake response's accept value against the key.
#[must_use]
pub fn verify_accept(key: &str, accept: &str) -> bool {
    expected_accept(key) == accept
}

// --- frame policy -------------------------------------------------

/// One observed frame, reduced to the policy fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WsFrame {
    /// True for a client-to-server frame.
    pub from_client: bool,
    pub fin: bool,
    /// Opcode: 0 continuation, 1 text, 2 binary, 8 close,
    /// 9 ping, 10 pong.
    pub opcode: u8,
    pub masked: bool,
    /// Any RSV bit set (no extension negotiated).
    pub rsv_set: bool,
    pub payload_len: u64,
}

/// The verifier's policy configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WsPolicy {
    /// Maximum total message size in bytes (fragmented messages
    /// are summed); exceeding it closes with 1009.
    pub max_message_bytes: u64,
    /// Allowed `Origin` values; empty means no Origin checking
    /// (non-browser clients).
    pub origin_allowlist: Vec<String>,
}

/// The policy rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WsRule {
    /// Unmasked client frame — close 1002.
    UnmaskedClientFrame,
    /// Masked server frame — close 1002.
    MaskedServerFrame,
    /// RSV bits set with no extension negotiated — close 1002.
    RsvBitsSet,
    /// Reserved/unknown opcode — close 1002.
    ReservedOpcode,
    /// Control frame (8/9/10) fragmented or over 125 bytes —
    /// close 1002.
    MalformedControlFrame,
    /// Origin not on the allowlist — reject the handshake.
    UntrustedOrigin,
    /// Message exceeds the size cap — close 1009.
    MessageTooLarge,
}

/// One verifier finding, with the close code to emit (0 = reject
/// the handshake before any frame).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WsFinding {
    pub rule: WsRule,
    pub close_code: u16,
    pub detail: String,
}

/// Check the handshake Origin against the policy.
#[must_use]
pub fn check_origin(policy: &WsPolicy, origin: Option<&str>) -> Vec<WsFinding> {
    if policy.origin_allowlist.is_empty() {
        return Vec::new();
    }
    match origin {
        Some(o) if policy.origin_allowlist.iter().any(|a| a == o) => Vec::new(),
        other => vec![WsFinding {
            rule: WsRule::UntrustedOrigin,
            close_code: 0,
            detail: format!("origin {other:?} not on the allowlist; handshake rejected"),
        }],
    }
}

/// Lint a sequence of frames forming (possibly fragmented)
/// messages on one connection.
#[must_use]
pub fn lint_frames(policy: &WsPolicy, frames: &[WsFrame]) -> Vec<WsFinding> {
    let mut out = Vec::new();
    let mut fragment_total: u64 = 0;
    for (i, f) in frames.iter().enumerate() {
        if f.from_client && !f.masked {
            out.push(WsFinding {
                rule: WsRule::UnmaskedClientFrame,
                close_code: 1002,
                detail: format!("frame {i}: client frame is not masked"),
            });
        }
        if !f.from_client && f.masked {
            out.push(WsFinding {
                rule: WsRule::MaskedServerFrame,
                close_code: 1002,
                detail: format!("frame {i}: server frame is masked"),
            });
        }
        if f.rsv_set {
            out.push(WsFinding {
                rule: WsRule::RsvBitsSet,
                close_code: 1002,
                detail: format!("frame {i}: RSV bits set with no extension negotiated"),
            });
        }
        match f.opcode {
            0 | 1 | 2 | 8 | 9 | 10 => {}
            op => out.push(WsFinding {
                rule: WsRule::ReservedOpcode,
                close_code: 1002,
                detail: format!("frame {i}: reserved opcode {op}"),
            }),
        }
        if f.opcode >= 8 && (!f.fin || f.payload_len > 125) {
            out.push(WsFinding {
                rule: WsRule::MalformedControlFrame,
                close_code: 1002,
                detail: format!("frame {i}: control frame fragmented or over 125 bytes"),
            });
        }
        if f.opcode == 1 || f.opcode == 2 {
            fragment_total = f.payload_len;
        } else if f.opcode == 0 {
            fragment_total = fragment_total.saturating_add(f.payload_len);
        }
        if (f.opcode == 0 || f.opcode == 1 || f.opcode == 2)
            && f.fin
            && fragment_total > policy.max_message_bytes
        {
            out.push(WsFinding {
                rule: WsRule::MessageTooLarge,
                close_code: 1009,
                detail: format!(
                    "frame {i}: message of {fragment_total} bytes exceeds cap {}",
                    policy.max_message_bytes
                ),
            });
            fragment_total = 0;
        }
    }
    out
}
