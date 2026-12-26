// ABI scope: pure Rust id-directory mail sink integration test (`OutboxSink`, `SmtpSink`).
// Outside the Wasm32 guest FFI boundaries in `pkgs/id/examples/roc-world/ABI.md`
// (Plaza ABI v1) and `pkgs/id/examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1);
// defines no FFI exports, host shims, or Roc platform bindings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use id_directory::directory_mail::{Mail, MailSink, OutboxSink, SmtpSink};
use tempfile::tempdir;

#[test]
fn outbox_sink_writes_mail_files() {
    let dir = tempdir().unwrap();
    let sink = OutboxSink::new(dir.path().to_path_buf());
    let mail = Mail {
        to: "alice@example.com".to_owned(),
        subject: "Verify your email".to_owned(),
        body: "Code: 123456".to_owned(),
    };
    sink.send(&mail).unwrap();

    let entries: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(entries.len(), 1);
    let content = fs::read_to_string(&entries[0]).unwrap();
    assert!(content.contains("alice@example.com"));
    assert!(content.contains("123456"));
}

#[test]
fn smtp_sink_validates_from_address() {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    assert!(SmtpSink::new(addr, "noreply@example.com".to_owned()).is_ok());
    assert!(SmtpSink::new(addr, String::new()).is_err());
    assert!(SmtpSink::new(addr, "bad\r\nheader@example.com".to_owned()).is_err());
}
