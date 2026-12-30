//! Defensive offline-replay verification guards for `id_currency_registry::grants`.
//!
//! Covers single-redemption idempotency on `steam_key_hash`, at-most-once hold
//! resolution (`GrantError::AlreadyResolved`), zero/out-of-range amount guards,
//! partial-refund void-and-reissue correction lineage preserving original
//! `window_ends_at`, and late-refund clawback-then-debt invariants.
//!
//! Refs #2294

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_currency_registry::grants::{
    GrantConfig, GrantError, GrantService, GrantState, InMemoryGrantStore, RegisterGrant,
    StubLedger, steam_key_hash,
};

const POOL_ACCOUNT: u128 = 10_001;
const HOLDER_ACCOUNT: u128 = 20_002;
const LEDGER_ID: u32 = 0x0010_0001;
const FOURTEEN_DAYS: u64 = 14 * 24 * 60 * 60;

fn service() -> GrantService<InMemoryGrantStore, StubLedger> {
    GrantService::new(
        InMemoryGrantStore::new(),
        StubLedger::new(),
        GrantConfig::new(FOURTEEN_DAYS),
    )
}

fn register_req(steam_key: &str, amount: u128) -> RegisterGrant {
    RegisterGrant {
        steam_key: steam_key.to_owned(),
        user_id: "user-offline-replay".to_owned(),
        ledger: LEDGER_ID,
        amount,
        grant_pool_account_id: POOL_ACCOUNT,
        holder_account_id: HOLDER_ACCOUNT,
    }
}

#[test]
fn duplicate_steam_key_replay_is_idempotent_and_never_double_holds() {
    let mut svc = service();
    let req = register_req("STEAM-KEY-REPLAY-0001", 500);

    let first = svc.register(&req, 1_700_000_000).unwrap();
    let replay = svc.register(&req, 1_700_000_060).unwrap();

    assert_eq!(first.id, replay.id);
    assert_eq!(first.pending_transfer_id, replay.pending_transfer_id);
    assert_eq!(
        first.steam_key_hash,
        steam_key_hash("STEAM-KEY-REPLAY-0001")
    );
    assert_eq!(svc.ledger().credits_pending(HOLDER_ACCOUNT), 500);
    assert_eq!(svc.ledger().credits_posted(HOLDER_ACCOUNT), 0);
}

#[test]
fn double_vest_and_void_after_vest_return_already_resolved() {
    let mut svc = service();
    let grant = svc
        .register(&register_req("STEAM-KEY-RESOLVE-0002", 1_000), 1_000)
        .unwrap();

    let vested = svc.vest(grant.id, 1_000 + FOURTEEN_DAYS).unwrap();
    assert_eq!(vested.state, GrantState::Posted);
    assert_eq!(svc.ledger().credits_posted(HOLDER_ACCOUNT), 1_000);
    assert_eq!(svc.ledger().credits_pending(HOLDER_ACCOUNT), 0);

    let second_vest = svc.vest(grant.id, 1_000 + FOURTEEN_DAYS + 10);
    assert_eq!(
        second_vest,
        Err(GrantError::AlreadyResolved {
            grant_id: grant.id,
            state: GrantState::Posted,
        })
    );

    let void_after_vest = svc.void(grant.id, 1_000 + FOURTEEN_DAYS + 20);
    assert_eq!(
        void_after_vest,
        Err(GrantError::AlreadyResolved {
            grant_id: grant.id,
            state: GrantState::Posted,
        })
    );
}

#[test]
fn partial_refund_voids_original_and_reissue_preserves_original_window() {
    let mut svc = service();
    let redeemed_at = 5_000;
    let original = svc
        .register(&register_req("STEAM-KEY-PARTIAL-0003", 1_000), redeemed_at)
        .unwrap();

    // Out-of-bounds partial refund amounts must fail without mutating state.
    assert!(matches!(
        svc.refund_partial(
            original.id,
            0,
            POOL_ACCOUNT,
            HOLDER_ACCOUNT,
            redeemed_at + 10
        ),
        Err(GrantError::InvalidAmount {
            attempted: 0,
            grant_amount: 1_000
        })
    ));
    assert!(matches!(
        svc.refund_partial(
            original.id,
            1_000,
            POOL_ACCOUNT,
            HOLDER_ACCOUNT,
            redeemed_at + 10
        ),
        Err(GrantError::InvalidAmount {
            attempted: 1_000,
            grant_amount: 1_000
        })
    ));

    let (voided, reissue) = svc
        .refund_partial(
            original.id,
            300,
            POOL_ACCOUNT,
            HOLDER_ACCOUNT,
            redeemed_at + 3_600,
        )
        .unwrap();

    assert_eq!(voided.state, GrantState::Voided);
    assert_eq!(reissue.state, GrantState::Pending);
    assert_eq!(reissue.amount, 700);
    assert_eq!(reissue.correction_of, Some(original.id));
    assert_eq!(reissue.window_started_at, original.window_started_at);
    assert_eq!(reissue.window_ends_at, original.window_ends_at);
    assert_eq!(svc.ledger().credits_posted(HOLDER_ACCOUNT), 0);
    assert_eq!(svc.ledger().credits_pending(HOLDER_ACCOUNT), 700);
}

#[test]
fn late_refund_rejects_unposted_and_marks_debt_when_posted_balance_is_spent() {
    let mut svc = service();
    let grant = svc
        .register(&register_req("STEAM-KEY-LATE-0004", 800), 10_000)
        .unwrap();

    // Clawback on a still-pending hold must be rejected as NotPosted.
    assert_eq!(
        svc.refund_late(grant.id, 800, POOL_ACCOUNT, HOLDER_ACCOUNT, 10_100),
        Err(GrantError::NotPosted {
            grant_id: grant.id,
            state: GrantState::Pending,
        })
    );

    // Vest and spend the posted balance before the late refund arrives.
    svc.vest(grant.id, 10_000 + FOURTEEN_DAYS).unwrap();
    svc.ledger_mut().spend_posted(HOLDER_ACCOUNT, 800);
    assert_eq!(svc.ledger().credits_posted(HOLDER_ACCOUNT), 0);

    let debt_grant = svc
        .refund_late(
            grant.id,
            800,
            POOL_ACCOUNT,
            HOLDER_ACCOUNT,
            10_000 + FOURTEEN_DAYS + 100,
        )
        .unwrap();
    assert_eq!(debt_grant.state, GrantState::Debt);
    assert_eq!(svc.ledger().credits_posted(HOLDER_ACCOUNT), 0);

    // Replaying the late refund after Debt must fail with AlreadyResolved.
    assert_eq!(
        svc.refund_late(
            grant.id,
            800,
            POOL_ACCOUNT,
            HOLDER_ACCOUNT,
            10_000 + FOURTEEN_DAYS + 200,
        ),
        Err(GrantError::AlreadyResolved {
            grant_id: grant.id,
            state: GrantState::Debt,
        })
    );
}
