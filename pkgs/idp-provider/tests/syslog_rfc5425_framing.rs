//! Issue #25178 — RFC 5425 TLS mutual-auth + octet-counting
//! framing verification tests.
//!
//! Oracles, named per test:
//! - RFC 5425 §3 — syslog over TLS uses port 6514.
//! - RFC 5425 §5 — TLS mutual authentication: both sides are
//!   certificate-authenticated and verified.
//! - RFC 6587 §3.4.1 — octet-counting framing ABNF:
//!   `MSG-LEN SP SYSLOG-MSG`, `MSG-LEN = NONZERO-DIGIT *DIGIT`;
//!   the explicit length is what lets multi-line messages cross
//!   the wire unsplit.
//! - RFC 6587 §3.4.2 — non-transparent (LF-delimited) framing,
//!   rejected here for TLS sessions.

use idp_provider::syslog_framing::{
    FrameDecoder, FrameError, Framing, SYSLOG_PLAINTEXT_PORT, SYSLOG_TLS_PORT,
    SyslogPolicyViolation, SyslogTransportConfig, encode_frame, verify_config,
};

fn compliant() -> SyslogTransportConfig {
    SyslogTransportConfig {
        port: SYSLOG_TLS_PORT,
        tls_enabled: true,
        client_certificate: Some("/etc/syslog/client.pem".to_string()),
        verify_peer: true,
        trust_anchor_configured: true,
        plaintext_fallback: false,
        framing: Framing::OctetCounting,
    }
}

#[test]
fn compliant_mutual_tls_octet_counting_config_passes() {
    // Oracle: RFC 5425 §3 + §5 and RFC 6587 §3.4.1, jointly.
    assert_eq!(verify_config(&compliant()), Vec::new());
}

#[test]
fn plaintext_and_wrong_port_configs_fail() {
    let mut cfg = compliant();
    cfg.tls_enabled = false;
    cfg.port = SYSLOG_PLAINTEXT_PORT;
    let violations = verify_config(&cfg);
    assert!(violations.contains(&SyslogPolicyViolation::TlsDisabled));
    assert!(violations.contains(&SyslogPolicyViolation::WrongPort {
        found: SYSLOG_PLAINTEXT_PORT
    }));
}

#[test]
fn server_only_tls_is_not_mutual_auth() {
    // Oracle: RFC 5425 §5 — without a presented client
    // certificate, or without verifying the peer against a
    // trust anchor, the session is not mutually authenticated.
    let mut cfg = compliant();
    cfg.client_certificate = None;
    assert!(verify_config(&cfg).contains(&SyslogPolicyViolation::MissingClientCertificate));

    let mut cfg = compliant();
    cfg.verify_peer = false;
    assert!(verify_config(&cfg).contains(&SyslogPolicyViolation::PeerNotVerified));

    let mut cfg = compliant();
    cfg.trust_anchor_configured = false;
    assert!(verify_config(&cfg).contains(&SyslogPolicyViolation::NoTrustAnchor));
}

#[test]
fn plaintext_fallback_and_lf_framing_fail() {
    let mut cfg = compliant();
    cfg.plaintext_fallback = true;
    assert!(verify_config(&cfg).contains(&SyslogPolicyViolation::PlaintextFallback));

    let mut cfg = compliant();
    cfg.framing = Framing::NonTransparent;
    assert!(verify_config(&cfg).contains(&SyslogPolicyViolation::NonOctetFraming));
}

#[test]
fn octet_counting_roundtrip_keeps_multiline_message_whole() {
    // Oracle: RFC 6587 §3.4.1. The message contains newlines;
    // the frame counts octets, so the decoder returns the whole
    // multi-line record as ONE message.
    let message = b"<165>1 2026-12-13T00:00:00Z host app - - - first line\nsecond line\nthird line";
    let frame = encode_frame(message).unwrap();
    assert!(frame.starts_with(format!("{} ", message.len()).as_bytes()));
    let mut decoder = FrameDecoder::new(1 << 20);
    decoder.push(&frame);
    assert_eq!(decoder.next_frame().unwrap().as_deref(), Some(&message[..]));
    assert_eq!(decoder.next_frame().unwrap(), None);
}

#[test]
fn frame_split_across_chunks_is_reassembled() {
    // The transport may deliver the frame in arbitrary pieces,
    // including inside the length header; nothing is emitted
    // until the declared octet count has fully arrived.
    let frame = encode_frame(b"hello world").unwrap(); // "11 hello world"
    let mut decoder = FrameDecoder::new(1024);
    for (i, byte) in frame.iter().enumerate() {
        decoder.push(&[*byte]);
        let got = decoder.next_frame().unwrap();
        if i + 1 < frame.len() {
            assert_eq!(got, None, "emitted early at byte {i}");
        } else {
            assert_eq!(got.as_deref(), Some(&b"hello world"[..]));
        }
    }
}

#[test]
fn back_to_back_frames_decode_in_order() {
    let mut wire = encode_frame(b"one").unwrap();
    wire.extend(encode_frame(b"two\nwith newline").unwrap());
    wire.extend(encode_frame(b"three").unwrap());
    let mut decoder = FrameDecoder::new(1024);
    decoder.push(&wire);
    assert_eq!(decoder.next_frame().unwrap().as_deref(), Some(&b"one"[..]));
    assert_eq!(
        decoder.next_frame().unwrap().as_deref(),
        Some(&b"two\nwith newline"[..])
    );
    assert_eq!(
        decoder.next_frame().unwrap().as_deref(),
        Some(&b"three"[..])
    );
    assert_eq!(decoder.next_frame().unwrap(), None);
}

#[test]
fn malformed_lengths_are_stream_errors() {
    // Oracle: RFC 6587 §3.4.1 ABNF — MSG-LEN is NONZERO-DIGIT
    // led: a leading zero, a zero length, and a missing SP are
    // all malformed, never a wait-for-more-bytes.
    let mut d = FrameDecoder::new(1024);
    d.push(b"03 abc");
    assert_eq!(d.next_frame(), Err(FrameError::BadLength));

    let mut d = FrameDecoder::new(1024);
    d.push(b"0 ");
    assert_eq!(d.next_frame(), Err(FrameError::BadLength));

    let mut d = FrameDecoder::new(1024);
    d.push(b"3xabc");
    assert_eq!(d.next_frame(), Err(FrameError::MissingSpace));

    let mut d = FrameDecoder::new(4);
    d.push(b"5 hello");
    assert_eq!(
        d.next_frame(),
        Err(FrameError::OversizedFrame {
            declared: 5,
            max: 4
        })
    );
}

#[test]
fn empty_message_cannot_be_framed() {
    assert_eq!(encode_frame(b""), Err(FrameError::EmptyMessage));
}
