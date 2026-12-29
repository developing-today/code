//! Cross-module property-based tests for `abuse_terms`, `agent_quota_ledger`,
//! and `fuel_budget` (run `20261224-120505z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;

fn make_grant(
    grant_id: &str,
    parent: Option<&str>,
    payer: &str,
    executor: Option<&str>,
    effects: &[&str],
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: parent.map(str::to_owned),
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effects.iter().map(|s| (*s).to_owned()).collect(),
        expires_at_ms,
        revoked: false,
    }
}

fn make_quote(
    quote_id: &str,
    payer: &str,
    executor: &str,
    effects: &[&str],
    max_guest: u64,
    max_host: u64,
    trap_guest: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "blake3:app-120505z".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: effects.iter().map(|s| (*s).to_owned()).collect(),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_guest,
        schedule_version: 1,
        expires_at_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RateTerms::validate` accepts iff burst/window are within bounds and
    /// `burst >= window_secs`, and `AbuseTerms::chat_policy` mirrors `bucket_limits`.
    #[test]
    fn prop_abuse_terms_validation_and_policy_symmetry(
        burst in 0u32..=(MAX_BURST + 50),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 50),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        let expected_ok = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;

        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        let abuse = AbuseTerms { chat: terms };
        prop_assert_eq!(abuse.validate().is_ok(), expected_ok);

        if expected_ok {
            let limits = terms.bucket_limits();
            prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
            prop_assert_eq!(limits.frame_burst, u64::from(burst));
            prop_assert_eq!(limits.bytes_per_sec, 0);
            prop_assert_eq!(limits.byte_burst, 0);

            let policy = abuse.chat_policy();
            prop_assert_eq!(policy.authorized, limits);
            prop_assert_eq!(policy.pre_authorization, limits);
            prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
        }
    }

    /// `QuotaLedgerStore` enforces exclusive checkout, preserves spend across
    /// leave/rejoin (`close` + `open`), and ignores stale handles after `release`.
    #[test]
    fn prop_agent_quota_ledger_exclusive_checkout_and_stale_close(
        key_byte in any::<u8>(),
        budget_calls in 2u64..100,
        charge_calls in 1u64..50,
        now in 1_000u64..100_000,
    ) {
        let agent_key = [key_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 1_000,
                tool_calls: budget_calls,
                program_invocations: 100,
            },
            replenishment: None,
        };
        let mut store = QuotaLedgerStore::new();
        let mut handle = match store.open(agent_key, "world-a", "worker", class, now) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("first open failed: {err:?}"))),
        };
        prop_assert!(store.is_checked_out(&agent_key, "world-a"));

        // Second concurrent open must be refused.
        let second = store.open(agent_key, "world-a", "worker", class, now);
        prop_assert!(second.is_err());

        let charge = Quota {
            frames: 0,
            tool_calls: charge_calls,
            program_invocations: 0,
        };
        let can_admit = handle.can_admit(now, charge);
        let charge_res = handle.charge(now, charge);
        prop_assert_eq!(can_admit, charge_res.is_ok());

        let expected_spend = if can_admit { charge_calls } else { 0 };
        prop_assert!(store.close(handle));
        prop_assert!(!store.is_checked_out(&agent_key, "world-a"));

        // Reopen preserves banked spend.
        let stale_handle = match store.open(agent_key, "world-a", "worker", class, now + 10) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("reopen failed: {err:?}"))),
        };
        prop_assert_eq!(stale_handle.spend_at(now + 10).tool_calls, expected_spend);

        // Release and re-open increments generation; closing the stale handle is ignored.
        prop_assert!(store.release(&agent_key, "world-a").is_some());
        let fresh_handle = match store.open(agent_key, "world-a", "worker", class, now + 20) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("post-release open failed: {err:?}"))),
        };
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&agent_key, "world-a"));
        prop_assert!(store.close(fresh_handle));

        // Standalone ledger open starts at zero spend.
        let standalone = AgentQuotaLedger::open(agent_key, "world-b", "worker", class, now);
        prop_assert_eq!(standalone.spend_at(now), Quota::zero());
    }

    /// `FuelLedger` conserves total units across issue -> split -> reserve -> settle
    /// and enforces narrowing on split and idempotency/conflict on reserve.
    #[test]
    fn prop_fuel_budget_conservation_narrowing_and_settlement(
        root_amount in 200u64..10_000,
        split_amount in 50u64..150,
        max_guest in 10u64..25,
        max_host in 10u64..25,
        used_guest_frac in 0u64..=10,
        used_host_frac in 0u64..=10,
        outcome_idx in 0u8..3,
    ) {
        let now_ms = 10_000u64;
        let mut ledger = FuelLedger::new();
        let root = make_grant("g-root", None, "payer-1", None, &["net", "store"], now_ms + 5_000);
        prop_assert!(ledger.issue(root, root_amount).is_ok());

        // Widening expiry on child split is refused without modifying parent balance.
        let bad_child = make_grant(
            "g-bad",
            Some("g-root"),
            "payer-1",
            Some("exec-1"),
            &["net"],
            now_ms + 9_999,
        );
        prop_assert_eq!(
            ledger.split(bad_child, split_amount, now_ms),
            Err(BudgetRefusal::Widening)
        );

        // Valid narrower split debits parent and credits child.
        let child = make_grant(
            "g-child",
            Some("g-root"),
            "payer-1",
            Some("exec-1"),
            &["net"],
            now_ms + 4_000,
        );
        prop_assert!(ledger.split(child, split_amount, now_ms).is_ok());
        let parent_bal = match ledger.balance("g-root") {
            Some(b) => b,
            None => return Err(TestCaseError::fail("missing root grant balance")),
        };
        let child_bal = match ledger.balance("g-child") {
            Some(b) => b,
            None => return Err(TestCaseError::fail("missing child grant balance")),
        };
        prop_assert_eq!(parent_bal.total() + child_bal.total(), u128::from(root_amount));

        let trap_charge = max_guest / 2;
        let quote = make_quote(
            "q-1",
            "payer-1",
            "exec-1",
            &["net"],
            max_guest,
            max_host,
            trap_charge,
            now_ms + 3_000,
        );
        prop_assert!(ledger.reserve("inv-1", "g-child", &quote, now_ms).is_ok());
        // Exact replay is idempotent.
        prop_assert!(ledger.reserve("inv-1", "g-child", &quote, now_ms).is_ok());
        // Conflicting reuse of invocation ID is refused.
        let mut other_quote = quote.clone();
        other_quote.quote_id = "q-2".to_owned();
        prop_assert_eq!(
            ledger.reserve("inv-1", "g-child", &other_quote, now_ms),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );

        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let measured_guest = (max_guest * used_guest_frac) / 10;
        let measured_host = (max_host * used_host_frac) / 10;
        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec!["rcpt-1".to_owned()],
        };
        let receipt = match ledger.settle("inv-1", &measurement) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("settle failed: {err}"))),
        };
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );
        match outcome {
            ExecutionOutcome::Succeeded => {
                prop_assert_eq!(receipt.debited_guest, measured_guest);
                prop_assert_eq!(receipt.debited_host, measured_host);
            }
            ExecutionOutcome::Trapped => {
                prop_assert_eq!(receipt.debited_guest, trap_charge);
                prop_assert_eq!(receipt.debited_host, measured_host);
            }
            ExecutionOutcome::NotStarted => {
                prop_assert_eq!(receipt.debited_guest, 0);
                prop_assert_eq!(receipt.debited_host, 0);
            }
        }
        let settled_child = match ledger.balance("g-child") {
            Some(b) => b,
            None => return Err(TestCaseError::fail("missing child balance after settle")),
        };
        prop_assert_eq!(settled_child.reserved, 0);
        prop_assert_eq!(settled_child.total(), u128::from(split_amount));
        prop_assert_eq!(BTreeSet::from(["net"]).len(), 1);
    }
}
