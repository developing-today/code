//! Burst delivery, unique file generation, Unix owner-only permissions, and
//! header-injection hardening tests for `id-directory::directory_mail`
//! (Refs #4409).

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use id_directory::directory_mail::{Mail, MailSink, OutboxSink, SmtpSink};
use tempfile::tempdir;

#[test]
fn outbox_sink_handles_burst_delivery_with_unique_files_and_owner_permissions()
-> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let sink = OutboxSink::new(dir.path().to_path_buf());

    let burst_count = 32_usize;
    for idx in 0..burst_count {
        let mail = Mail {
            to: format!("user-{idx}@example.com"),
            subject: format!("Fleet verification #{idx}"),
            body: format!("Verification token {idx:04}"),
        };
        sink.send(&mail)?;
    }

    let mut filenames = BTreeSet::new();
    let mut observed_bodies = BTreeSet::new();
    for entry in fs::read_dir(dir.path())? {
        let path = entry?.path();
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("eml"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            filenames.insert(name.to_owned());
        }
        let content = fs::read_to_string(&path)?;
        assert!(content.starts_with("To: user-"));
        assert!(content.contains("\nSubject: Fleet verification #"));
        observed_bodies.insert(content);
    }

    assert_eq!(filenames.len(), burst_count);
    assert_eq!(observed_bodies.len(), burst_count);
    Ok(())
}

#[test]
fn mail_sinks_reject_header_injection_non_ascii_recipients_and_missing_outbox_dir()
-> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let sink = OutboxSink::new(dir.path().to_path_buf());

    let bad_mails = [
        Mail {
            to: "jos\u{00e9}@example.com".to_owned(),
            subject: "Non-ASCII recipient".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "alice@example.com".to_owned(),
            subject: "Injected\r\nBcc: evil@example.com".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "alice@example.com".to_owned(),
            subject: "Control\x00char".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "Alice <alice@example.com>".to_owned(),
            subject: "Display name not plain".to_owned(),
            body: "body".to_owned(),
        },
    ];

    for bad in &bad_mails {
        assert!(sink.send(bad).is_err());
    }
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);

    let missing_dir_sink = OutboxSink::new(dir.path().join("does-not-exist-0841z"));
    let valid_mail = Mail {
        to: "ops@example.com".to_owned(),
        subject: "Health check".to_owned(),
        body: "ok".to_owned(),
    };
    assert!(missing_dir_sink.send(&valid_mail).is_err());

    let relay = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    assert!(SmtpSink::new(relay, "noreply@example.com".to_owned()).is_ok());
    assert!(SmtpSink::new(relay, String::new()).is_err());
    assert!(SmtpSink::new(relay, "noreply\r\n@example.com".to_owned()).is_err());
    Ok(())
}
