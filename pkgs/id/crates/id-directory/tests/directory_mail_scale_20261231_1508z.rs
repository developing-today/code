//! Concurrent `OutboxSink` burst delivery, `SmtpSink` loopback/sender
//! validation, atomic header rejection, and `CommandSink` pre-spawn header
//! gating tests for `id-directory::directory_mail` (Refs #4409).

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::thread;

use id_directory::directory_mail::{CommandSink, Mail, MailSink, OutboxSink, SmtpSink};
use tempfile::tempdir;

#[test]
fn concurrent_outbox_sink_fanout_produces_distinct_owner_only_files() -> Result<(), Box<dyn Error>>
{
    let dir = tempdir()?;
    let sink = Arc::new(OutboxSink::new(dir.path().to_path_buf()));

    let worker_count = 4_usize;
    let per_worker = 16_usize;
    let mut handles = Vec::with_capacity(worker_count);

    for worker in 0..worker_count {
        let sink_clone = Arc::clone(&sink);
        let handle = thread::spawn(move || -> Result<(), String> {
            for idx in 0..per_worker {
                let mail = Mail {
                    to: format!("worker-{worker}-msg-{idx}@example.com"),
                    subject: format!("Scale burst w{worker} #{idx}"),
                    body: format!("token-w{worker}-{idx:02}"),
                };
                sink_clone.send(&mail).map_err(|err| format!("{err}"))?;
            }
            Ok(())
        });
        handles.push(handle);
    }

    for handle in handles {
        match handle.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(err.into()),
            Err(_) => return Err("outbox worker thread panicked".into()),
        }
    }

    let expected_total = worker_count * per_worker;
    let mut filenames = BTreeSet::new();
    let mut contents = BTreeSet::new();

    for entry in fs::read_dir(dir.path())? {
        let path = entry?.path();
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("eml"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path)?.permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
            filenames.insert(name.to_owned());
        }
        contents.insert(fs::read_to_string(&path)?);
    }

    assert_eq!(filenames.len(), expected_total);
    assert_eq!(contents.len(), expected_total);

    for worker in 0..worker_count {
        for idx in 0..per_worker {
            let expected = format!(
                "To: worker-{worker}-msg-{idx}@example.com\nSubject: Scale burst w{worker} #{idx}\n\ntoken-w{worker}-{idx:02}"
            );
            assert!(contents.contains(&expected));
        }
    }
    Ok(())
}

#[test]
fn smtp_sink_rejects_non_loopback_and_invalid_sender_addresses() -> Result<(), Box<dyn Error>> {
    let v4_loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 2525);
    let v6_loopback = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 2525);
    let v4_remote = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)), 2525);
    let v6_remote = SocketAddr::new(
        IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 1)),
        2525,
    );

    assert!(SmtpSink::new(v4_loopback, "noreply@example.com".to_owned()).is_ok());
    assert!(SmtpSink::new(v6_loopback, "ops+alerts@example.com".to_owned()).is_ok());

    assert!(SmtpSink::new(v4_remote, "noreply@example.com".to_owned()).is_err());
    assert!(SmtpSink::new(v6_remote, "noreply@example.com".to_owned()).is_err());

    let bad_senders = [
        "",
        "plain-without-at",
        "two@@example.com",
        "Ops <ops@example.com>",
        "n\u{00f8}reply@example.com",
        "noreply\r\n@example.com",
    ];
    for sender in bad_senders {
        assert!(SmtpSink::new(v4_loopback, sender.to_owned()).is_err());
    }
    Ok(())
}

#[test]
fn outbox_sink_rejects_malformed_headers_atomically_and_allows_subsequent_valid_mail()
-> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let sink = OutboxSink::new(dir.path().to_path_buf());

    let invalid_cases = [
        Mail {
            to: "missing-at-sign".to_owned(),
            subject: "Valid subject".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "space user@example.com".to_owned(),
            subject: "Valid subject".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "user@example.com".to_owned(),
            subject: "Line\nbreak".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "user@example.com".to_owned(),
            subject: "Tab\tcontrol".to_owned(),
            body: "body".to_owned(),
        },
        Mail {
            to: "user@example.com".to_owned(),
            subject: "Nul\0byte".to_owned(),
            body: "body".to_owned(),
        },
    ];

    for bad in &invalid_cases {
        assert!(sink.send(bad).is_err());
    }
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);

    let valid = Mail {
        to: "cloud-ops@example.com".to_owned(),
        subject: "Recovery check".to_owned(),
        body: "All clear.".to_owned(),
    };
    sink.send(&valid)?;

    let entries: Vec<_> = fs::read_dir(dir.path())?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(entries.len(), 1);
    let content = fs::read_to_string(entries[0].path())?;
    assert_eq!(
        content,
        "To: cloud-ops@example.com\nSubject: Recovery check\n\nAll clear."
    );
    Ok(())
}

#[test]
fn command_sink_validates_headers_before_spawning_missing_program() -> Result<(), Box<dyn Error>> {
    let dir = tempdir()?;
    let missing_bin = dir.path().join("nonexistent-mailer-20261231-1508z");
    let sink = CommandSink::new(missing_bin, Vec::new());

    let bad_mail = Mail {
        to: "bad recipient@example.com".to_owned(),
        subject: "Header check".to_owned(),
        body: "body".to_owned(),
    };
    let Err(validation_err) = sink.send(&bad_mail) else {
        return Err("expected header validation error before spawn".into());
    };
    let validation_msg = format!("{validation_err}");
    assert!(
        validation_msg.contains("plain address"),
        "unexpected error: {validation_msg}"
    );

    let valid_mail = Mail {
        to: "valid@example.com".to_owned(),
        subject: "Header check".to_owned(),
        body: "body".to_owned(),
    };
    let Err(spawn_err) = sink.send(&valid_mail) else {
        return Err("expected spawn error for missing binary".into());
    };
    let spawn_msg = format!("{spawn_err}");
    assert!(
        spawn_msg.contains("nonexistent-mailer-20261231-1508z"),
        "unexpected error: {spawn_msg}"
    );
    Ok(())
}
