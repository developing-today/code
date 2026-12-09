#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};

#[test]
fn registry_insert_lookup_and_json_roundtrip() {
    let mut reg = WorldAccountRegistry::new();
    assert!(reg.is_empty());

    reg.insert(
        "arena",
        WorldChargeConfig {
            account: Some("acct-alpha".to_owned()),
            mode: ChargeMode::Caller,
        },
    );
    assert!(!reg.is_empty());
    assert_eq!(reg.account_for("arena"), Some("acct-alpha"));
    assert_eq!(reg.config_for("arena").unwrap().mode, ChargeMode::Caller);
    assert!(reg.config_for("missing").is_none());

    let raw = r#"{"worlds":{"lobby":{"account":"acct-beta","mode":"creator"}}}"#;
    let parsed = WorldAccountRegistry::from_json_str(raw).unwrap();
    assert_eq!(parsed.account_for("lobby"), Some("acct-beta"));
    assert_eq!(parsed.config_for("lobby").unwrap().mode, ChargeMode::Creator);
    assert!(WorldAccountRegistry::from_json_str("{not json").is_err());
}

#[test]
fn resolve_charge_account_precedence_and_creator_error() {
    let explicit = WorldChargeConfig {
        account: Some("acct-owner".to_owned()),
        mode: ChargeMode::Creator,
    };
    let resolved = resolve_charge_account("w1", Some(&explicit), Some("creator-a"), Some("caller-b"))
        .unwrap();
    assert_eq!(resolved, "acct-owner");

    let creator_mode = WorldChargeConfig {
        account: None,
        mode: ChargeMode::Creator,
    };
    assert_eq!(
        resolve_charge_account("w1", Some(&creator_mode), Some("creator-a"), Some("caller-b"))
            .unwrap(),
        "creator-a"
    );
    let err = resolve_charge_account("w1", Some(&creator_mode), None, Some("caller-b"))
        .unwrap_err();
    assert!(matches!(err, ChargeResolutionError::CreatorNotRecorded { .. }));

    assert_eq!(
        resolve_charge_account("w1", None, Some("creator-a"), Some("caller-b")).unwrap(),
        "caller-b"
    );
    assert_eq!(resolve_charge_account("w1", None, None, None).unwrap(), "w1");
}

#[test]
fn world_and_storage_quotas_enforce_bounds_and_release() {
    let mut wq = AccountWorldQuota::new(2);
    assert_eq!(wq.max_worlds(), 2);
    assert!(wq.try_acquire("acct", "w1").unwrap());
    assert!(!wq.try_acquire("acct", "w1").unwrap());
    assert!(wq.try_acquire("acct", "w2").unwrap());
    assert_eq!(wq.held_by("acct"), 2);
    assert!(wq.contains("acct", "w2"));
    assert!(wq.try_acquire("acct", "w3").is_err());

    wq.release("acct", "w1");
    assert_eq!(wq.held_by("acct"), 1);
    assert!(wq.try_acquire("acct", "w3").unwrap());

    let mut sq = AccountStorageQuota::new(1024);
    assert_eq!(sq.max_bytes(), 1024);
    sq.try_charge("acct", 600).unwrap();
    assert_eq!(sq.charged_by("acct"), 600);
    assert!(sq.try_charge("acct", 500).is_err());
    assert!(sq.try_charge("acct", u64::MAX).is_err());
    sq.release("acct", 200);
    assert_eq!(sq.charged_by("acct"), 400);
    sq.try_charge("acct", 500).unwrap();
    assert_eq!(sq.charged_by("acct"), 900);
}
