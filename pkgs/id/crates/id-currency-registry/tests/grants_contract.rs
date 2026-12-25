#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_currency_registry::grants::{
    DEFAULT_TIMEOUT_SLACK_SECONDS, Grant, GrantConfig, GrantState, GrantStore, GrantStoreError,
    InMemoryGrantStore, steam_key_hash, steam_key_hash_u64,
};

#[test]
fn grant_state_and_steam_key_hashing_contracts() {
    assert!(!GrantState::Pending.is_resolved());
    assert!(GrantState::Posted.is_resolved());
    assert!(GrantState::Voided.is_resolved());
    assert!(GrantState::Expired.is_resolved());
    assert_eq!(GrantState::Pending.as_str(), "pending");

    let h1 = steam_key_hash("KEY-1234-ABCD");
    let h2 = steam_key_hash("KEY-1234-ABCD");
    assert_eq!(h1, h2);
    assert_eq!(steam_key_hash_u64(&h1), steam_key_hash_u64(&h2));

    let cfg = GrantConfig::new(86_400);
    assert_eq!(cfg.window_seconds, 86_400);
    assert_eq!(cfg.timeout_slack_seconds, DEFAULT_TIMEOUT_SLACK_SECONDS);
}

#[test]
fn in_memory_grant_store_inserts_queries_and_rejects_duplicate_ids() {
    let mut store = InMemoryGrantStore::new();
    let hash = steam_key_hash("STEAM-KEY-1");
    let grant = Grant {
        id: 101,
        steam_key_hash: hash,
        user_id: "user-1".to_owned(),
        ledger: 1_048_576,
        amount: 500,
        state: GrantState::Pending,
        pending_transfer_id: 201,
        resolution_transfer_id: None,
        window_started_at: 1_000,
        window_ends_at: 2_000,
        created_at: 1_000,
        updated_at: 1_000,
        attempt_count: 1,
        last_error: None,
        correction_of: None,
    };

    store.insert_grant(&grant).unwrap();
    assert_eq!(store.grant(101).unwrap().amount, 500);
    assert_eq!(store.grant_by_key_hash(&hash).unwrap().id, 101);
    assert_eq!(store.grants_for_user("user-1").len(), 1);

    let dup = store.insert_grant(&grant).unwrap_err();
    assert!(matches!(dup, GrantStoreError::DuplicateGrantId(101)));
}
