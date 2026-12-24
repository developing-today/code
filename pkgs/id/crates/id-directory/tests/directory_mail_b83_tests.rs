#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use id_directory::directory_mail::{Mail, MailSink, OutboxSink, SmtpSink};
use tempfile::tempdir;

#[test]
fn smtp_sink_refuses_non_loopback_relay_and_non_ascii_sender() {
    let remote = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)), 25);
    assert!(SmtpSink::new(remote, "noreply@example.test".to_owned()).is_err());

    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    assert!(SmtpSink::new(loopback, "n\u{00f6}reply@example.test".to_owned()).is_err());
    assert!(SmtpSink::new(loopback, "noreply@example.test".to_owned()).is_ok());
}

#[test]
fn smtp_sink_refuses_malformed_sender_address() {
    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    assert!(SmtpSink::new(loopback, "not-an-email".to_owned()).is_err());
    assert!(SmtpSink::new(loopback, "bad\r\n@example.test".to_owned()).is_err());
}

#[test]
fn outbox_sink_writes_mail_file_into_directory() {
    let dir = tempdir().expect("create tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());
    let mail = Mail {
        to: "bob@example.test".to_owned(),
        subject: "Confirm account".to_owned(),
        body: "Code: 123456".to_owned(),
    };
    sink.send(&mail).expect("write mail to outbox");
    let count = std::fs::read_dir(dir.path())
        .expect("read outbox dir")
        .count();
    assert_eq!(count, 1);
}
