#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::grants::{Grant, GrantError, GrantOp};

#[test]
fn grant_ops_allows_and_error_codes() {
    assert_eq!(GrantOp::Read.as_str(), "read");
    assert_eq!(GrantOp::Write.as_str(), "write");
    assert_eq!(GrantOp::Delete.as_str(), "delete");

    let grant = Grant {
        group_id: "team-a".to_owned(),
        database_name: "team-a-db".to_owned(),
        registry_id: "fleet-kv-central".to_owned(),
        namespace: "app".to_owned(),
        allowed_ops: vec![GrantOp::Read, GrantOp::Write],
        policy_epoch: 1,
    };
    assert!(grant.allows(GrantOp::Read));
    assert!(grant.allows(GrantOp::Write));
    assert!(!grant.allows(GrantOp::Delete));

    let err = GrantError::UnknownGroup("ghost".to_owned());
    assert!(!err.code().is_empty());
    assert!(err.to_string().contains("ghost"));
}
