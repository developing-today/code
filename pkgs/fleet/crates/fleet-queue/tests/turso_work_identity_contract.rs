#![cfg(feature = "queue-broker")]

use fleet_queue::turso_queue::{WorkIdentity, dedupe_key_base, kind_family};

#[test]
fn kind_family_maps_known_kinds_and_rejects_unknown() {
    // Real packet kinds map to their families (work_identity.rs kind_family).
    assert_eq!(kind_family("small_fix"), Some("fix"));
    assert_eq!(kind_family("triage"), Some("triage"));
    assert_eq!(kind_family("pr_shepherd"), Some("pr_shepherd"));
    assert_eq!(kind_family("prompt"), Some("prompt"));
    // "fix" is a family, not a kind; "review" is a wait-kind, not a packet kind.
    assert_eq!(kind_family("fix"), None);
    assert_eq!(kind_family("review"), None);
    // Kinds with no single family (multi-family / recurring) map to None.
    assert_eq!(kind_family("ci_investigation"), None);
    assert_eq!(kind_family("second_pass"), None);
    assert_eq!(kind_family("feature_slice"), None);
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
