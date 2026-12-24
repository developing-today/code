#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::directory_mail::{Mail, MailSink, OutboxSink};

#[test]
fn outbox_sink_writes_eml_file_with_headers_and_body() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());
    let mail = Mail {
        to: "alice@example.com".to_owned(),
        subject: "Your sign-in code".to_owned(),
        body: "Code: 123456".to_owned(),
    };
    sink.send(&mail).expect("send succeeds");

    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].extension().and_then(|s| s.to_str()), Some("eml"));

    let content = std::fs::read_to_string(&entries[0]).unwrap();
    assert!(content.contains("To: alice@example.com"));
    assert!(content.contains("Subject: Your sign-in code"));
    assert!(content.contains("Code: 123456"));
}

#[test]
fn outbox_sink_rejects_subject_with_control_characters() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());
    let bad = Mail {
        to: "alice@example.com".to_owned(),
        subject: "Injected\r\nBcc: evil@example.com".to_owned(),
        body: "hello".to_owned(),
    };
    assert!(sink.send(&bad).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn outbox_sink_rejects_non_ascii_or_malformed_recipient() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sink = OutboxSink::new(dir.path().to_path_buf());

    let non_ascii = Mail {
        to: "üser@example.com".to_owned(),
        subject: "Test".to_owned(),
        body: "hi".to_owned(),
    };
    assert!(sink.send(&non_ascii).is_err());

    let bad_addr = Mail {
        to: "not an email address".to_owned(),
        subject: "Test".to_owned(),
        body: "hi".to_owned(),
    };
    assert!(sink.send(&bad_addr).is_err());
}
