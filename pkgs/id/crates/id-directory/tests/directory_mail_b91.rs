#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use id_directory::directory_mail::{Mail, MailSink, OutboxSink, SmtpSink};
use tempfile::tempdir;

#[test]
fn outbox_sink_writes_valid_mail_file() {
    let dir = tempdir().expect("tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());
    let mail = Mail {
        to: "alice@example.com".to_owned(),
        subject: "Confirm your address".to_owned(),
        body: "Code: 123456".to_owned(),
    };
    sink.send(&mail).expect("valid mail writes to outbox");
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read_dir")
        .collect::<Result<Vec<_>, _>>()
        .expect("entries");
    assert_eq!(entries.len(), 1);
}

#[test]
fn outbox_sink_rejects_control_chars_in_subject_and_non_ascii_recipient() {
    let dir = tempdir().expect("tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());

    let injected = Mail {
        to: "alice@example.com".to_owned(),
        subject: "Hello\r\nBcc: evil@example.com".to_owned(),
        body: "hi".to_owned(),
    };
    assert!(sink.send(&injected).is_err());

    let non_ascii = Mail {
        to: "üser@example.com".to_owned(),
        subject: "Hello".to_owned(),
        body: "hi".to_owned(),
    };
    assert!(sink.send(&non_ascii).is_err());
}

#[test]
fn smtp_sink_requires_loopback_relay_and_plain_ascii_sender() {
    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    assert!(SmtpSink::new(loopback, "noreply@example.com".to_owned()).is_ok());

    let non_loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)), 2525);
    assert!(SmtpSink::new(non_loopback, "noreply@example.com".to_owned()).is_err());

    assert!(SmtpSink::new(loopback, "bad sender".to_owned()).is_err());
}
