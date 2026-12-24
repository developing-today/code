#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::sync_method::{
    Answer, CROSSOVER_PER_THOUSAND, Estimate, LogAndRange, LogSyncOnly, Request, SyncMethod,
    SyncSupport, choose,
};
use p2panda_core::Hash;

#[test]
fn sync_method_choose_respects_crossover_and_first_sync() {
    assert_eq!(CROSSOVER_PER_THOUSAND, 35);

    let small_diff = Estimate {
        chains: 1_000,
        difference: 5,
        last_completed_sync_ms: Some(1_000),
    };
    let large_diff = Estimate {
        chains: 1_000,
        difference: 500,
        last_completed_sync_ms: Some(1_000),
    };
    assert_ne!(choose(&small_diff), choose(&large_diff));
    assert!(LogAndRange.supports(SyncMethod::Range));
    assert!(!LogSyncOnly.supports(SyncMethod::Range));
    assert!(LogSyncOnly.supports(SyncMethod::Log));
}

#[test]
fn sync_method_request_and_answer_json_round_trip() {
    let req = Request {
        topic: Hash::digest(b"world-topic"),
        method: SyncMethod::Range,
    };
    let req_json = serde_json::to_string(&req).expect("serialize request");
    let req_dec: Request = serde_json::from_str(&req_json).expect("deserialize request");
    assert_eq!(req_dec, req);

    for ans in [
        Answer::Agree(SyncMethod::Log),
        Answer::Agree(SyncMethod::Range),
        Answer::Refuse,
    ] {
        let json = serde_json::to_string(&ans).expect("serialize answer");
        let dec: Answer = serde_json::from_str(&json).expect("deserialize answer");
        assert_eq!(dec, ans);
    }
}
