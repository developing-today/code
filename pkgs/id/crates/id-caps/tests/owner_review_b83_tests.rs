#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::account_quota::Quota;
use id_caps::owner_review::{
    AgentReview, DEFAULT_REVIEW_TTL_SECS, ReviewLine, ReviewVerdict, short_key,
};

#[test]
fn short_key_encodes_first_four_bytes_lowercase_hex() {
    let mut key = [0u8; 32];
    key[0] = 0xde;
    key[1] = 0xad;
    key[2] = 0xbe;
    key[3] = 0xef;
    assert_eq!(short_key(&key), "deadbeef");
    assert_eq!(DEFAULT_REVIEW_TTL_SECS, 86_400);
}

#[test]
fn agent_review_render_includes_role_owner_and_verdicts() {
    let mut refusals_by_code = BTreeMap::new();
    refusals_by_code.insert("refused:ceiling".to_owned(), 1);
    let review = AgentReview {
        agent_key: [0x11; 32],
        owner: "alice".to_owned(),
        role: "helper".to_owned(),
        capability_ref: "cap-ref-1".to_owned(),
        actions: 3,
        executed: 1,
        owner_approved: 1,
        refusals: 1,
        refusals_by_code,
        charged: Quota::default(),
        parked: false,
        parked_axis: None,
        recent: vec![
            ReviewLine {
                seq: 1,
                tool: "board.read".to_owned(),
                object: Some("tasks".to_owned()),
                verdict: ReviewVerdict::Executed,
            },
            ReviewLine {
                seq: 2,
                tool: "board.move".to_owned(),
                object: Some("item-1".to_owned()),
                verdict: ReviewVerdict::OwnerApproved {
                    request_id: 42,
                    approver: "alice".to_owned(),
                },
            },
            ReviewLine {
                seq: 3,
                tool: "net.fetch".to_owned(),
                object: None,
                verdict: ReviewVerdict::Refused {
                    code: "refused:ceiling".to_owned(),
                    detail: "outside ceiling".to_owned(),
                },
            },
        ],
    };
    let rendered = review.render();
    assert!(rendered.contains("alice"));
    assert!(rendered.contains("helper"));
    assert!(rendered.contains("11111111"));
}

#[test]
fn review_verdict_serde_roundtrip() {
    let verdict = ReviewVerdict::Refused {
        code: "refused:quota".to_owned(),
        detail: "budget exhausted".to_owned(),
    };
    let json = serde_json::to_string(&verdict).expect("serialize verdict");
    let back: ReviewVerdict = serde_json::from_str(&json).expect("deserialize verdict");
    assert_eq!(back, verdict);
}
