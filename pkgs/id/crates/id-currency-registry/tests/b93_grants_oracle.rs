#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_currency_registry::{
    CURRENCY_RANGE_START, GrantConfig, GrantError, GrantService, GrantState, InMemoryGrantStore,
    RegisterGrant, StubLedger, steam_key_hash, steam_key_hash_u64,
};

fn sample_request(key: &str) -> RegisterGrant {
    RegisterGrant {
        steam_key: key.to_owned(),
        user_id: "user-42".to_owned(),
        ledger: CURRENCY_RANGE_START,
        amount: 1_000,
        grant_pool_account_id: 100,
        holder_account_id: 200,
    }
}

#[test]
fn steam_key_hash_is_deterministic_and_distinct() {
    let h1 = steam_key_hash("KEY-AAA-111");
    let h2 = steam_key_hash("KEY-AAA-111");
    let h3 = steam_key_hash("KEY-BBB-222");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(steam_key_hash_u64(&h1), steam_key_hash_u64(&h2));
}

#[test]
fn register_and_vest_posts_balance_and_blocks_repeat_resolution() {
    let mut svc = GrantService::new(
        InMemoryGrantStore::new(),
        StubLedger::new(),
        GrantConfig::new(86_400),
    );
    let grant = svc
        .register(&sample_request("STEAM-VEST-1"), 1_000)
        .unwrap();
    assert_eq!(grant.state, GrantState::Pending);
    assert_eq!(svc.ledger().credits_pending(200), 1_000);

    let vested = svc.vest(grant.id, 90_000).unwrap();
    assert_eq!(vested.state, GrantState::Posted);
    assert!(vested.state.is_resolved());
    assert_eq!(svc.ledger().credits_posted(200), 1_000);

    assert!(matches!(
        svc.void(grant.id, 90_001),
        Err(GrantError::AlreadyResolved {
            state: GrantState::Posted,
            ..
        })
    ));
}

#[test]
fn register_and_void_releases_pending_hold_without_posting() {
    let mut svc = GrantService::new(
        InMemoryGrantStore::new(),
        StubLedger::new(),
        GrantConfig::new(86_400),
    );
    let grant = svc
        .register(&sample_request("STEAM-VOID-1"), 2_000)
        .unwrap();
    let voided = svc.void(grant.id, 3_000).unwrap();
    assert_eq!(voided.state, GrantState::Voided);
    assert!(voided.state.is_resolved());
    assert_eq!(svc.ledger().credits_posted(200), 0);
    assert_eq!(svc.ledger().credits_pending(200), 0);
}
