//! Defensive offline-replay verification tests for `id_groups::groups::log`
//! (Refs #14877, Refs #5119, Refs #16711, Refs #4407, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::log::{FILE_NAME, GroupLog, hash_from_hex, key_from_hex};
use id_groups::groups::{
    Body, Create, Event, FoldError, Key, MemberOp, Outcome, Policy, Role, Template,
};
use p2panda_core::Hash;
use tempfile::TempDir;

const OWNER: Key = [1; 32];
const ALICE: Key = [2; 32];
const BOB: Key = [3; 32];

fn create_body() -> Body {
    Body::Create(Create {
        template: Template::Custom,
        policy: Policy::default(),
        members: Vec::new(),
        admins_on_create: false,
    })
}

fn make_event(
    author: Key,
    after: Vec<Hash>,
    group: Option<Hash>,
    at: Option<u64>,
    body: Body,
) -> Event {
    let mut ev = Event {
        id: Hash::from_bytes([0; 32]),
        author,
        after,
        group,
        at,
        body,
    };
    ev.id = Hash::digest(serde_json::to_vec(&ev).unwrap());
    ev
}

#[test]
fn dangling_after_dependency_is_refused_without_mutating_log_or_disk() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);
    let mut log = GroupLog::open(&path).unwrap();
    let created = log.record(OWNER, None, create_body()).unwrap();
    let before_bytes = std::fs::read(&path).unwrap();

    // Event references an unknown parent hash not present in the log.
    let ghost_parent = Hash::from_bytes([0xee; 32]);
    let orphan = make_event(
        OWNER,
        vec![ghost_parent],
        Some(created.event),
        Some(1_700_000_000),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );

    let err = log.record_preformed(&orphan).unwrap_err();
    let fold_err = err.downcast_ref::<FoldError>();
    assert!(
        matches!(
            fold_err,
            Some(FoldError::MissingDependency { op, dependency })
                if *op == orphan.id && *dependency == ghost_parent
        ),
        "expected MissingDependency, got: {err:#}"
    );
    assert_eq!(log.events().len(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), before_bytes);
}

#[test]
fn self_referential_cycle_is_refused_without_mutating_log_or_disk() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);
    let mut log = GroupLog::open(&path).unwrap();
    let created = log.record(OWNER, None, create_body()).unwrap();
    let before_bytes = std::fs::read(&path).unwrap();

    let cyclic_id = Hash::from_bytes([0x77; 32]);
    let cyclic = Event {
        id: cyclic_id,
        author: OWNER,
        after: vec![created.event, cyclic_id],
        group: Some(created.event),
        at: Some(1_700_000_000),
        body: Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    };

    let err = log.record_preformed(&cyclic).unwrap_err();
    assert!(
        matches!(err.downcast_ref::<FoldError>(), Some(FoldError::Cycle)),
        "expected FoldError::Cycle, got: {err:#}"
    );
    assert_eq!(log.events().len(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), before_bytes);
}

#[test]
fn duplicate_id_lines_tampered_on_disk_fail_projection() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);
    let mut log = GroupLog::open(&path).unwrap();
    let created = log.record(OWNER, None, create_body()).unwrap();
    drop(log);

    // Tamper the on-disk JSONL by duplicating the first line verbatim.
    let single_line = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{single_line}{single_line}")).unwrap();

    let reopened = GroupLog::open(&path).unwrap();
    assert_eq!(reopened.events().len(), 2);
    let err = reopened.projection().unwrap_err();
    assert!(
        matches!(err, FoldError::DuplicateId(id) if id == created.event),
        "expected DuplicateId, got: {err}"
    );
}

#[test]
fn clock_skew_and_offline_fork_fold_deterministically_regardless_of_arrival_order() {
    let dir_a = TempDir::new().unwrap();
    let dir_b = TempDir::new().unwrap();
    let mut log_a = GroupLog::open(&dir_a.path().join(FILE_NAME)).unwrap();
    let mut log_b = GroupLog::open(&dir_b.path().join(FILE_NAME)).unwrap();

    // Genesis event with a future-skewed timestamp.
    let genesis = make_event(OWNER, Vec::new(), None, Some(u64::MAX), create_body());
    // Two concurrent offline adds branching from genesis with wildly skewed timestamps (0 and None).
    let add_alice = make_event(
        OWNER,
        vec![genesis.id],
        Some(genesis.id),
        Some(0),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let add_bob = make_event(
        OWNER,
        vec![genesis.id],
        Some(genesis.id),
        None,
        Body::Member(MemberOp::Add {
            member: BOB,
            role: Role::Write,
        }),
    );

    // Order A: genesis -> alice -> bob
    assert_eq!(
        log_a.record_preformed(&genesis).unwrap().unwrap().outcome,
        Outcome::Applied
    );
    assert_eq!(
        log_a.record_preformed(&add_alice).unwrap().unwrap().outcome,
        Outcome::Applied
    );
    assert_eq!(
        log_a.record_preformed(&add_bob).unwrap().unwrap().outcome,
        Outcome::Applied
    );

    // Order B: genesis -> bob -> alice (plus idempotent duplicate replay)
    assert_eq!(
        log_b.record_preformed(&genesis).unwrap().unwrap().outcome,
        Outcome::Applied
    );
    assert_eq!(
        log_b.record_preformed(&add_bob).unwrap().unwrap().outcome,
        Outcome::Applied
    );
    assert_eq!(
        log_b.record_preformed(&add_alice).unwrap().unwrap().outcome,
        Outcome::Applied
    );
    assert!(log_b.record_preformed(&add_alice).unwrap().is_none());

    let proj_a = log_a.projection().unwrap();
    let proj_b = log_b.projection().unwrap();
    assert_eq!(
        proj_a.group(&genesis.id),
        proj_b.group(&genesis.id),
        "divergent arrival orders with skewed `at` timestamps must fold identically"
    );
}

#[test]
fn newline_terminated_invalid_utf8_and_mid_log_corruption_are_fatal() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(FILE_NAME);

    // Complete line containing invalid UTF-8 bytes terminated by '\n' must fail open().
    std::fs::write(&path, [0xff, 0xfe, b'\n']).unwrap();
    assert!(GroupLog::open(&path).is_err());

    // Valid line followed by newline-terminated corrupt JSON followed by valid line must fail.
    let mut good_log = GroupLog::open(&dir.path().join("good.jsonl")).unwrap();
    good_log.record(OWNER, None, create_body()).unwrap();
    let valid_line = std::fs::read_to_string(dir.path().join("good.jsonl")).unwrap();
    std::fs::write(
        &path,
        format!(
            "{valid_line}{{corrupt}}
{valid_line}"
        ),
    )
    .unwrap();
    assert!(GroupLog::open(&path).is_err());
}

#[test]
fn hex_parsers_reject_short_long_and_non_hex_inputs() {
    assert!(key_from_hex("").is_err());
    assert!(key_from_hex("abcd").is_err());
    assert!(key_from_hex(&"z".repeat(64)).is_err());
    assert!(hash_from_hex(&"a".repeat(63)).is_err());
    assert!(hash_from_hex(&"a".repeat(65)).is_err());
    let valid = "01".repeat(32);
    assert_eq!(key_from_hex(&valid).unwrap(), [0x01; 32]);
    assert_eq!(
        hash_from_hex(&format!(
            "  {valid}
"
        ))
        .unwrap(),
        Hash::from_bytes([0x01; 32])
    );
}
