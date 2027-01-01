//! Property-based tests for `fuel_budget` and `http_request` invariants.
//!
//! Run `095740z` (`Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::http_request::{
    HttpMethod, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, filter_response_headers,
    validate_http_request,
};
use proptest::prelude::*;
use serde_json::json;

fn make_grant(id: &str, parent: Option<&str>, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: parent.map(str::to_owned),
        payer: "payer-095740z".to_owned(),
        executor: Some("exec-a".to_owned()),
        effect_classes: BTreeSet::from(["net.out".to_owned()]),
        expires_at_ms,
        revoked: false,
    }
}

fn make_quote(
    quote_id: &str,
    max_guest: u64,
    max_host: u64,
    trap_guest: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "app-095740z".to_owned(),
        executor: "exec-a".to_owned(),
        payer: "payer-095740z".to_owned(),
        effect_classes: BTreeSet::from(["net.out".to_owned()]),
        max_guest_units: max_guest,
        max_host_units: max_host,
        trap_guest_charge: trap_guest,
        schedule_version: 1,
        expires_at_ms,
    }
}

proptest! {
    #[test]
    fn fuel_ledger_conserves_balance_across_reserve_and_settle(
        initial in 1_000u64..100_000,
        max_guest in 1u64..400,
        max_host in 0u64..400,
        trap_frac in 0u64..=100,
        used_guest_frac in 0u64..=100,
        used_host_frac in 0u64..=100,
        outcome_idx in 0usize..3,
    ) {
        let now_ms = 1_800_000_000_000u64;
        let exp_ms = now_ms + 60_000;
        let trap_guest = (max_guest * trap_frac) / 100;
        let used_guest = (max_guest * used_guest_frac) / 100;
        let used_host = (max_host * used_host_frac) / 100;

        let mut ledger = FuelLedger::new();
        prop_assert!(ledger.issue(make_grant("g-root", None, exp_ms), initial).is_ok());

        let quote = make_quote("q-1", max_guest, max_host, trap_guest, exp_ms);
        prop_assert!(ledger.reserve("inv-1", "g-root", &quote, now_ms).is_ok());

        let bal_reserved = ledger.balance("g-root");
        prop_assert!(bal_reserved.is_some());
        if let Some(b) = bal_reserved {
            prop_assert_eq!(b.total(), u128::from(initial));
            prop_assert_eq!(b.reserved, max_guest + max_host);
        }

        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let measurement = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };

        let settled = ledger.settle("inv-1", &measurement);
        prop_assert!(settled.is_ok());
        if let Ok(receipt) = settled {
            prop_assert_eq!(
                receipt.debited_total() + u128::from(receipt.released),
                receipt.reserved_total()
            );
            match outcome {
                ExecutionOutcome::NotStarted => {
                    prop_assert_eq!(receipt.debited_total(), 0);
                    prop_assert_eq!(receipt.released, max_guest + max_host);
                }
                ExecutionOutcome::Trapped => {
                    prop_assert_eq!(receipt.debited_guest, trap_guest);
                }
                ExecutionOutcome::Succeeded => {
                    prop_assert_eq!(receipt.debited_guest, used_guest);
                    prop_assert_eq!(receipt.debited_host, used_host);
                }
            }
        }

        if let Some(b_after) = ledger.balance("g-root") {
            prop_assert_eq!(b_after.reserved, 0);
            prop_assert_eq!(b_after.total(), u128::from(initial));
        }
    }

    #[test]
    fn fuel_ledger_split_widening_and_revocation_refusals(
        initial in 500u64..10_000,
        child_share in 1u64..400,
        extra_ms in 1u64..60_000,
    ) {
        let now_ms = 1_800_000_000_000u64;
        let parent_exp = now_ms + 60_000;
        let mut ledger = FuelLedger::new();
        prop_assert!(ledger.issue(make_grant("g-parent", None, parent_exp), initial).is_ok());

        // Child with expiry later than parent is refused as Widening.
        let wide_child = make_grant("g-wide", Some("g-parent"), parent_exp + extra_ms);
        prop_assert_eq!(
            ledger.split(wide_child, child_share, now_ms),
            Err(BudgetRefusal::Widening)
        );

        // Valid child split conserves total units across parent + child.
        let ok_child = make_grant("g-child", Some("g-parent"), parent_exp);
        prop_assert!(ledger.split(ok_child, child_share, now_ms).is_ok());
        let p_total = ledger.balance("g-parent").map_or(0, |b| b.total());
        let c_total = ledger.balance("g-child").map_or(0, |b| b.total());
        prop_assert_eq!(p_total + c_total, u128::from(initial));

        // Revoking parent blocks reservations on child as well.
        prop_assert!(ledger.revoke("g-parent").is_ok());
        let quote = make_quote("q-rev", 10, 0, 5, parent_exp);
        prop_assert!(matches!(
            ledger.reserve("inv-rev", "g-child", &quote, now_ms),
            Err(BudgetRefusal::Revoked(_))
        ));
    }

    #[test]
    fn http_request_method_header_allowlist_and_response_filtering(
        path_slug in "[a-z0-9_-]{1,16}",
        safe_idx in 0usize..16,
        resp_idx in 0usize..32,
    ) {
        for m in [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ] {
            prop_assert_eq!(HttpMethod::parse(m.as_str()).ok(), Some(m));
            prop_assert_eq!(
                HttpMethod::parse(&m.as_str().to_ascii_lowercase()).ok(),
                Some(m)
            );
        }
        prop_assert!(HttpMethod::parse("TRACE").is_err());
        prop_assert!(!HttpMethod::Get.allows_body());

        let safe_req_hdr = SAFE_REQUEST_HEADERS[safe_idx % SAFE_REQUEST_HEADERS.len()];
        let url = format!("https://example.com/{path_slug}");
        let mut hdrs = BTreeMap::new();
        hdrs.insert(safe_req_hdr.to_ascii_uppercase(), "value-ok".to_owned());

        let valid_args = json!({
            "url": url,
            "method": "get",
            "headers": hdrs,
        });
        let parsed = validate_http_request(&valid_args);
        prop_assert!(parsed.is_ok());
        if let Ok(req) = parsed {
            prop_assert_eq!(req.method, HttpMethod::Get);
            prop_assert_eq!(req.host, "example.com");
            prop_assert!(req.headers.iter().any(|(k, v)| k == safe_req_hdr && v == "value-ok"));
        }

        // Unsafe request headers like authorization must be refused.
        let unsafe_args = json!({
            "url": format!("https://example.com/{path_slug}"),
            "method": "GET",
            "headers": { "Authorization": "Bearer secret" },
        });
        prop_assert!(validate_http_request(&unsafe_args).is_err());

        // Response header filter retains safe headers and drops unsafe ones like set-cookie.
        let safe_resp_hdr = SAFE_RESPONSE_HEADERS[resp_idx % SAFE_RESPONSE_HEADERS.len()];
        let filtered = filter_response_headers([
            (safe_resp_hdr, b"ok-val".as_slice()),
            ("Set-Cookie", b"sid=secret".as_slice()),
        ]);
        prop_assert_eq!(filtered.get(safe_resp_hdr).map(String::as_str), Some("ok-val"));
        prop_assert!(!filtered.contains_key("set-cookie"));
    }
}
