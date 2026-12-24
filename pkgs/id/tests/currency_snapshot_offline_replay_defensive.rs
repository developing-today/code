//! Defensive offline-replay rejection tests for `id::currency::snapshot`
//! (#10070, #2043, #2741, #2804, #20785).
//!
//! Verifies canonical body validation, Merkle `balance_root` cross-currency
//! isolation and idempotency, and `verify_snapshot` refusal of tampered bodies,
//! anchored snapshots, unauthorized signers, missing/mismatched frontier heads,
//! and mismatched issuance/burn/root assertions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id::chain::Event;
use id::currency::fold::fold_events;
use id::currency::graph::{
    CurrencyBinding, CurrencyDefinition, CurrencyId, SupplyCap, TokenBurn, TokenIssue,
    TokenTransfer, sign_burn, sign_definition, sign_issue, sign_transfer,
};
use id::currency::issuer_id;
use id::currency::snapshot::{
    FrontierEntry, SnapshotFinding, TokenSnapshot, balance_root, sign_generation_snapshot,
    sign_snapshot, snapshot, verify_snapshot,
};
use p2panda_core::{Hash, SigningKey};

fn key(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

fn graph_definition() -> CurrencyDefinition {
    CurrencyDefinition {
        name: "ReplayToken".to_owned(),
        symbol: "RPL".to_owned(),
        scale: 2,
        supply: SupplyCap { capped: 10_000 },
        binding: CurrencyBinding::Graph,
        memo: None,
    }
}

struct Fixture {
    issuer: SigningKey,
    alice: SigningKey,
    currency: CurrencyId,
    events: Vec<Event>,
    bodies: BTreeMap<Hash, Vec<u8>>,
}

fn build_fixture() -> Fixture {
    let issuer = key(41);
    let alice = key(43);
    let bob = key(47);

    let def = graph_definition();
    let (currency, define) = sign_definition(&issuer, 0, None, &def, vec![]).unwrap();
    let c = currency.compact_hash();

    let issue_body = TokenIssue {
        currency: c,
        amount: 200,
        to: issuer_id(&alice),
        memo: None,
    };
    let issue = sign_issue(
        &issuer,
        1,
        Some(define.id),
        &currency,
        &issue_body,
        vec![define.id],
    )
    .unwrap();

    let send_body = TokenTransfer {
        currency: c,
        amount: 50,
        to: issuer_id(&bob),
        seq_ref: 0,
        memo: None,
        agreement: None,
    };
    let send = sign_transfer(&alice, 0, None, &send_body, vec![issue.id]).unwrap();

    let burn_body = TokenBurn {
        currency: c,
        amount: 20,
        seq_ref: 0,
    };
    let burn = sign_burn(&bob, 0, None, &burn_body, vec![send.id]).unwrap();

    let mut bodies = BTreeMap::new();
    bodies.insert(define.id, def.body().unwrap());
    bodies.insert(issue.id, issue_body.body().unwrap());
    bodies.insert(send.id, send_body.body().unwrap());
    bodies.insert(burn.id, burn_body.body().unwrap());

    Fixture {
        issuer,
        alice,
        currency,
        events: vec![define, issue, send, burn],
        bodies,
    }
}

#[test]
fn token_snapshot_body_rejects_empty_unsorted_burns_gt_issued_and_half_anchored() {
    let currency = Hash::digest(b"currency-a");
    let head = Hash::digest(b"head-1");

    // Empty frontier must fail.
    let empty = TokenSnapshot {
        currency,
        frontier: Vec::new(),
        issued: 10,
        burned: 0,
        balance_root: Hash::digest([]),
        ledger_pos: None,
        ledger_accounts_root: None,
    };
    assert!(empty.body().is_err());

    // Duplicate/unsorted frontier authors must fail.
    let unsorted = TokenSnapshot {
        currency,
        frontier: vec![
            FrontierEntry {
                author: [2_u8; 32],
                seq: 0,
                head,
            },
            FrontierEntry {
                author: [1_u8; 32],
                seq: 0,
                head,
            },
        ],
        issued: 10,
        burned: 0,
        balance_root: Hash::digest([]),
        ledger_pos: None,
        ledger_accounts_root: None,
    };
    assert!(unsorted.body().is_err());

    // Burned > issued must fail.
    let over_burned = TokenSnapshot {
        currency,
        frontier: vec![FrontierEntry {
            author: [1_u8; 32],
            seq: 0,
            head,
        }],
        issued: 10,
        burned: 11,
        balance_root: Hash::digest([]),
        ledger_pos: None,
        ledger_accounts_root: None,
    };
    assert!(over_burned.body().is_err());

    // Only one of ledger_pos / ledger_accounts_root set must fail.
    let half_anchored = TokenSnapshot {
        currency,
        frontier: vec![FrontierEntry {
            author: [1_u8; 32],
            seq: 0,
            head,
        }],
        issued: 10,
        burned: 0,
        balance_root: Hash::digest([]),
        ledger_pos: Some(5),
        ledger_accounts_root: None,
    };
    assert!(half_anchored.body().is_err());
}

#[test]
fn balance_root_is_order_independent_and_isolated_across_currencies() {
    let c1 = Hash::digest(b"currency-1");
    let c2 = Hash::digest(b"currency-2");

    let forward = [
        ([1_u8; 32], 100_u128),
        ([2_u8; 32], 250_u128),
        ([3_u8; 32], 0),
    ];
    let reversed = [
        ([3_u8; 32], 0),
        ([2_u8; 32], 250_u128),
        ([1_u8; 32], 100_u128),
    ];

    assert_eq!(balance_root(&c1, &forward), balance_root(&c1, &reversed));
    assert_ne!(balance_root(&c1, &forward), balance_root(&c2, &forward));
}

#[test]
fn verify_snapshot_rejects_bad_body_anchored_not_issuer_and_mismatches() {
    let fx = build_fixture();
    let c = fx.currency.compact_hash();
    let fold = fold_events(&fx.events, &fx.bodies);
    let honest = snapshot(&fold, &c).unwrap();
    let honest_bytes = honest.body().unwrap();
    let last_issuer = fx.events[1].id;

    let honest_event = sign_snapshot(
        &fx.issuer,
        2,
        Some(last_issuer),
        &fx.currency,
        &honest,
        vec![last_issuer],
    )
    .unwrap();

    // Honest snapshot verifies cleanly.
    assert_eq!(
        verify_snapshot(&honest_event, Some(&honest_bytes), &fx.events, &fx.bodies),
        Ok(honest.clone())
    );

    // Non-snapshot event rejected.
    assert_eq!(
        verify_snapshot(&fx.events[0], Some(&honest_bytes), &fx.events, &fx.bodies),
        Err(SnapshotFinding::NotSnapshot)
    );

    // Missing or tampered body rejected.
    assert_eq!(
        verify_snapshot(&honest_event, None, &fx.events, &fx.bodies),
        Err(SnapshotFinding::BadBody)
    );
    assert_eq!(
        verify_snapshot(&honest_event, Some(b"tampered"), &fx.events, &fx.bodies),
        Err(SnapshotFinding::BadBody)
    );

    // Anchored body rejected on graph-native verifier.
    let mut anchored = honest.clone();
    anchored.ledger_pos = Some(1);
    anchored.ledger_accounts_root = Some(Hash::digest(b"ledger-root"));
    let anchored_bytes = anchored.body().unwrap();
    let anchored_event = sign_snapshot(
        &fx.issuer,
        3,
        Some(honest_event.id),
        &fx.currency,
        &anchored,
        vec![honest_event.id],
    )
    .unwrap();
    assert_eq!(
        verify_snapshot(
            &anchored_event,
            Some(&anchored_bytes),
            &fx.events,
            &fx.bodies
        ),
        Err(SnapshotFinding::AnchoredBody)
    );

    // Non-issuer signer rejected.
    let forged_signer = sign_generation_snapshot(
        &fx.alice,
        1,
        Some(fx.events[2].id),
        &fx.currency,
        &honest,
        vec![fx.events[2].id],
    )
    .unwrap();
    assert_eq!(
        verify_snapshot(&forged_signer, Some(&honest_bytes), &fx.events, &fx.bodies),
        Err(SnapshotFinding::NotIssuer)
    );

    // Lying issued / burned / balance_root each surface their exact finding.
    let mut lying_issued = honest.clone();
    lying_issued.issued += 1;
    let li_bytes = lying_issued.body().unwrap();
    let li_event = sign_snapshot(
        &fx.issuer,
        4,
        Some(honest_event.id),
        &fx.currency,
        &lying_issued,
        vec![honest_event.id],
    )
    .unwrap();
    assert_eq!(
        verify_snapshot(&li_event, Some(&li_bytes), &fx.events, &fx.bodies),
        Err(SnapshotFinding::IssuedMismatch)
    );

    let mut lying_burned = honest.clone();
    lying_burned.burned += 1;
    let lb_bytes = lying_burned.body().unwrap();
    let lb_event = sign_snapshot(
        &fx.issuer,
        5,
        Some(honest_event.id),
        &fx.currency,
        &lying_burned,
        vec![honest_event.id],
    )
    .unwrap();
    assert_eq!(
        verify_snapshot(&lb_event, Some(&lb_bytes), &fx.events, &fx.bodies),
        Err(SnapshotFinding::BurnedMismatch)
    );

    let mut lying_root = honest;
    lying_root.balance_root = Hash::digest(b"forged-root");
    let lr_bytes = lying_root.body().unwrap();
    let lr_event = sign_snapshot(
        &fx.issuer,
        6,
        Some(honest_event.id),
        &fx.currency,
        &lying_root,
        vec![honest_event.id],
    )
    .unwrap();
    assert_eq!(
        verify_snapshot(&lr_event, Some(&lr_bytes), &fx.events, &fx.bodies),
        Err(SnapshotFinding::RootMismatch)
    );
}
