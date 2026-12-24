#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

fn class(frames: u64, calls: u64, prog: u64, every_secs: Option<u64>) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls: calls,
            program_invocations: prog,
        },
        replenishment: every_secs.map(|s| Replenishment {
            every_secs: s,
            amount: Quota {
                frames: 1,
                tool_calls: 1,
                program_invocations: 0,
            },
        }),
    }
}

#[test]
fn charge_tracks_spend_and_refuses_on_budget_exhaustion() {
    let key = [11_u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "world-a", "worker", class(2, 2, 1, None), 100);
    let step = Quota {
        frames: 1,
        tool_calls: 1,
        program_invocations: 0,
    };
    assert!(ledger.can_admit(100, step));
    assert!(ledger.charge(100, step).is_ok());
    assert!(ledger.charge(101, step).is_ok());
    assert!(!ledger.can_admit(102, step));
    let err = ledger.charge(102, step).unwrap_err();
    assert!(!err.axis.is_empty());
    assert_eq!(err.replenishes_at, None);
    assert_eq!(ledger.spend_at(102).tool_calls, 2);
}

#[test]
fn reopen_preserves_existing_spend_while_updating_role_and_budget() {
    let key = [12_u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "world-b", "junior", class(5, 5, 1, None), 200);
    let step = Quota {
        frames: 1,
        tool_calls: 2,
        program_invocations: 0,
    };
    ledger.charge(200, step).unwrap();
    ledger.reopen("senior", class(10, 10, 2, Some(60)), 210);
    assert_eq!(ledger.role(), "senior");
    assert_eq!(ledger.budget().tool_calls, 10);
    assert_eq!(ledger.spend(210).tool_calls, 2);
}

#[test]
fn store_enforces_single_checkout_and_rejects_stale_generation_close() {
    let key = [13_u8; 32];
    let mut store = QuotaLedgerStore::new();
    let stale = store
        .open(key, "world-c", "worker", class(5, 5, 1, None), 300)
        .unwrap();
    assert!(store.is_checked_out(&key, "world-c"));
    assert!(
        store
            .open(key, "world-c", "worker", class(5, 5, 1, None), 301)
            .is_err()
    );

    let released = store.release(&key, "world-c");
    assert!(released.is_some());
    assert!(!store.is_checked_out(&key, "world-c"));

    let fresh = store
        .open(key, "world-c", "worker", class(5, 5, 1, None), 302)
        .unwrap();
    assert!(!store.close(stale));
    assert!(store.is_checked_out(&key, "world-c"));
    assert!(store.close(fresh));
    assert!(!store.is_checked_out(&key, "world-c"));
}
