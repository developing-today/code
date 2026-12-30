#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Body, Create, Outcome, Policy, Template};

#[test]
fn record_persists_events_and_reopens_with_identical_projection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let alice = [2u8; 32];

    let mut log = GroupLog::open(&path).expect("open");
    let rec = log
        .record(
            alice,
            None,
            Body::Create(Create {
                template: Template::Custom,
                policy: Policy::default(),
                members: Vec::new(),
                admins_on_create: false,
            }),
        )
        .expect("record");
    assert_eq!(rec.outcome, Outcome::Applied);
    assert_eq!(log.events().len(), 1);

    let reopened = GroupLog::open(&path).expect("reopen");
    assert_eq!(reopened.events().len(), 1);
    let proj = reopened.projection().expect("projection");
    assert!(proj.group(&rec.event).is_some());
}

#[test]
fn record_preformed_seeds_once_and_skips_duplicate_id() {
    let dir1 = tempfile::tempdir().expect("dir1");
    let dir2 = tempfile::tempdir().expect("dir2");
    let alice = [3u8; 32];

    let mut src = GroupLog::open(&dir1.path().join(FILE_NAME)).expect("open src");
    src.record(
        alice,
        None,
        Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: Vec::new(),
            admins_on_create: false,
        }),
    )
    .expect("record src");
    let event = src.events()[0].clone();

    let mut dst = GroupLog::open(&dir2.path().join(FILE_NAME)).expect("open dst");
    let first = dst.record_preformed(&event).expect("first seed");
    assert!(first.is_some());
    assert_eq!(first.expect("recorded").outcome, Outcome::Applied);

    let second = dst.record_preformed(&event).expect("second seed");
    assert!(second.is_none());
    assert_eq!(dst.events().len(), 1);
}
