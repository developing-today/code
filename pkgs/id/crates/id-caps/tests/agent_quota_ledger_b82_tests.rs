#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore, spend_by_role};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

fn class_with(frames: u64, tool_calls: u64, every_secs: Option<u64>) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls,
            program_invocations: 5,
        },
        replenishment: every_secs.map(|secs| Replenishment {
            every_secs: secs,
            amount: Quota {
                frames: 2,
                tool_calls: 2,
                program_invocations: 1,
            },
        }),
    }
}

#[test]
fn ledger_charges_refuses_exhaustion_and_replenishes() {
    let key = [3u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "w1", "worker", class_with(4, 4, Some(60)), 100);
    assert_eq!(ledger.agent_key(), &key);
    assert_eq!(ledger.world(), "w1");
    assert_eq!(ledger.role(), "worker");

    let one = Quota {
        frames: 2,
        tool_calls: 2,
        program_invocations: 0,
    };
    assert!(ledger.can_admit(100, one));
    ledger.charge(100, one).unwrap();
    ledger.charge(100, one).unwrap();
    assert!(!ledger.can_admit(100, one));
    assert!(ledger.charge(100, one).is_err());

    assert!(ledger.can_admit(160, one));
    assert_eq!(ledger.spend_at(160).frames, 2);
}

#[test]
fn reopen_updates_budget_without_erasing_spend() {
    let mut ledger = AgentQuotaLedger::open([4u8; 32], "w1", "scout", class_with(10, 10, None), 10);
    ledger
        .charge(
            10,
            Quota {
                frames: 3,
                tool_calls: 1,
                program_invocations: 0,
            },
        )
        .unwrap();
    ledger.reopen("archivist", class_with(20, 20, None), 20);
    assert_eq!(ledger.role(), "archivist");
    assert_eq!(ledger.budget().frames, 20);
    assert_eq!(ledger.spend(20).frames, 3);
}

#[test]
fn store_checkout_close_and_spend_by_role() {
    let mut store = QuotaLedgerStore::new();
    let k1 = [1u8; 32];
    let mut l1 = store.open(k1, "w1", "editor", class_with(10, 10, None), 0).unwrap();
    assert!(store.is_checked_out(&k1, "w1"));
    l1.charge(
        0,
        Quota {
            frames: 2,
            tool_calls: 3,
            program_invocations: 0,
        },
    )
    .unwrap();
    let totals = spend_by_role(std::slice::from_mut(&mut l1), 0);
    assert_eq!(totals.get("editor").unwrap().tool_calls, 3);
    assert!(store.close(l1));
    assert!(!store.is_checked_out(&k1, "w1"));
    assert_eq!(store.spend_for_agent(&k1, "w1", 0).unwrap().frames, 2);
}
