#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::QuotaClass;

fn class_with_calls(tool_calls: u64) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames: 100,
            tool_calls,
            program_invocations: 10,
        },
        replenishment: None,
    }
}

#[test]
fn ledger_admits_within_budget_and_rejects_exhaustion() {
    let mut ledger = AgentQuotaLedger::open([1; 32], "w1", "worker", class_with_calls(2), 100);
    let unit = Quota {
        frames: 1,
        tool_calls: 1,
        program_invocations: 0,
    };
    assert!(ledger.can_admit(100, unit));
    ledger.charge(100, unit).unwrap();
    ledger.charge(101, unit).unwrap();

    let err = ledger.charge(102, unit).unwrap_err();
    assert_eq!(err.axis, "tool_calls");
    assert_eq!(ledger.spend(102).tool_calls, 2);
}

#[test]
fn store_prevents_double_checkout_and_preserves_spend_across_reopen() {
    let mut store = QuotaLedgerStore::new();
    let key = [2; 32];
    let mut ledger = store.open(key, "w1", "worker", class_with_calls(5), 100).unwrap();
    assert!(store.is_checked_out(&key, "w1"));
    assert!(store.open(key, "w1", "worker", class_with_calls(5), 101).is_err());

    ledger
        .charge(
            102,
            Quota {
                frames: 3,
                tool_calls: 1,
                program_invocations: 0,
            },
        )
        .unwrap();
    assert!(store.close(ledger));
    assert!(!store.is_checked_out(&key, "w1"));

    let reopened = store.open(key, "w1", "worker", class_with_calls(10), 200).unwrap();
    assert_eq!(reopened.budget().tool_calls, 10);
    assert_eq!(reopened.spend_at(200).tool_calls, 1);
}

#[test]
fn store_restore_round_trips_ledgers_and_aggregates_by_role() {
    let mut l1 = AgentQuotaLedger::open([3; 32], "w1", "reader", class_with_calls(5), 10);
    l1.charge(
        11,
        Quota {
            frames: 2,
            tool_calls: 1,
            program_invocations: 0,
        },
    )
    .unwrap();
    let store = QuotaLedgerStore::restore(vec![l1]);
    let by_role = store.spend_by_role(12);
    assert_eq!(by_role.get("reader").map(|q| q.tool_calls), Some(1));
}
