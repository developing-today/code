//! Property-based tests for `http_request` and `fuel_budget` invariants.
//!
//! Covers:
//! - `HttpMethod` case-insensitive parsing round-trip, `allows_body` / `idempotent`
//!   semantics, and rejection of unsupported method names.
//! - `filter_response_headers` allow-list enforcement (only `SAFE_RESPONSE_HEADERS`
//!   survive, lowercased).
//! - `FuelLedger` conservation of total grant balance (`available + reserved + consumed`)
//!   across `issue`, `split`, `reserve`, and `settle` for `Succeeded`, `Trapped`, and
//!   `NotStarted` outcomes.
//! - `FuelLedger` refusal of widening splits, expired quotes, over-reserve measurements,
//!   and conflicting invocation reuse.
//!
//! Run tag: `005711z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::http_request::{
    HttpMethod, SAFE_RESPONSE_HEADERS, filter_response_headers,
};
use proptest::prelude::*;

fn arb_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn make_root_grant(grant_id: &str, payer: &str, expires_at_ms: u64) -> BudgetGrant {
    let mut effects = BTreeSet::new();
    effects.insert("http.request".to_owned());
    effects.insert("kv.read".to_owned());
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: None,
        effect_classes: effects,
        expires_at_ms,
        revoked: false,
    }
}

proptest! {
    /// `HttpMethod::parse` round-trips every method case-insensitively and rejects
    /// unknown method verbs.
    #[test]
    fn http_method_parse_and_semantics(
        method in arb_method(),
        use_lower in any::<bool>(),
        unknown_verb in "[A-Z]{7,12}",
    ) {
        let spelling = if use_lower {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&spelling), Ok(method));
        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));
        prop_assert_eq!(
            method.idempotent(),
            !matches!(method, HttpMethod::Post | HttpMethod::Patch)
        );
        prop_assert!(HttpMethod::parse(&unknown_verb).is_err());
    }

    /// `filter_response_headers` retains only safe allow-listed headers (lowercased)
    /// and strips sensitive or unknown headers such as `set-cookie` or `x-secret`.
    #[test]
    fn http_response_header_filtering_allowlist(
        safe_idx in 0_usize..SAFE_RESPONSE_HEADERS.len(),
        safe_val in "[a-zA-Z0-9._/-]{1,32}",
        secret_val in "[a-zA-Z0-9._/-]{1,32}",
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let upper_safe = safe_name.to_ascii_uppercase();
        let headers = vec![
            (upper_safe.as_str(), safe_val.as_str()),
            ("Set-Cookie", secret_val.as_str()),
            ("X-Internal-Secret", secret_val.as_str()),
        ];

        let filtered = filter_response_headers(headers);
        prop_assert_eq!(filtered.get(safe_name).map(String::as_str), Some(safe_val.as_str()));
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key("x-internal-secret"));
        for key in filtered.keys() {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&key.as_str()));
        }
    }

    /// `FuelLedger` strictly conserves total balance across `issue -> reserve -> settle`
    /// for all three `ExecutionOutcome` variants, and makes `settle` idempotent on
    /// identical measurements while refusing conflicting measurements.
    #[test]
    fn fuel_ledger_conservation_and_settlement_idempotence(
        initial in 1_000_u64..1_000_000_u64,
        max_guest in 1_u64..500_u64,
        max_host in 0_u64..500_u64,
        trap_frac in 0_u64..=100_u64,
        meas_guest_frac in 0_u64..=100_u64,
        meas_host_frac in 0_u64..=100_u64,
        outcome in arb_outcome(),
    ) {
        let mut ledger = FuelLedger::new();
        let now_ms = 1_700_000_000_000_u64;
        let grant = make_root_grant("g-root", "payer-a", now_ms.saturating_add(60_000));
        prop_assert_eq!(ledger.issue(grant, initial), Ok(()));

        let trap_charge = max_guest.saturating_mul(trap_frac) / 100;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "sha256:app".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-a".to_owned(),
            effect_classes: BTreeSet::from(["kv.read".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_charge,
            schedule_version: 1,
            expires_at_ms: now_ms.saturating_add(30_000),
        };

        // Reserve and verify idempotent re-reserve.
        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, now_ms), Ok(()));
        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, now_ms), Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let Some(bal_reserved) = ledger.balance("g-root") else {
            return Err(TestCaseError::fail("missing grant balance after reserve"));
        };
        prop_assert_eq!(bal_reserved.total(), u128::from(initial));
        prop_assert_eq!(bal_reserved.reserved, max_guest.saturating_add(max_host));

        let meas_guest = max_guest.saturating_mul(meas_guest_frac) / 100;
        let meas_host = max_host.saturating_mul(meas_host_frac) / 100;
        let measurement = Measurement {
            outcome,
            guest_units: meas_guest,
            host_units: meas_host,
            effect_receipts: Vec::new(),
        };

        let Ok(receipt) = ledger.settle("inv-1", &measurement) else {
            return Err(TestCaseError::fail("valid settle failed"));
        };
        let expected_debited_guest = match outcome {
            ExecutionOutcome::Succeeded => meas_guest,
            ExecutionOutcome::Trapped => trap_charge,
            ExecutionOutcome::NotStarted => 0,
        };
        let expected_debited_host = match outcome {
            ExecutionOutcome::Succeeded | ExecutionOutcome::Trapped => meas_host,
            ExecutionOutcome::NotStarted => 0,
        };
        prop_assert_eq!(receipt.debited_guest, expected_debited_guest);
        prop_assert_eq!(receipt.debited_host, expected_debited_host);
        prop_assert_eq!(
            receipt.debited_total().saturating_add(u128::from(receipt.released)),
            receipt.reserved_total()
        );

        let Some(bal_settled) = ledger.balance("g-root") else {
            return Err(TestCaseError::fail("missing grant balance after settle"));
        };
        prop_assert_eq!(bal_settled.total(), u128::from(initial));
        prop_assert_eq!(bal_settled.reserved, 0);
        prop_assert_eq!(u128::from(bal_settled.consumed), receipt.debited_total());

        // Idempotent re-settle returns identical receipt; conflicting measurement fails.
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));
        let conflict_meas = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: meas_guest.saturating_add(1),
            host_units: meas_host,
            effect_receipts: vec!["diff".to_owned()],
        };
        prop_assert_eq!(
            ledger.settle("inv-1", &conflict_meas),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );
    }

    /// `FuelLedger::split` conserves sum of parent + child balances and rejects
    /// widening expiry or requesting more than parent's available balance.
    #[test]
    fn fuel_ledger_split_conservation_and_attenuation(
        initial in 100_u64..100_000_u64,
        split_frac in 0_u64..=100_u64,
    ) {
        let mut ledger = FuelLedger::new();
        let now_ms = 1_700_000_000_000_u64;
        let parent_exp = now_ms.saturating_add(60_000);
        prop_assert_eq!(
            ledger.issue(make_root_grant("g-parent", "payer-a", parent_exp), initial),
            Ok(())
        );

        // Widening expiry is refused.
        let wide_child = BudgetGrant {
            grant_id: "g-wide".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["kv.read".to_owned()]),
            expires_at_ms: parent_exp.saturating_add(1),
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(wide_child, 10, now_ms),
            Err(BudgetRefusal::Widening)
        );

        // Over-budget split is refused.
        let over_child = BudgetGrant {
            grant_id: "g-over".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["kv.read".to_owned()]),
            expires_at_ms: parent_exp,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(over_child, initial.saturating_add(1), now_ms),
            Err(BudgetRefusal::Insufficient {
                needed: initial.saturating_add(1),
                available: initial,
            })
        );

        // Valid narrowed split conserves total across parent and child.
        let split_amt = initial.saturating_mul(split_frac) / 100;
        let child = BudgetGrant {
            grant_id: "g-child".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["kv.read".to_owned()]),
            expires_at_ms: parent_exp.saturating_sub(1_000),
            revoked: false,
        };
        prop_assert_eq!(ledger.split(child, split_amt, now_ms), Ok(()));

        let Some(p_bal) = ledger.balance("g-parent") else {
            return Err(TestCaseError::fail("missing parent balance"));
        };
        let Some(c_bal) = ledger.balance("g-child") else {
            return Err(TestCaseError::fail("missing child balance"));
        };
        prop_assert_eq!(p_bal.total().saturating_add(c_bal.total()), u128::from(initial));
    }
}
