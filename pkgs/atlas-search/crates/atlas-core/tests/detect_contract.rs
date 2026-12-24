//! Contract tests for `atlas_core::detect`.

use atlas_core::detect::{
    DETECTION_LEDGER_SCHEMA, DetectionLedger, Mechanism, PathVerdict, Verdict, VerdictCounts,
};

#[test]
fn mechanism_and_verdict_representations() {
    assert_eq!(DETECTION_LEDGER_SCHEMA, "atlas-detection-ledger/v1");

    assert_eq!(Mechanism::GitTreeDiff.as_str(), "git_tree_diff");
    assert_eq!(
        Mechanism::PlainTreeHashWalk.as_str(),
        "plain_tree_hash_walk"
    );
    assert_eq!(Mechanism::RowWatermark.as_str(), "row_watermark");

    for v in [
        Verdict::Unchanged,
        Verdict::Changed,
        Verdict::New,
        Verdict::Gone,
    ] {
        let json = serde_json::to_string(&v).expect("serialize verdict");
        let decoded: Verdict = serde_json::from_str(&json).expect("deserialize verdict");
        assert_eq!(decoded, v);
    }
}

#[test]
fn path_verdict_and_ledger_defaults() {
    let pv = PathVerdict {
        path: "README.md".to_string(),
        previous_path: None,
        verdict: Verdict::New,
        blob: Some("abc".to_string()),
        previous_blob: None,
    };
    let json = serde_json::to_string(&pv).expect("serialize");
    let decoded: PathVerdict = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, pv);

    let counts = VerdictCounts::default();
    assert_eq!(
        counts.unchanged + counts.changed + counts.new + counts.gone,
        0
    );

    let ledger = DetectionLedger::new();
    assert!(ledger.source("repo-a").is_none());
    assert!(ledger.landed_commit("repo-a").is_none());
}
