#![cfg(feature = "queue-broker")]

use fleet_queue::turso_queue::{WorkIdentity, dedupe_key_base, kind_family};

#[test]
fn kind_family_maps_known_kinds_and_rejects_unknown() {
    assert!(kind_family("fix").is_some());
    assert!(kind_family("review").is_some());
    assert_eq!(kind_family("definitely_unknown_kind"), None);
}

#[test]
fn work_identity_key_is_canonical_and_includes_repo_and_issue() {
    let id = WorkIdentity {
        repo: "developing-today/code".to_string(),
        issue: 10192,
        family: "fix".to_string(),
        prompt_id: None,
        prs: Vec::new(),
    };
    let key = id.key();
    assert!(key.contains("developing-today/code"));
    assert!(key.contains("10192"));
    assert!(key.contains("fix"));

    assert_eq!(dedupe_key_base("plain-key"), "plain-key");
}
