#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::account_charge::{
    AccountStorageQuota, AccountWorldQuota, ChargeMode, WorldAccountRegistry, WorldChargeConfig,
    resolve_charge_account,
};

#[test]
fn charge_resolution_and_world_storage_quotas() {
    let mut reg = WorldAccountRegistry::new();
    assert!(reg.is_empty());
    reg.insert(
        "world-a",
        WorldChargeConfig {
            account: Some("acct-1".to_owned()),
            mode: ChargeMode::Caller,
        },
    );
    assert_eq!(reg.account_for("world-a"), Some("acct-1"));

    let caller_cfg = WorldChargeConfig {
        account: None,
        mode: ChargeMode::Caller,
    };
    assert_eq!(
        resolve_charge_account("world-a", &caller_cfg, Some("creator-1"), Some("caller-1"))
            .unwrap(),
        "caller-1"
    );

    let creator_cfg = WorldChargeConfig {
        account: None,
        mode: ChargeMode::Creator,
    };
    assert_eq!(
        resolve_charge_account("world-a", &creator_cfg, Some("creator-1"), Some("caller-1"))
            .unwrap(),
        "creator-1"
    );
    assert!(resolve_charge_account("world-a", &creator_cfg, None, Some("caller-1")).is_err());

    let mut wq = AccountWorldQuota::new(1);
    assert!(wq.try_acquire("acct-1", "w1").unwrap());
    assert!(wq.contains("acct-1", "w1"));
    assert!(wq.try_acquire("acct-1", "w2").is_err());
    wq.release("acct-1", "w1");
    assert_eq!(wq.held_by("acct-1"), 0);

    let mut sq = AccountStorageQuota::new(1024);
    sq.try_charge("acct-1", 600).unwrap();
    assert!(sq.try_charge("acct-1", 500).is_err());
    sq.release("acct-1", 200);
    assert_eq!(sq.charged_by("acct-1"), 400);
}
