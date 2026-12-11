#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};

fn sample_class(frames: u64, tool_calls: u64, program_invocations: u64) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls,
            program_invocations,
        },
        replenishment: None,
    }
}

#[test]
fn ledger_open_charge_and_exhaustion() {
    let key = [11u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "world-1", "scout", sample_class(10, 5, 2), 100);
    assert_eq!(ledger.agent_key(), &key);
    assert_eq!(ledger.world(), "world-1");
    assert_eq!(ledger.role(), "scout");
    assert_eq!(ledger.spend(100), Quota::zero());

    let charge = Quota {
        frames: 6,
        tool_calls: 2,
        program_invocations: 1,
    };
    assert!(ledger.can_admit(105, charge));
    ledger.charge(105, charge).unwrap();
    assert_eq!(ledger.spend_at(105), charge);

    let too_much = Quota {
        frames: 5,
        tool_calls: 0,
        program_invocations: 0,
    };
    assert!(!ledger.can_admit(106, too_much));
    let err = ledger.charge(106, too_much).unwrap_err();
    assert_eq!(err.axis, "frames");
    assert_eq!(err.replenishes_at, None);
}

#[test]
fn reopen_preserves_existing_spend_while_updating_role_budget() {
    let key = [22u8; 32];
    let mut ledger = AgentQuotaLedger::open(key, "world-2", "scout", sample_class(10, 5, 2), 100);
    let charge = Quota {
        frames: 4,
        tool_calls: 1,
        program_invocations: 0,
    };
    ledger.charge(110, charge).unwrap();

    ledger.reopen("builder", sample_class(20, 10, 5), 120);
    assert_eq!(ledger.role(), "builder");
    assert_eq!(ledger.budget().frames, 20);
    assert_eq!(ledger.spend_at(120), charge);
}

#[test]
fn store_prevents_double_checkout_and_restores_on_close() {
    let key = [33u8; 32];
    let mut store = QuotaLedgerStore::new();
    let class = sample_class(10, 5, 2);

    let mut handle = store.open(key, "world-3", "scout", class, 100).unwrap();
    assert!(store.is_checked_out(&key, "world-3"));
    assert!(store.open(key, "world-3", "scout", class, 101).is_err());

    handle
        .charge(
            102,
            Quota {
                frames: 3,
                tool_calls: 1,
                program_invocations: 0,
            },
        )
        .unwrap();
    assert!(store.close(handle));
    assert!(!store.is_checked_out(&key, "world-3"));
    assert_eq!(
        store.spend_for_agent(&key, "world-3", 103).unwrap().frames,
        3
    );
}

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
