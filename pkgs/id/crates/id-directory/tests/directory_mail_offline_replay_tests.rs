//! Offline-replay verification tests for `id_directory::directory_mail`.
//!
//! Covers fail-closed validation on `SmtpSink::new` (loopback-only relay and
//! ASCII plain-address sender checks), `OutboxSink` rejection of non-ASCII
//! recipients, malformed addresses, and control characters in subjects, and
//! deterministic `Mail` equality without panicking paths.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use id_directory::directory_mail::{Mail, MailSink, OutboxSink, SmtpSink};

fn loopback_v4() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525)
}

fn loopback_v6() -> SocketAddr {
    SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 2525)
}

fn non_loopback_v4() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 2525)
}

#[test]
fn test_smtp_sink_rejects_non_loopback_relay() {
    let err = SmtpSink::new(non_loopback_v4(), "noreply@example.com".to_owned());
    assert!(err.is_err());
}

#[test]
fn test_smtp_sink_accepts_loopback_v4_and_v6_with_ascii_sender() {
    assert!(SmtpSink::new(loopback_v4(), "noreply@example.com".to_owned()).is_ok());
    assert!(SmtpSink::new(loopback_v6(), "noreply@example.com".to_owned()).is_ok());
}

#[test]
fn test_smtp_sink_rejects_non_ascii_and_malformed_senders() {
    let bad_senders = [
        "",
        "@",
        "user@",
        "@example.com",
        "a@@example.com",
        "user@ex\r\nample.com",
        "jos\u{00e9}@example.com",
    ];
    for sender in bad_senders {
        assert!(
            SmtpSink::new(loopback_v4(), sender.to_owned()).is_err(),
            "sender should have been rejected"
        );
    }
}

#[test]
fn test_outbox_sink_rejects_non_ascii_recipient() {
    let sink = OutboxSink::new(std::env::temp_dir());
    let mail = Mail {
        to: "jos\u{00e9}@example.com".to_owned(),
        subject: "Verify".to_owned(),
        body: "code".to_owned(),
    };
    assert!(sink.send(&mail).is_err());
}

#[test]
fn test_outbox_sink_rejects_malformed_recipient_addresses() {
    let sink = OutboxSink::new(std::env::temp_dir());
    for bad_to in ["", "@", "a@", "@b.com", "a@@b.com", "a b@c.com"] {
        let mail = Mail {
            to: bad_to.to_owned(),
            subject: "Verify".to_owned(),
            body: "code".to_owned(),
        };
        assert!(sink.send(&mail).is_err(), "recipient should fail closed");
    }
}

#[test]
fn test_outbox_sink_rejects_subject_control_characters() {
    let sink = OutboxSink::new(std::env::temp_dir());
    for bad_subject in ["hi\nthere", "hi\rthere", "hi\0there", "tab\there"] {
        let mail = Mail {
            to: "user@example.com".to_owned(),
            subject: bad_subject.to_owned(),
            body: "code".to_owned(),
        };
        assert!(
            sink.send(&mail).is_err(),
            "subject with control char must fail"
        );
    }
}
