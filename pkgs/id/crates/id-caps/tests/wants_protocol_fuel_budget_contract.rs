//! Contract tests for `id_caps::fuel_budget` (`FuelQuote`, `ExecutionOutcome`,
//! `Measurement`, `SettlementReceipt`, `BudgetGrant`, `GrantBalance`,
//! `BudgetRefusal`, `FuelLedger`) verifying the metered quote/reserve/settle
//! lifecycle against `WANTS_PROTOCOL.md`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
    SettlementReceipt,
};
use proptest::prelude::*;

const NOW_MS: u64 = 1_000;

const fn assert_is_std_error<E: std::error::Error>(_: &E) {}

fn effect_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn root_grant(id: &str) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: "alice".to_owned(),
        executor: None,
        effect_classes: effect_set(&["net", "store"]),
        expires_at_ms: 10_000,
        revoked: false,
    }
}

fn child_grant(id: &str, parent: &str) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: Some(parent.to_owned()),
        payer: "alice".to_owned(),
        executor: Some("hub-1".to_owned()),
        effect_classes: effect_set(&["store"]),
        expires_at_ms: 5_000,
        revoked: false,
    }
}

fn make_quote(id: &str, max_guest: u64, max_host: u64, trap_guest: u64) -> FuelQuote {
    FuelQuote {
        quote_id: id.to_owned(),
        app_digest: "sha256:app".to_owned(),
        executor: "hub-1".to_owned(),
        payer: "alice".to_owned(),
        effect_classes: effect_set(&["store"]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_guest,
        schedule_version: 1,
        expires_at_ms: 2_000,
    }
}

#[test]
fn execution_outcome_serde_snake_case_and_deny_unknown_fields_contract() {
    let outcomes = [
        (ExecutionOutcome::Succeeded, "\"succeeded\""),
        (ExecutionOutcome::Trapped, "\"trapped\""),
        (ExecutionOutcome::NotStarted, "\"not_started\""),
    ];
    for (outcome, expected_json) in outcomes {
        let encoded = serde_json::to_string(&outcome);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            assert_eq!(json, expected_json);
            let decoded: Result<ExecutionOutcome, _> = serde_json::from_str(&json);
            assert_eq!(decoded.ok(), Some(outcome));
        }
    }

    // Strict deny_unknown_fields on FuelQuote, Measurement, SettlementReceipt, BudgetGrant.
    assert!(
        serde_json::from_str::<FuelQuote>(
            r#"{"quote_id":"q","app_digest":"d","executor":"e","payer":"p","effect_classes":[],"max_guest_units":1,"max_host_units":1,"trap_guest_charge":1,"schedule_version":1,"expires_at_ms":2,"extra":true}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<Measurement>(
            r#"{"outcome":"succeeded","guest_units":1,"host_units":0,"effect_receipts":[],"extra":1}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<BudgetGrant>(
            r#"{"grant_id":"g","parent":null,"payer":"a","executor":null,"effect_classes":[],"expires_at_ms":10,"revoked":false,"extra":1}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<SettlementReceipt>(
            r#"{"invocation_id":"i","grant_id":"g","payer":"a","quote_id":"q","app_digest":"d","schedule_version":1,"reserved_guest":1,"reserved_host":0,"debited_guest":1,"debited_host":0,"released":0,"outcome":"succeeded","effect_receipts":[],"extra":1}"#,
        )
        .is_err()
    );
}

#[test]
fn budget_refusal_display_std_error_and_serde_roundtrip() {
    let variants = [
        BudgetRefusal::UnknownGrant("g1".to_owned()),
        BudgetRefusal::DuplicateGrant("g1".to_owned()),
        BudgetRefusal::Revoked("g1".to_owned()),
        BudgetRefusal::Expired,
        BudgetRefusal::WrongExecutor,
        BudgetRefusal::WrongPayer,
        BudgetRefusal::EffectNotAllowed("net".to_owned()),
        BudgetRefusal::Widening,
        BudgetRefusal::Insufficient {
            needed: 50,
            available: 10,
        },
        BudgetRefusal::InvalidQuote,
        BudgetRefusal::UnknownInvocation("inv-1".to_owned()),
        BudgetRefusal::Conflict("inv-1".to_owned()),
        BudgetRefusal::OverReserve,
    ];

    for refusal in variants {
        assert_is_std_error(&refusal);
        assert!(!format!("{refusal}").is_empty());
        let encoded = serde_json::to_string(&refusal);
        assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<BudgetRefusal, _> = serde_json::from_str(&json);
            assert_eq!(decoded.ok(), Some(refusal));
        }
    }
}

#[test]
fn issue_split_narrowing_and_conservation_contract() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("root"), 1_000), Ok(()));
    assert_eq!(
        ledger.issue(root_grant("root"), 100),
        Err(BudgetRefusal::DuplicateGrant("root".to_owned()))
    );
    assert_eq!(
        ledger.issue(child_grant("orphan", "root"), 100),
        Err(BudgetRefusal::Widening)
    );

    // Split with wider expiry, wider effect class, wrong payer, or excess amount fails atomically.
    let mut late = child_grant("c1", "root");
    late.expires_at_ms = 20_000;
    assert_eq!(
        ledger.split(late, 100, NOW_MS),
        Err(BudgetRefusal::Widening)
    );

    let mut wider_effect = child_grant("c1", "root");
    wider_effect.effect_classes = effect_set(&["store", "billing"]);
    assert_eq!(
        ledger.split(wider_effect, 100, NOW_MS),
        Err(BudgetRefusal::EffectNotAllowed("billing".to_owned()))
    );

    let mut wrong_payer = child_grant("c1", "root");
    wrong_payer.payer = "bob".to_owned();
    assert_eq!(
        ledger.split(wrong_payer, 100, NOW_MS),
        Err(BudgetRefusal::WrongPayer)
    );

    assert_eq!(
        ledger.split(child_grant("c1", "root"), 1_001, NOW_MS),
        Err(BudgetRefusal::Insufficient {
            needed: 1_001,
            available: 1_000,
        })
    );

    // Valid split debits parent and credits child.
    assert_eq!(ledger.split(child_grant("c1", "root"), 400, NOW_MS), Ok(()));
    assert_eq!(
        ledger.balance("root"),
        Some(GrantBalance {
            available: 600,
            reserved: 0,
            consumed: 0,
        })
    );
    assert_eq!(
        ledger.balance("c1"),
        Some(GrantBalance {
            available: 400,
            reserved: 0,
            consumed: 0,
        })
    );
}

#[test]
fn reserve_settle_outcomes_validation_and_idempotency_contract() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("g"), 500), Ok(()));

    // Malformed quotes: trap_guest_charge > max_guest_units, or u64 overflow.
    assert_eq!(
        ledger.reserve("bad-trap", "g", &make_quote("q-bad", 10, 5, 11), NOW_MS),
        Err(BudgetRefusal::InvalidQuote)
    );
    assert_eq!(
        ledger.reserve(
            "bad-overflow",
            "g",
            &make_quote("q-ovf", u64::MAX, 1, 0),
            NOW_MS,
        ),
        Err(BudgetRefusal::InvalidQuote)
    );

    // Expired at exact boundary expires_at_ms == now_ms.
    assert_eq!(
        ledger.reserve("exp", "g", &make_quote("q-exp", 10, 0, 5), 2_000),
        Err(BudgetRefusal::Expired)
    );

    // Idempotent reserve while open, conflict on modified quote.
    let q1 = make_quote("q1", 60, 40, 25);
    assert_eq!(ledger.reserve("inv-1", "g", &q1, NOW_MS), Ok(()));
    assert_eq!(ledger.reserve("inv-1", "g", &q1, NOW_MS), Ok(()));
    assert_eq!(
        ledger.reserve("inv-1", "g", &make_quote("q1", 50, 40, 25), NOW_MS),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    // Trapped outcome bills trap_guest_charge (25) + host_units (10), ignoring measured guest_units (59).
    let trap_m = Measurement {
        outcome: ExecutionOutcome::Trapped,
        guest_units: 59,
        host_units: 10,
        effect_receipts: vec!["r-1".to_owned()],
    };
    let receipt = ledger.settle("inv-1", &trap_m);
    assert!(receipt.is_ok());
    if let Ok(rec) = receipt {
        assert_eq!(rec.debited_guest, 25);
        assert_eq!(rec.debited_host, 10);
        assert_eq!(rec.released, 65);
        // Settling again with the identical measurement returns the same receipt.
        assert_eq!(ledger.settle("inv-1", &trap_m), Ok(rec));
    }

    // Re-reserving a settled invocation ID is refused as Conflict.
    assert_eq!(
        ledger.reserve("inv-1", "g", &q1, NOW_MS),
        Err(BudgetRefusal::Conflict("inv-1".to_owned()))
    );

    // NotStarted releases full reservation regardless of measured counts.
    let q2 = make_quote("q2", 30, 20, 10);
    assert_eq!(ledger.reserve("inv-2", "g", &q2, NOW_MS), Ok(()));
    let cancelled = Measurement {
        outcome: ExecutionOutcome::NotStarted,
        guest_units: 999,
        host_units: 999,
        effect_receipts: Vec::new(),
    };
    let cancel_rec = ledger.settle("inv-2", &cancelled);
    assert!(cancel_rec.is_ok());
    if let Ok(rec) = cancel_rec {
        assert_eq!(rec.debited_guest, 0);
        assert_eq!(rec.debited_host, 0);
        assert_eq!(rec.released, 50);
    }

    assert_eq!(
        ledger.balance("g"),
        Some(GrantBalance {
            available: 465,
            reserved: 0,
            consumed: 35,
        })
    );
}

#[test]
fn ancestor_revocation_blocks_descendants_and_ledger_json_roundtrips() {
    let mut ledger = FuelLedger::new();
    assert_eq!(ledger.issue(root_grant("root"), 1_000), Ok(()));
    assert_eq!(ledger.split(child_grant("c1", "root"), 500, NOW_MS), Ok(()));

    let grandchild = BudgetGrant {
        grant_id: "c2".to_owned(),
        parent: Some("c1".to_owned()),
        payer: "alice".to_owned(),
        executor: Some("hub-1".to_owned()),
        effect_classes: effect_set(&["store"]),
        expires_at_ms: 4_000,
        revoked: false,
    };
    assert_eq!(ledger.split(grandchild, 200, NOW_MS), Ok(()));
    assert_eq!(
        ledger.reserve("inv-open", "c2", &make_quote("q-open", 20, 10, 5), NOW_MS),
        Ok(())
    );

    assert_eq!(ledger.revoke("root"), Ok(()));
    let snapshot = ledger.clone();

    assert_eq!(
        ledger.reserve("inv-new", "c2", &make_quote("q-new", 10, 0, 5), NOW_MS),
        Err(BudgetRefusal::Revoked("root".to_owned()))
    );
    assert_eq!(
        ledger.split(child_grant("c3", "c2"), 10, NOW_MS),
        Err(BudgetRefusal::Revoked("root".to_owned()))
    );
    assert_eq!(ledger, snapshot);

    let encoded = serde_json::to_string(&ledger);
    assert!(encoded.is_ok());
    if let Ok(json) = encoded {
        let decoded: Result<FuelLedger, _> = serde_json::from_str(&json);
        assert_eq!(decoded.ok(), Some(ledger));
    }
}

proptest! {
    #[test]
    fn prop_reserve_and_settle_always_conserve_total_units(
        issued in 1u64..=10_000,
        max_guest in 0u64..=5_000,
        max_host in 0u64..=5_000,
        trap_guest in 0u64..=5_000,
        used_guest in 0u64..=6_000,
        used_host in 0u64..=6_000,
        outcome_idx in 0u8..3,
    ) {
        let mut ledger = FuelLedger::new();
        prop_assert_eq!(ledger.issue(root_grant("g"), issued), Ok(()));

        let trap = trap_guest.min(max_guest);
        let q = make_quote("q", max_guest, max_host, trap);
        let reserve_total = max_guest + max_host;

        match ledger.reserve("inv", "g", &q, NOW_MS) {
            Ok(()) => {
                prop_assert!(reserve_total <= issued);
                let bal = ledger.balance("g");
                prop_assert_eq!(
                    bal,
                    Some(GrantBalance {
                        available: issued - reserve_total,
                        reserved: reserve_total,
                        consumed: 0,
                    })
                );

                let outcome = match outcome_idx {
                    0 => ExecutionOutcome::Succeeded,
                    1 => ExecutionOutcome::Trapped,
                    _ => ExecutionOutcome::NotStarted,
                };
                let m = Measurement {
                    outcome,
                    guest_units: used_guest,
                    host_units: used_host,
                    effect_receipts: Vec::new(),
                };
                match ledger.settle("inv", &m) {
                    Ok(rec) => {
                        prop_assert_eq!(rec.debited_guest + rec.debited_host + rec.released, reserve_total);
                        if let Some(after) = ledger.balance("g") {
                            prop_assert_eq!(after.reserved, 0);
                            prop_assert_eq!(after.available + after.reserved + after.consumed, issued);
                        }
                    }
                    Err(BudgetRefusal::OverReserve) => {
                        prop_assert_eq!(ledger.balance("g"), bal);
                    }
                    Err(other) => {
                        return Err(TestCaseError::fail(format!("unexpected settle refusal: {other}")));
                    }
                }
            }
            Err(BudgetRefusal::Insufficient { needed, available }) => {
                prop_assert_eq!(needed, reserve_total);
                prop_assert_eq!(available, issued);
                prop_assert!(reserve_total > issued);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected reserve refusal: {other}")));
            }
        }
    }

    #[test]
    fn prop_split_always_conserves_parent_plus_child_available(
        issued in 0u64..=100_000,
        split_amount in 0u64..=150_000,
    ) {
        let mut ledger = FuelLedger::new();
        prop_assert_eq!(ledger.issue(root_grant("root"), issued), Ok(()));

        match ledger.split(child_grant("child", "root"), split_amount, NOW_MS) {
            Ok(()) => {
                prop_assert!(split_amount <= issued);
                let p = ledger.balance("root");
                let c = ledger.balance("child");
                prop_assert_eq!(
                    p,
                    Some(GrantBalance {
                        available: issued - split_amount,
                        reserved: 0,
                        consumed: 0,
                    })
                );
                prop_assert_eq!(
                    c,
                    Some(GrantBalance {
                        available: split_amount,
                        reserved: 0,
                        consumed: 0,
                    })
                );
            }
            Err(BudgetRefusal::Insufficient { needed, available }) => {
                prop_assert!(split_amount > issued);
                prop_assert_eq!(needed, split_amount);
                prop_assert_eq!(available, issued);
                prop_assert_eq!(ledger.balance("child"), None);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected split refusal: {other}")));
            }
        }
    }
}
