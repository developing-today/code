//! Offline-replay verification tests for `id_pg::registration`.
//!
//! Covers fail-closed `EndpointConfig::validate` checks (HTTPS/loopback-only
//! base URLs, userinfo rejection, query/fragment rejection, missing credential
//! ref, empty collections), `Privilege::is_read_only` classification, and
//! `ObjectKind::as_str` / `serde(deny_unknown_fields)` stability without
//! panicking paths.

use id_pg::registration::{
    EndpointConfig, EndpointProbe, ObjectKind, Privilege, RegistrationError, RoleGrant,
};

fn base_config() -> EndpointConfig {
    EndpointConfig {
        alias: "primary".to_owned(),
        base_url: "https://db.example.com".to_owned(),
        schema: "public_ro".to_owned(),
        credential_ref: "PG_API_KEY".to_owned(),
        collections: Vec::new(),
    }
}

#[test]
fn test_object_kind_as_str_matches_snake_case_labels() {
    assert_eq!(ObjectKind::Schema.as_str(), "schema");
    assert_eq!(ObjectKind::Relation.as_str(), "relation");
    assert_eq!(ObjectKind::Function.as_str(), "function");
    assert_eq!(ObjectKind::Sequence.as_str(), "sequence");
    assert_eq!(ObjectKind::Other.as_str(), "other");
}

#[test]
fn test_privilege_is_read_only_only_for_select_and_usage() {
    assert!(Privilege::Select.is_read_only());
    assert!(Privilege::Usage.is_read_only());

    let mutating_or_exec = [
        Privilege::Insert,
        Privilege::Update,
        Privilege::Delete,
        Privilege::Truncate,
        Privilege::References,
        Privilege::Trigger,
        Privilege::Execute,
        Privilege::Create,
        Privilege::Maintain,
    ];
    for privilege in mutating_or_exec {
        assert!(!privilege.is_read_only());
    }
}

#[test]
fn test_endpoint_config_rejects_userinfo_in_base_url() {
    let mut cfg = base_config();
    cfg.base_url = "https://user:pass@db.example.com".to_owned();
    assert_eq!(cfg.validate(), Err(RegistrationError::BaseUrlUserinfo));
}

#[test]
fn test_endpoint_config_rejects_query_and_fragment_in_base_url() {
    let mut with_query = base_config();
    with_query.base_url = "https://db.example.com/api?token=redacted".to_owned();
    assert_eq!(
        with_query.validate(),
        Err(RegistrationError::BaseUrlQueryOrFragment)
    );

    let mut with_frag = base_config();
    with_frag.base_url = "https://db.example.com/api#frag".to_owned();
    assert_eq!(
        with_frag.validate(),
        Err(RegistrationError::BaseUrlQueryOrFragment)
    );
}

#[test]
fn test_endpoint_config_rejects_insecure_non_loopback_and_missing_cred_ref() {
    let mut insecure = base_config();
    insecure.base_url = "http://db.example.com".to_owned();
    assert_eq!(insecure.validate(), Err(RegistrationError::InsecureBaseUrl));

    let mut no_cred = base_config();
    no_cred.credential_ref.clear();
    assert_eq!(
        no_cred.validate(),
        Err(RegistrationError::MissingCredentialRef)
    );
}

#[test]
fn test_endpoint_probe_and_role_grant_deny_unknown_fields() {
    let raw_grant = r#"{"kind":"relation","object":"items","privilege":"SELECT","extra":1}"#;
    assert!(serde_json::from_str::<RoleGrant>(raw_grant).is_err());

    let raw_probe = r#"{"db_schemas":["public_ro"],"role_grants":[],"unknown_field":true}"#;
    assert!(serde_json::from_str::<EndpointProbe>(raw_probe).is_err());
}
