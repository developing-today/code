//! Defensive offline-replay verification tests for `id_groups::groups::log`.
//!
//! Covers crash-torn JSONL tail truncation vs. fatal corruption on complete tampered lines,
//! idempotent `record_preformed` duplicate-replay suppression, unauthorized refusal persistence
//! across reopen, atomic `delegate` mode+grant rollback on refusal, and hex parser bounds (`#4407`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::OpenOptions;
use std::io::Write;

use tempfile::TempDir;

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog, hash_from_hex, key_from_hex};
use id_groups::groups::{
    Body, Create, Delegate, Delegation, Key, MemberOp, Outcome, Policy, Refusal, Role, Template,
};

const OWNER: Key = [0x11; 32];
const MEMBER: Key = [0x22; 32];
const STRANGER: Key = [0x33; 32];

fn create_body() -> Body {
    Body::Create(Create {
        template: Template::Custom,
        policy: Policy::default(),
        members: Vec::new(),
        admins_on_create: false,
    })
}

#[test]
fn offline_replay_truncates_torn_final_line_without_losing_prior_events() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    let created = log.record(OWNER, None, create_body()).unwrap();
    assert_eq!(created.outcome, Outcome::Applied);
    let clean_len = std::fs::metadata(&path).unwrap().len();

    // Simulate a mid-append crash leaving an unterminated JSON fragment at EOF.
    {
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(br#"{"id":"truncated-without-newline"#)
            .unwrap();
        file.sync_all().unwrap();
    }
    assert!(std::fs::metadata(&path).unwrap().len() > clean_len);

    // Reopening must drop and truncate the torn tail while preserving the committed event.
    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), 1);
    assert_eq!(reopened.events()[0].id, created.event);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), clean_len);
}

#[test]
fn offline_replay_fails_closed_on_newline_terminated_corrupt_line() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    log.record(OWNER, None, create_body()).unwrap();

    // A newline-terminated malformed line is full-write corruption and must stay fatal.
    {
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"{\"corrupted\":true}\n").unwrap();
        file.sync_all().unwrap();
    }

    assert!(GroupLog::open(&path).is_err());
}

#[test]
fn offline_replay_record_preformed_is_idempotent_across_reopen() {
    let dir = TempDir::new().unwrap();
    let scratch_path = dir.path().join("scratch.jsonl");
    let target_path = dir.path().join(FILE_NAME);

    let mut scratch = GroupLog::open(&scratch_path).unwrap();
    let created = scratch.record(OWNER, None, create_body()).unwrap();
    let preformed = scratch.events()[0].clone();

    let mut log = GroupLog::open(&target_path).unwrap();
    let first = log.record_preformed(&preformed).unwrap().unwrap();
    assert_eq!(first.event, created.event);
    assert_eq!(first.outcome, Outcome::Applied);

    // Replaying the same preformed event ID is a strict no-op.
    assert!(log.record_preformed(&preformed).unwrap().is_none());
    assert_eq!(log.events().len(), 1);

    let mut reopened = GroupLog::open(&target_path).unwrap();
    assert!(reopened.record_preformed(&preformed).unwrap().is_none());
    assert_eq!(reopened.events().len(), 1);
}

#[test]
fn offline_replay_preserves_refused_unauthorized_event_without_mutating_membership() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    let group_id = log.record(OWNER, None, create_body()).unwrap().event;

    // A stranger attempting to add a member is refused by the fold but kept in the log.
    let refused = log
        .record(
            STRANGER,
            Some(group_id),
            Body::Member(MemberOp::Add {
                member: MEMBER,
                role: Role::Read,
            }),
        )
        .unwrap();
    assert!(matches!(refused.outcome, Outcome::Refused(_)));

    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), 2);
    let projection = reopened.projection().unwrap();
    assert!(matches!(
        projection.outcome(&refused.event),
        Some(Outcome::Refused(_))
    ));
    let view = projection.group(&group_id).unwrap();
    assert!(!view.members.contains_key(&MEMBER));
}

#[test]
fn offline_replay_rolls_back_mode_change_when_paired_grant_is_refused() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    let mut log = GroupLog::open(&path).unwrap();
    let group = log
        .create(
            OWNER,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )
        .unwrap()
        .group;
    log.add(OWNER, group, MEMBER, Role::Read).unwrap();
    let count_before = log.events().len();

    // Self-delegation is refused (BadGrantee); the paired mode change must roll back atomically.
    let result = log
        .delegate(
            OWNER,
            group,
            Delegate {
                grantee: OWNER,
                scope: Role::Read,
                can_redelegate: false,
                expires_at: None,
            },
            Some(Delegation::KeepPrior),
        )
        .unwrap();
    assert!(result.mode_change.is_none());
    assert_eq!(
        result.grant.unwrap().outcome,
        Outcome::Refused(Refusal::BadGrantee)
    );
    assert_eq!(log.events().len(), count_before);

    // Reopening from disk confirms neither event leaked into the JSONL file.
    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), count_before);
    assert_eq!(
        reopened.view(group).unwrap().policy.delegation_mode(),
        Delegation::Cascade
    );
}

#[test]
fn offline_replay_hex_parsers_reject_short_and_non_hex_inputs() {
    let valid_hex = "ab".repeat(32);
    let parsed_key = key_from_hex(&valid_hex).unwrap();
    assert_eq!(parsed_key, [0xAB; 32]);
    let parsed_hash = hash_from_hex(&format!("  {valid_hex}  ")).unwrap();
    assert_eq!(*parsed_hash.as_bytes(), [0xAB; 32]);

    assert!(key_from_hex("abcd").is_err());
    assert!(key_from_hex(&"zz".repeat(32)).is_err());
    assert!(hash_from_hex("").is_err());
    assert!(hash_from_hex(&"ab".repeat(33)).is_err());
}
