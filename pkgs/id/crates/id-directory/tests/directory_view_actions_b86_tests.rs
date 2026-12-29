#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_directory::directory_view::DirectoryAction;

#[test]
fn sends_mail_matches_only_email_code_actions() {
    assert!(
        DirectoryAction::AddEmail {
            address: "a@example.com".to_owned(),
        }
        .sends_mail()
    );
    assert!(
        DirectoryAction::SignInEmail {
            address: "a@example.com".to_owned(),
        }
        .sends_mail()
    );
    assert!(!DirectoryAction::View.sends_mail());
    assert!(!DirectoryAction::OpenSession.sends_mail());
    assert!(!DirectoryAction::SignOut.sends_mail());
}

#[test]
fn sends_envelope_flags_publish_actions_and_skips_local_only_actions() {
    assert!(!DirectoryAction::View.sends_envelope());
    assert!(
        !DirectoryAction::SignUp {
            name: "Alice".to_owned(),
        }
        .sends_envelope()
    );
    assert!(
        DirectoryAction::PublishDocument {
            media_type: "application/json".to_owned(),
            content: serde_json::json!({"ok": true}),
            after: Vec::new(),
        }
        .sends_envelope()
    );
    assert!(
        DirectoryAction::PublishTag {
            subject: "abc".to_owned(),
            name: "author".to_owned(),
            value: Some("alice".to_owned()),
            after: Vec::new(),
        }
        .sends_envelope()
    );
}

#[test]
fn directory_action_serde_round_trips_cleanly() {
    let actions = vec![
        DirectoryAction::View,
        DirectoryAction::SignUp {
            name: "Bob".to_owned(),
        },
        DirectoryAction::OpenSession,
        DirectoryAction::SignOut,
        DirectoryAction::AddEmail {
            address: "bob@example.com".to_owned(),
        },
    ];
    for action in actions {
        let json = serde_json::to_string(&action).expect("serialize action");
        let parsed: DirectoryAction = serde_json::from_str(&json).expect("deserialize action");
        assert_eq!(parsed, action);
    }
}
