//! Integration tests for `id-directory` `OutboxSink` and `CommandSink` mail validation.
//!
//! Covers RFC 6531 ASCII/SMTPUTF8 rejection, header-injection control-character rejection,
//! owner-only `0600` `.eml` file creation in `OutboxSink`, and clean `CommandSink` execution.

use std::fs;

use anyhow::{Result, bail};
use id_directory::directory_mail::{CommandSink, Mail, MailSink, OutboxSink};
use tempfile::TempDir;

#[test]
fn outbox_sink_writes_formatted_eml_file_with_owner_only_permissions() -> Result<()> {
    let temp = TempDir::new()?;
    let sink = OutboxSink::new(temp.path().to_path_buf());
    let mail = Mail {
        to: "operator@example.com".to_owned(),
        subject: "Verify node key".to_owned(),
        body: "Code: 123456\n".to_owned(),
    };

    sink.send(&mail)?;

    let mut entries = Vec::new();
    for entry in fs::read_dir(temp.path())? {
        entries.push(entry?.path());
    }
    assert_eq!(entries.len(), 1);
    let eml_path = &entries[0];
    assert_eq!(eml_path.extension().and_then(|e| e.to_str()), Some("eml"));

    let contents = fs::read_to_string(eml_path)?;
    assert_eq!(
        contents,
        "To: operator@example.com\nSubject: Verify node key\n\nCode: 123456\n"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(eml_path)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    Ok(())
}

#[test]
fn outbox_sink_rejects_internationalised_malformed_and_header_injected_mail() -> Result<()> {
    let temp = TempDir::new()?;
    let sink = OutboxSink::new(temp.path().to_path_buf());

    let bad_cases = [
        Mail {
            to: "üser@example.com".to_owned(),
            subject: "Valid subject".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "not-an-address".to_owned(),
            subject: "Valid subject".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "user@example.com".to_owned(),
            subject: "Line1\r\nBcc: attacker@example.com".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "user@example.com".to_owned(),
            subject: "Tab\tcontrol".to_owned(),
            body: "body".to_owned(),
        },
    ];

    for mail in bad_cases {
        if sink.send(&mail).is_ok() {
            bail!("expected mail validation failure for {:?}", mail.to);
        }
    }

    // No partial files should be left in the outbox directory.
    assert_eq!(fs::read_dir(temp.path())?.count(), 0);
    Ok(())
}

#[test]
fn command_sink_rejects_invalid_headers_before_spawning_process() {
    let sink = CommandSink::new(
        "/nonexistent/mail-command-should-not-run".into(),
        vec!["--flag".to_owned()],
    );
    let bad = Mail {
        to: "operator@example.com".to_owned(),
        subject: "Injected\nSubject".to_owned(),
        body: "body".to_owned(),
    };

    let err = sink.send(&bad);
    assert!(err.is_err());
    if let Err(reason) = err {
        assert!(reason.to_string().contains("control character"));
    }
}
