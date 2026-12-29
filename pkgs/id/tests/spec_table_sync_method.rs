#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test table for `id::sync_method` (Refs #20793, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::sync_method::{
    Answer, CROSSOVER_PER_THOUSAND, Estimate, LogAndRange, LogSyncOnly, Request, SyncMethod,
    SyncStats, SyncSupport, choose,
};
use p2panda_core::Hash;

struct CustomStats {
    chains: u64,
    diff: u64,
    last_ms: Option<u64>,
}

impl SyncStats for CustomStats {
    fn chain_count(&self) -> u64 {
        self.chains
    }

    fn estimated_difference(&self) -> u64 {
        self.diff
    }

    fn last_completed_sync_ms(&self) -> Option<u64> {
        self.last_ms
    }
}

#[test]
fn sync_method_crossover_decision_table() {
    assert_eq!(CROSSOVER_PER_THOUSAND, 35);

    let cases: &[(&str, u64, u64, Option<u64>, bool, bool, SyncMethod)] = &[
        (
            "unbootstrapped_zero",
            0,
            0,
            None,
            false,
            false,
            SyncMethod::Log,
        ),
        (
            "unbootstrapped_below",
            1_000,
            0,
            None,
            false,
            false,
            SyncMethod::Log,
        ),
        (
            "unbootstrapped_at_edge",
            1_000,
            35,
            None,
            false,
            false,
            SyncMethod::Log,
        ),
        (
            "unbootstrapped_above",
            1_000,
            36,
            None,
            false,
            true,
            SyncMethod::Log,
        ),
        (
            "empty_chains_zero_diff",
            0,
            0,
            Some(0),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "empty_chains_one_diff",
            0,
            1,
            Some(0),
            true,
            true,
            SyncMethod::Log,
        ),
        (
            "small_below_3_5_pct",
            100,
            3,
            Some(1),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "small_above_3_5_pct",
            100,
            4,
            Some(1),
            true,
            true,
            SyncMethod::Log,
        ),
        (
            "exact_1000_below",
            1_000,
            34,
            Some(42),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "exact_1000_at_crossover",
            1_000,
            35,
            Some(42),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "exact_1000_above_crossover",
            1_000,
            36,
            Some(42),
            true,
            true,
            SyncMethod::Log,
        ),
        (
            "exact_2000_at_crossover",
            2_000,
            70,
            Some(99),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "exact_2000_above_crossover",
            2_000,
            71,
            Some(99),
            true,
            true,
            SyncMethod::Log,
        ),
        (
            "u64_max_zero_diff",
            u64::MAX,
            0,
            Some(u64::MAX),
            true,
            false,
            SyncMethod::Range,
        ),
        (
            "u64_max_equal_diff",
            u64::MAX,
            u64::MAX,
            Some(1),
            true,
            true,
            SyncMethod::Log,
        ),
    ];

    for &(label, chains, difference, last_completed_sync_ms, bootstrapped, exceeds, expected) in
        cases
    {
        let est = Estimate {
            chains,
            difference,
            last_completed_sync_ms,
        };
        assert_eq!(
            est.is_bootstrapped(),
            bootstrapped,
            "{label}: is_bootstrapped"
        );
        assert_eq!(
            est.exceeds_crossover(),
            exceeds,
            "{label}: exceeds_crossover"
        );
        assert_eq!(est.choose(), expected, "{label}: Estimate::choose");
        assert_eq!(choose(&est), expected, "{label}: choose(&Estimate)");

        let custom = CustomStats {
            chains,
            diff: difference,
            last_ms: last_completed_sync_ms,
        };
        assert_eq!(choose(&custom), expected, "{label}: choose(&CustomStats)");
    }
}

#[test]
fn sync_method_classification_and_support_table() {
    let method_cases: &[(SyncMethod, &str, bool, bool, bool, bool)] = &[
        (SyncMethod::Log, "log", true, false, true, true),
        (SyncMethod::Range, "range", false, true, false, true),
    ];

    for &(method, name, is_log, is_range, log_only_ok, both_ok) in method_cases {
        assert_eq!(method.as_str(), name);
        assert_eq!(method.is_log(), is_log);
        assert_eq!(method.is_range(), is_range);
        assert_eq!(LogSyncOnly.supports(method), log_only_ok);
        assert_eq!(LogAndRange.supports(method), both_ok);
    }
}

#[test]
fn sync_method_answer_matching_and_wire_table() {
    let req_log = Request {
        topic: Hash::digest([1_u8; 4]),
        method: SyncMethod::Log,
    };
    let req_range = Request {
        topic: Hash::digest([2_u8; 4]),
        method: SyncMethod::Range,
    };

    let answer_cases: &[(Answer, bool, bool, Option<SyncMethod>, bool, bool)] = &[
        (
            Answer::Agree(SyncMethod::Log),
            true,
            false,
            Some(SyncMethod::Log),
            true,
            false,
        ),
        (
            Answer::Agree(SyncMethod::Range),
            true,
            false,
            Some(SyncMethod::Range),
            false,
            true,
        ),
        (Answer::Refuse, false, true, None, false, false),
    ];

    for &(answer, agreed, refused, method, matches_log, matches_range) in answer_cases {
        assert_eq!(answer.is_agreed(), agreed);
        assert_eq!(answer.is_refused(), refused);
        assert_eq!(answer.agreed_method(), method);
        assert_eq!(answer.matches_request(req_log), matches_log);
        assert_eq!(answer.matches_request(req_range), matches_range);

        let encoded = postcard::to_allocvec(&answer).expect("encode Answer");
        let decoded: Answer = postcard::from_bytes(&encoded).expect("decode Answer");
        assert_eq!(decoded, answer);
    }

    for req in [req_log, req_range] {
        let encoded = postcard::to_allocvec(&req).expect("encode Request");
        let decoded: Request = postcard::from_bytes(&encoded).expect("decode Request");
        assert_eq!(decoded, req);

        let mut json_val = serde_json::to_value(req).expect("serialize Request to JSON");
        assert_eq!(
            serde_json::from_value::<Request>(json_val.clone()).expect("roundtrip Request JSON"),
            req
        );
        json_val
            .as_object_mut()
            .expect("Request JSON object")
            .insert("unknown_field".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<Request>(json_val).is_err());
    }
}
