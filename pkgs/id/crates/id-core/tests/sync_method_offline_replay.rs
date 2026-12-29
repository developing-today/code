#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_core::sync_method` (Refs #179).

use id_core::sync_method::{
    Answer, CROSSOVER_PER_THOUSAND, Estimate, LogAndRange, LogSyncOnly, Request, SyncMethod,
    SyncStats, SyncSupport, choose,
};
use p2panda_core::Hash;

struct CustomStats {
    chains: u64,
    difference: u64,
    last_sync_ms: Option<u64>,
}

impl SyncStats for CustomStats {
    fn chain_count(&self) -> u64 {
        self.chains
    }

    fn estimated_difference(&self) -> u64 {
        self.difference
    }

    fn last_completed_sync_ms(&self) -> Option<u64> {
        self.last_sync_ms
    }
}

#[test]
fn unbootstrapped_peer_always_forces_log_regardless_of_zero_difference_or_huge_chains() {
    for chains in [0_u64, 1, 10_000, u64::MAX] {
        let est = Estimate {
            chains,
            difference: 0,
            last_completed_sync_ms: None,
        };
        assert!(!est.is_bootstrapped());
        assert!(!est.exceeds_crossover());
        assert_eq!(choose(&est), SyncMethod::Log);
        assert_eq!(est.choose(), SyncMethod::Log);
    }

    // Epoch zero is still `Some(0)`, so it counts as bootstrapped and uses the crossover rule.
    let epoch_zero = Estimate {
        chains: 1000,
        difference: 35,
        last_completed_sync_ms: Some(0),
    };
    assert!(epoch_zero.is_bootstrapped());
    assert!(!epoch_zero.exceeds_crossover());
    assert_eq!(choose(&epoch_zero), SyncMethod::Range);
}

#[test]
fn crossover_integer_arithmetic_boundaries_resist_rounding_and_overflow() {
    assert_eq!(CROSSOVER_PER_THOUSAND, 35);

    // 28 * 35 = 980 < 1000 => D=0 is Range, D=1 exceeds crossover => Log.
    let c28_d0 = Estimate {
        chains: 28,
        difference: 0,
        last_completed_sync_ms: Some(1),
    };
    let c28_d1 = Estimate {
        chains: 28,
        difference: 1,
        last_completed_sync_ms: Some(1),
    };
    assert_eq!(choose(&c28_d0), SyncMethod::Range);
    assert_eq!(choose(&c28_d1), SyncMethod::Log);

    // 29 * 35 = 1015 >= 1000 => D=1 is still Range, D=2 exceeds crossover => Log.
    let c29_d1 = Estimate {
        chains: 29,
        difference: 1,
        last_completed_sync_ms: Some(1),
    };
    let c29_d2 = Estimate {
        chains: 29,
        difference: 2,
        last_completed_sync_ms: Some(1),
    };
    assert_eq!(choose(&c29_d1), SyncMethod::Range);
    assert_eq!(choose(&c29_d2), SyncMethod::Log);

    // Exact u64::MAX boundary without u64 overflow: u128 widening preserves exactness.
    let max_range_diff =
        u64::try_from((u128::from(u64::MAX) * CROSSOVER_PER_THOUSAND) / 1000).unwrap();
    let at_max_range = Estimate {
        chains: u64::MAX,
        difference: max_range_diff,
        last_completed_sync_ms: Some(1),
    };
    let above_max_range = Estimate {
        chains: u64::MAX,
        difference: max_range_diff + 1,
        last_completed_sync_ms: Some(1),
    };
    assert_eq!(choose(&at_max_range), SyncMethod::Range);
    assert_eq!(choose(&above_max_range), SyncMethod::Log);
}

#[test]
fn responder_answer_matches_request_rejects_silent_method_downgrade_and_refusal() {
    let topic = Hash::digest([0x5a_u8; 32]);
    let range_req = Request {
        topic,
        method: SyncMethod::Range,
    };
    let log_req = Request {
        topic,
        method: SyncMethod::Log,
    };

    assert!(Answer::Agree(SyncMethod::Range).matches_request(range_req));
    assert!(Answer::Agree(SyncMethod::Log).matches_request(log_req));

    // A responder attempting to silently substitute the opposite method must fail matching.
    assert!(!Answer::Agree(SyncMethod::Log).matches_request(range_req));
    assert!(!Answer::Agree(SyncMethod::Range).matches_request(log_req));

    // Refusal never matches any request and yields no agreed method.
    assert!(!Answer::Refuse.matches_request(range_req));
    assert!(!Answer::Refuse.matches_request(log_req));
    assert!(Answer::Refuse.is_refused());
    assert!(!Answer::Refuse.is_agreed());
    assert_eq!(Answer::Refuse.agreed_method(), None);
}

#[test]
fn request_json_rejects_unknown_fields_and_invalid_method_tags() {
    let req = Request {
        topic: Hash::digest([0x11_u8; 32]),
        method: SyncMethod::Range,
    };
    let json = serde_json::to_string(&req).unwrap();
    let parsed: Request = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, req);

    // Unknown field injection must fail closed due to #[serde(deny_unknown_fields)].
    let mut obj: serde_json::Value = serde_json::from_str(&json).unwrap();
    obj.as_object_mut().unwrap().insert(
        "fallback".to_owned(),
        serde_json::Value::String("Log".to_owned()),
    );
    assert!(serde_json::from_value::<Request>(obj).is_err());

    // Invalid method discriminant string must fail closed.
    let mut bad_method: serde_json::Value = serde_json::from_str(&json).unwrap();
    bad_method.as_object_mut().unwrap().insert(
        "method".to_owned(),
        serde_json::Value::String("FullSync".to_owned()),
    );
    assert!(serde_json::from_value::<Request>(bad_method).is_err());
}

#[test]
fn truncated_or_corrupted_postcard_handshake_frames_fail_closed() {
    let req = Request {
        topic: Hash::digest([0x42_u8; 32]),
        method: SyncMethod::Log,
    };
    let wire = postcard::to_allocvec(&req).unwrap();
    assert!(!wire.is_empty());

    // Every strict prefix of a serialized Request must fail to decode.
    for len in 0..wire.len() {
        assert!(postcard::from_bytes::<Request>(&wire[..len]).is_err());
    }

    // Invalid enum discriminants for Answer and SyncMethod must fail closed.
    for invalid in [&[0x02_u8][..], &[0xff_u8][..], &[][..]] {
        assert!(postcard::from_bytes::<Answer>(invalid).is_err());
        assert!(postcard::from_bytes::<SyncMethod>(invalid).is_err());
    }
}

#[test]
fn sync_support_trait_implementations_and_custom_stats_are_consistent() {
    let only_log = LogSyncOnly;
    let both = LogAndRange;

    assert!(only_log.supports(SyncMethod::Log));
    assert!(!only_log.supports(SyncMethod::Range));
    assert!(both.supports(SyncMethod::Log));
    assert!(both.supports(SyncMethod::Range));

    let custom_range = CustomStats {
        chains: 2000,
        difference: 70,
        last_sync_ms: Some(1_700_000_000_000),
    };
    let custom_log = CustomStats {
        chains: 2000,
        difference: 71,
        last_sync_ms: Some(1_700_000_000_000),
    };
    assert_eq!(choose(&custom_range), SyncMethod::Range);
    assert_eq!(choose(&custom_log), SyncMethod::Log);
    assert_eq!(SyncMethod::Log.as_str(), "log");
    assert_eq!(SyncMethod::Range.as_str(), "range");
}
