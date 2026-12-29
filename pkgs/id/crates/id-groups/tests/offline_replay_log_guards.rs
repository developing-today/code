//! Defensive offline-replay verification guards for `id_groups::groups::log`.
//!
//! Covers append-only JSONL persistence, causal `after` head linkage, torn final
//! line recovery (crash mid-append truncation), fatal rejection of corrupted
//! newline-terminated entries, and deterministic fold replay after reopen.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Body, Create, Key, Outcome, Policy, Template};
use tempfile::TempDir;

const OWNER: Key = [0x11; 32];

fn create_body() -> Body {
    Body::Create(Create {
        template: Template::Custom,
        policy: Policy::default(),
        members: Vec::new(),
        admins_on_create: false,
    })
}

#[test]
fn missing_log_opens_empty_and_persists_causal_head_chain() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    assert!(log.events().is_empty());

    let first = log.record(OWNER, None, create_body()).unwrap();
    assert!(matches!(first.outcome, Outcome::Applied));

    let second = log.record(OWNER, None, create_body()).unwrap();
    assert!(matches!(second.outcome, Outcome::Applied));
    assert_ne!(first.event, second.event);

    // Every subsequent event must name the prior log head in `after`.
    assert!(log.events()[0].after.is_empty());
    assert_eq!(log.events()[1].after, vec![first.event]);

    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), 2);
    let proj = reopened.projection().unwrap();
    assert!(proj.group(&first.event).is_some());
    assert!(proj.group(&second.event).is_some());
}

#[test]
fn torn_final_line_is_truncated_cleanly_on_reopen() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    let first = log.record(OWNER, None, create_body()).unwrap();
    drop(log);

    let clean_snapshot = std::fs::read_to_string(&path).unwrap();
    let torn = format!("{clean_snapshot}{{\"id\":\"partial-crash-without-newline");
    std::fs::write(&path, torn).unwrap();

    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), 1);
    assert_eq!(reopened.events()[0].id, first.event);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), clean_snapshot);
}

#[test]
fn corrupted_newline_terminated_line_fails_closed() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    log.record(OWNER, None, create_body()).unwrap();
    drop(log);

    let mut content = std::fs::read_to_string(&path).unwrap();
    content.push_str("{corrupt-complete-line}\n");
    std::fs::write(&path, content).unwrap();

    assert!(GroupLog::open(&path).is_err());
}
