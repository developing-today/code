//! Contract tests for `atlas_core::c8_provenance`.

use atlas_core::c8_provenance::{
    C8_PROVENANCE_SCHEMA_VERSION, MENTION_CONFIDENCE, commit_id, issue_id, pull_request_id,
    queue_task_id, session_id,
};

#[test]
fn provenance_constants_and_canonical_ids() {
    assert_eq!(C8_PROVENANCE_SCHEMA_VERSION, 1);
    assert!((MENTION_CONFIDENCE - 0.6).abs() < f32::EPSILON);

    let cid = commit_id("developing-today/code", "abcdef123456");
    assert!(cid.contains("developing-today/code"));
    assert!(cid.contains("abcdef123456"));

    let prid = pull_request_id("developing-today/code", 42);
    assert!(prid.contains("42"));

    let iid = issue_id("developing-today/code", 10192);
    assert!(iid.contains("10192"));

    let qid = queue_task_id("task-99");
    assert!(qid.contains("task-99"));

    let sid = session_id("sess-7");
    assert!(sid.contains("sess-7"));
}
