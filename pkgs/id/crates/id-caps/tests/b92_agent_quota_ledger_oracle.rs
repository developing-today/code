#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

fn quota_class(frames: u64, tool_calls: u64, every_secs: Option<u64>) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls,
            program_invocations: 5,
        },
        replenishment: every_secs.map(|s| Replenishment {
            every_secs: s,
            amount: Quota {
                frames: 1,
                tool_calls: 1,
                program_invocations: 1,
            },
        }),
    }
}

#[test]
fn ledger_charges_within_budget_and_refuses_exhaustion() {
    let mut ledger = AgentQuotaLedger::open(
        [1u8; 32],
        "world-a",
        "participant",
        quota_class(2, 2, Some(60)),
        1_000,
    );
    let one_call = Quota {
        frames: 0,
        tool_calls: 1,
        program_invocations: 0,
    };
    assert!(ledger.can_admit(1_000, one_call));
    ledger.charge(1_000, one_call).unwrap();
    ledger.charge(1_010, one_call).unwrap();
    assert!(!ledger.can_admit(1_010, one_call));
    let err = ledger.charge(1_010, one_call).unwrap_err();
    assert_eq!(err.axis, "tool_calls");
    assert_eq!(err.replenishes_at, Some(1_060));
}

#[test]
fn ledger_replenishes_after_period_and_ignores_backwards_clock() {
    let mut ledger = AgentQuotaLedger::open(
        [2u8; 32],
        "world-a",
        "participant",
        quota_class(1, 1, Some(30)),
        1_000,
    );
    let one = Quota {
        frames: 1,
        tool_calls: 0,
        program_invocations: 0,
    };
    ledger.charge(1_000, one).unwrap();
    assert!(!ledger.can_admit(950, one));
    assert!(ledger.can_admit(1_030, one));
    assert_eq!(ledger.spend_at(1_030), Quota::zero());
}

#[test]
fn quota_ledger_store_tracks_checkout_and_close_roundtrip() {
    let mut store = QuotaLedgerStore::new();
    let key = [3u8; 32];
    let mut ledger = store
        .open(key, "world-b", "builder", quota_class(10, 10, None), 500)
        .unwrap();
    assert!(store.is_checked_out(&key, "world-b"));
    assert!(store
        .open(key, "world-b", "builder", quota_class(10, 10, None), 500)
        .is_err());
    ledger
        .charge(
            505,
            Quota {
                frames: 0,
                tool_calls: 2,
                program_invocations: 0,
            },
        )
        .unwrap();
    assert!(store.close(ledger));
    assert!(!store.is_checked_out(&key, "world-b"));
    let spend = store.spend_for_agent(&key, "world-b", 510).unwrap();
    assert_eq!(spend.tool_calls, 2);
}
