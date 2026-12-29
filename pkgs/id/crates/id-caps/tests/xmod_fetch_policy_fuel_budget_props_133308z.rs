//! Cross-module property-based tests for `fetch_policy` and `fuel_budget`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:33:08Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:33:08-06:00
//! - Randomization seed: Gemini|2026-12-27T13:33:08Z|2026-12-27T07:33:08-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use proptest::prelude::*;

fn make_rule(max_bytes: u64, ttl_ms: Option<u64>) -> FetchAllowRule {
    FetchAllowRule {
        host: "api.example.com".to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec!["/v1/".to_owned()],
        max_bytes,
        freshness_ttl_ms: ttl_ms,
    }
}

proptest! {
    #[test]
    fn fetch_policy_admit_redirect_strip_and_recording_replay(
        slug in "[a-z0-9]{1,12}",
        max_bytes in 16u64..=128u64,
        ttl_ms in 100u64..=5_000u64,
        body in prop::collection::vec(any::<u8>(), 0..=160),
        now_ms in 10_000u64..=100_000u64,
        age_ms in 0u64..=10_000u64,
    ) {
        let rule = make_rule(max_bytes, Some(ttl_ms));
        let policy = FetchPolicy::new(vec![rule.clone()]).unwrap();
        let url = format!("https://api.example.com/v1/{slug}");

        let admitted = policy.admit("GET", &url).unwrap();
        prop_assert_eq!(admitted.host.as_str(), "api.example.com");

        // Disallowed scheme or host is refused.
        let http_url = format!("http://api.example.com/v1/{slug}");
        prop_assert!(policy.admit("GET", &http_url).is_err());
        prop_assert!(policy.admit("GET", "https://other.example.com/v1/x").is_err());

        // RedirectChain rejects https -> http downgrade and caps hops at MAX_REDIRECT_HOPS.
        let mut chain = RedirectChain::start(&policy, "GET", &url).unwrap();
        prop_assert_eq!(chain.hops(), 0);
        prop_assert_eq!(
            chain.follow(&policy, &http_url),
            Err(FetchRefusal::Downgrade(http_url))
        );
        for hop in 1..=MAX_REDIRECT_HOPS {
            let next = format!("https://api.example.com/v1/{slug}/{hop}");
            prop_assert!(chain.follow(&policy, &next).is_ok());
            prop_assert_eq!(chain.hops(), hop);
        }
        prop_assert_eq!(
            chain.follow(&policy, "https://api.example.com/v1/overflow"),
            Err(FetchRefusal::TooManyRedirects)
        );

        // Credential headers are stripped case-insensitively while safe headers remain.
        let mut headers = vec![
            ("Authorization".to_owned(), "Bearer top-secret".to_owned()),
            ("Cookie".to_owned(), "sid=abc".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        let removed = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed.len(), 2);
        for name in &removed {
            prop_assert!(CREDENTIAL_HEADERS.contains(&name.as_str()));
        }
        prop_assert_eq!(headers.len(), 1);
        prop_assert_eq!(headers[0].0.as_str(), "Accept");

        // RecordingStore enforces max_bytes, deduplicates identical bodies, and respects TTL.
        let mut store = RecordingStore::new();
        let body_len = u64::try_from(body.len()).unwrap_or(u64::MAX);
        let size_ok = check_response_size(&rule, body_len).is_ok();
        let rec = store.record(&rule, "GET", &url, 200, &body, now_ms);
        prop_assert_eq!(rec.is_ok(), size_ok);
        if rec.is_ok() {
            // Recording the same body under another URL stores only one content-addressed body.
            let url2 = format!("https://api.example.com/v1/{slug}-dup");
            prop_assert!(store.record(&rule, "GET", &url2, 200, &body, now_ms).is_ok());
            prop_assert_eq!(store.body_count(), 1);

            let replay_at = now_ms.saturating_add(age_ms);
            let replayed = store.replay(&rule, "GET", &url, replay_at);
            prop_assert_eq!(replayed.is_some(), age_ms <= ttl_ms);
            if let Some((_, bytes)) = replayed {
                prop_assert_eq!(bytes, body.as_slice());
            }
        }
    }

    #[test]
    fn host_network_addresses_are_blocked(
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
    ) {
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(127, a, b, c))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(10, a, b, c))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(192, 168, b, c))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    }

    #[test]
    fn fuel_ledger_conserves_units_across_split_reserve_and_settle(
        root_amount in 1_000u64..=100_000u64,
        split_frac in 1u64..=100u64,
        max_guest in 10u64..=400u64,
        max_host in 10u64..=400u64,
        trap_frac in 0u64..=100u64,
        outcome_idx in 0u8..3u8,
        guest_used_frac in 0u64..=100u64,
        host_used_frac in 0u64..=100u64,
    ) {
        let now_ms = 1_700_000_000_000u64;
        let expires_at_ms = now_ms + 60_000;
        let split_amount = (root_amount * split_frac / 100).max(max_guest + max_host).min(root_amount);

        let mut ledger = FuelLedger::new();
        let effects = BTreeSet::from(["http.fetch".to_owned(), "kv.read".to_owned()]);
        let root = BudgetGrant {
            grant_id: "root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: None,
            effect_classes: effects,
            expires_at_ms,
            revoked: false,
        };
        ledger.issue(root, root_amount).unwrap();
        prop_assert_eq!(ledger.grant_count(), 1);

        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "acct-1".to_owned(),
            executor: Some("exec-a".to_owned()),
            effect_classes: BTreeSet::from(["http.fetch".to_owned()]),
            expires_at_ms: expires_at_ms - 1_000,
            revoked: false,
        };
        ledger.split(child, split_amount, now_ms).unwrap();

        let root_bal = ledger.balance("root").unwrap();
        let child_bal = ledger.balance("child").unwrap();
        prop_assert_eq!(root_bal.total() + child_bal.total(), u128::from(root_amount));

        let trap_guest_charge = max_guest * trap_frac / 100;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "deadbeef".to_owned(),
            executor: "exec-a".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: BTreeSet::from(["http.fetch".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge,
            schedule_version: 1,
            expires_at_ms: expires_at_ms - 2_000,
        };

        ledger.reserve("inv-1", "child", &quote, now_ms).unwrap();
        // Idempotent repeat reserve succeeds.
        prop_assert_eq!(ledger.reserve("inv-1", "child", &quote, now_ms), Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let measurement = Measurement {
            outcome,
            guest_units: max_guest * guest_used_frac / 100,
            host_units: max_host * host_used_frac / 100,
            effect_receipts: vec!["rcpt-1".to_owned()],
        };
        let receipt = ledger.settle("inv-1", &measurement).unwrap();
        // Exact conservation: debited + released == reserved.
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.settled_count(), 1);
        prop_assert_eq!(ledger.receipt("inv-1"), Some(&receipt));
        // Idempotent repeat settle returns identical receipt.
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));

        // Child + root total remains conserved.
        let post_root = ledger.balance("root").unwrap();
        let post_child = ledger.balance("child").unwrap();
        prop_assert_eq!(post_child.reserved, 0);
        prop_assert_eq!(post_root.total() + post_child.total(), u128::from(root_amount));

        // Revoking root prevents new reserves on child too.
        ledger.revoke("root").unwrap();
        prop_assert_eq!(
            ledger.reserve("inv-2", "child", &quote, now_ms),
            Err(BudgetRefusal::Revoked("root".to_owned()))
        );
    }
}
