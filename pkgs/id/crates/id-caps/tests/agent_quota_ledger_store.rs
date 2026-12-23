#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

fn quota_class() -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames: 10,
            tool_calls: 5,
            program_invocations: 2,
        },
        replenishment: Some(Replenishment {
            every_secs: 60,
            amount: Quota {
                frames: 5,
                tool_calls: 2,
                program_invocations: 1,
            },
        }),
    }
}

#[test]
fn ledger_charge_exhaustion_and_replenishment() {
    let key = [1_u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "world-1", "scout", quota_class(), 1_000);
    assert_eq!(ledger.agent_key(), &key);
    assert_eq!(ledger.world(), "world-1");
    assert_eq!(ledger.role(), "scout");

    let step = Quota {
        frames: 4,
        tool_calls: 3,
        program_invocations: 1,
    };
    assert!(ledger.can_admit(1_000, step));
    ledger.charge(1_000, step).unwrap();
    assert_eq!(ledger.spend_at(1_000), step);

    let over = Quota {
        frames: 0,
        tool_calls: 3,
        program_invocations: 0,
    };
    let ex = ledger.charge(1_010, over).unwrap_err();
    assert_eq!(ex.axis, "tool_calls");
    assert!(ex.replenishes_at.is_some());

    // After replenishment window, spend decreases so charge succeeds.
    assert!(ledger.can_admit(1_065, over));
}

#[test]
fn store_enforces_single_checkout_and_persists_spend_on_close() {
    let mut store = QuotaLedgerStore::new();
    let key = [2_u8; 32];
    let mut handle = store
        .open(key, "world-1", "scout", quota_class(), 100)
        .unwrap();
    assert!(store.is_checked_out(&key, "world-1"));
    assert!(
        store
            .open(key, "world-1", "scout", quota_class(), 100)
            .is_err()
    );

    let charge = Quota {
        frames: 2,
        tool_calls: 1,
        program_invocations: 0,
    };
    handle.charge(100, charge).unwrap();
    assert!(store.close(handle));
    assert!(!store.is_checked_out(&key, "world-1"));
    assert_eq!(store.spend_for_agent(&key, "world-1", 100), Some(charge));

    let by_role = store.spend_by_role(100);
    assert_eq!(by_role.get("scout"), Some(&charge));
}
