#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, ChargeResolutionError,
    WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};

#[test]
fn registry_json_round_trip_and_lookup() {
    let mut reg = WorldAccountRegistry::new();
    assert!(reg.is_empty());
    reg.insert(
        "world-alpha",
        WorldChargeConfig {
            account: Some("acct-alpha".to_owned()),
            mode: ChargeMode::Creator,
        },
    );
    assert!(!reg.is_empty());
    assert_eq!(reg.account_for("world-alpha"), Some("acct-alpha"));
    assert_eq!(
        reg.config_for("world-alpha").unwrap().mode,
        ChargeMode::Creator
    );

    let json = serde_json::to_string(&reg).unwrap();
    let parsed = WorldAccountRegistry::from_json_str(&json).unwrap();
    assert_eq!(parsed.account_for("world-alpha"), Some("acct-alpha"));
    assert_eq!(parsed.account_for("missing"), None);
}

#[test]
fn world_quota_enforces_cap_and_releases() {
    let mut quota = AccountWorldQuota::new(2);
    assert_eq!(quota.max_worlds(), 2);
    assert_eq!(quota.try_acquire("acct-1", "w1").unwrap(), true);
    // Re-acquiring an already held world is idempotent.
    assert_eq!(quota.try_acquire("acct-1", "w1").unwrap(), false);
    assert_eq!(quota.try_acquire("acct-1", "w2").unwrap(), true);
    assert!(quota.contains("acct-1", "w2"));
    assert_eq!(quota.held_by("acct-1"), 2);

    let err = quota.try_acquire("acct-1", "w3").unwrap_err();
    assert_eq!(err.account, "acct-1");
    assert_eq!(err.limit, 2);
    assert_eq!(err.held, 2);

    quota.release("acct-1", "w1");
    assert_eq!(quota.held_by("acct-1"), 1);
    assert_eq!(quota.try_acquire("acct-1", "w3").unwrap(), true);
}

#[test]
fn storage_quota_and_principal_resolution() {
    let mut storage = AccountStorageQuota::new(100);
    assert_eq!(storage.max_bytes(), 100);
    storage.try_charge("acct-1", 60).unwrap();
    assert_eq!(storage.charged_by("acct-1"), 60);
    let refusal = storage.try_charge("acct-1", 50).unwrap_err();
    assert_eq!(refusal.limit_bytes, 100);
    assert_eq!(refusal.charged_bytes, 60);
    assert_eq!(refusal.requested_bytes, 50);

    storage.release("acct-1", 40);
    assert_eq!(storage.charged_by("acct-1"), 20);
    storage.try_charge("acct-1", 80).unwrap();

    let cfg = WorldChargeConfig {
        account: None,
        mode: ChargeMode::Creator,
    };
    let resolved =
        resolve_charge_account("w1", &cfg, Some("creator-key"), Some("caller-key")).unwrap();
    assert_eq!(resolved, "creator-key");

    let missing_creator = resolve_charge_account("w1", &cfg, None, Some("caller-key")).unwrap_err();
    assert!(matches!(
        missing_creator,
        ChargeResolutionError::CreatorNotRecorded { .. }
    ));
}
