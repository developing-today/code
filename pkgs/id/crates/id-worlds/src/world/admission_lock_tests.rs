//! Admission locks and account tags in the world (#21488).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::directory::Refusal;
use id_caps::admission_lock::{LockExpr, LockRef, Verb};
use std::sync::{Arc, Mutex};

/// A journal that keeps every entry the actor appends.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<JournalEntry>>>);

impl Recorded {
    /// The lock and tag entries, in append order.
    fn admission(&self) -> Vec<JournalEntry> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| {
                matches!(
                    entry,
                    JournalEntry::LockSet { .. }
                        | JournalEntry::LockCleared { .. }
                        | JournalEntry::TagAdded { .. }
                        | JournalEntry::TagRemoved { .. }
                )
            })
            .cloned()
            .collect()
    }
}

impl WorldJournal for Recorded {
    fn append(&mut self, entry: &JournalEntry) -> anyhow::Result<()> {
        self.0.lock().unwrap().push(entry.clone());
        Ok(())
    }

    fn append_transaction(&mut self, entries: &[JournalEntry]) -> anyhow::Result<()> {
        self.0.lock().unwrap().extend_from_slice(entries);
        Ok(())
    }
}

fn core() -> WorldCore {
    WorldCore::new("w", WorldLimits::default()).unwrap()
}

fn account(core: &mut WorldCore, name: &str) -> (String, String) {
    let (credential, _) = core.directory_mut().sign_up(name).unwrap();
    let id = core.directory().account_for(&credential).unwrap();
    (id, credential)
}

fn issue(core: &mut WorldCore, credential: &str, name: &str) -> (Participant, JoinCapability) {
    core.issue_for_account(
        credential,
        WorldScopes::GUEST,
        CapabilityBounds::default(),
        name,
    )
    .unwrap()
}

fn not_muted() -> LockExpr {
    LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned())))
}

#[test]
fn a_lock_narrows_only_its_own_verb() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (_, ann_token) = issue(&mut core, &ann_credential, "Ann");
    let (_, bo_credential) = account(&mut core, "Bo");
    let (_, bo_token) = issue(&mut core, &bo_credential, "Bo");

    core.restore_lock_set("world", Verb::Speak, not_muted(), 1)
        .unwrap();
    core.restore_tag_add(ann.clone(), "muted".to_owned())
        .unwrap();

    let error = core
        .authorize(&ann_token, WorldScopes::CHAT)
        .expect_err("the speak lock refuses a muted account");
    assert!(error.to_string().contains("speak lock"), "{error}");
    assert!(
        !error.to_string().contains("muted"),
        "a refusal never shows the lock: {error}"
    );
    core.authorize(&ann_token, WorldScopes::JOIN)
        .expect("the speak lock does not touch enter");
    core.authorize(&bo_token, WorldScopes::CHAT)
        .expect("an account without the tag may speak");

    core.restore_tag_remove(&ann, "muted").unwrap();
    core.authorize(&ann_token, WorldScopes::CHAT)
        .expect("removing the tag lifts the refusal");
}

#[test]
fn the_scope_check_runs_first_and_a_lock_never_widens_it() {
    let mut core = core();
    let (_, credential) = account(&mut core, "Ann");
    let (_, token) = issue(&mut core, &credential, "Ann");
    core.restore_lock_set("world", Verb::Build, LockExpr::Const(true), 1)
        .unwrap();
    assert!(
        core.authorize(&token, WorldScopes::BUILDER).is_err(),
        "a lock that admits everyone grants no builder scope"
    );
}

#[test]
fn scope_atoms_and_indirect_locks_follow_the_world_locks() {
    let mut core = core();
    let (_, credential) = account(&mut core, "Ann");
    let (_, token) = issue(&mut core, &credential, "Ann");
    core.restore_lock_set("world", Verb::Use, LockExpr::Scope("chat".to_owned()), 1)
        .unwrap();
    core.authorize(&token, WorldScopes::INPUT)
        .expect("a guest capability carries chat");
    core.restore_lock_set(
        "world",
        Verb::Speak,
        LockExpr::Lock(LockRef {
            domain: "world".to_owned(),
            verb: Verb::Enter,
        }),
        1,
    )
    .unwrap();
    assert!(
        core.authorize(&token, WorldScopes::CHAT).is_err(),
        "a reference to a missing lock fails closed"
    );
    core.restore_lock_set("world", Verb::Enter, LockExpr::Const(true), 1)
        .unwrap();
    core.authorize(&token, WorldScopes::CHAT)
        .expect("the referenced lock admits");
}

#[test]
fn a_saved_lock_with_an_older_loose_name_still_replays() {
    let mut core = core();
    for name in ["   ", "line1\nline2"] {
        let lock = LockExpr::Role(name.to_owned());
        assert!(
            core.validate_admission_lock("world", Verb::Speak, &lock)
                .is_err(),
            "a new lock refuses {name:?}"
        );
        let version = core.next_lock_version(Verb::Speak);
        core.restore_lock_set("world", Verb::Speak, lock.clone(), version)
            .unwrap();
        assert_eq!(core.admission_lock(Verb::Speak).unwrap().lock, lock);
    }
}

#[test]
fn locks_are_checked_before_they_are_kept() {
    let mut core = core();
    assert!(
        core.restore_lock_set("parcel:stage", Verb::Speak, LockExpr::Const(true), 1)
            .is_err(),
        "only the world domain is known"
    );
    assert!(
        core.restore_lock_set("world", Verb::Speak, LockExpr::Key("00".repeat(32)), 1)
            .is_err(),
        "the all-zero key is never a lock's"
    );
    assert!(
        core.restore_lock_set(
            "world",
            Verb::Speak,
            LockExpr::Not(Box::new(LockExpr::Scope("chat".to_owned()))),
            1,
        )
        .is_err(),
        "not may not wrap a subject-presented atom"
    );
    let cycle = LockExpr::Lock(LockRef {
        domain: "world".to_owned(),
        verb: Verb::Speak,
    });
    assert!(
        core.validate_admission_lock("world", Verb::Speak, &cycle)
            .is_err(),
        "a lock may not refer to itself"
    );
    core.restore_lock_set("world", Verb::Speak, LockExpr::Const(true), 2)
        .unwrap();
    assert!(
        core.restore_lock_set("world", Verb::Speak, LockExpr::Const(true), 2)
            .is_err(),
        "a replayed lock must be newer than the one it replaces"
    );
    assert!(core.restore_lock_clear("world", Verb::Use).is_err());
    assert!(
        core.restore_tag_add("ann".to_owned(), String::new())
            .is_err()
    );
    assert!(core.restore_tag_remove("ann", "muted").is_err());
}

#[test]
fn a_checkpoint_keeps_locks_and_tags() {
    let mut core = core();
    let (ann, _) = account(&mut core, "Ann");
    core.restore_lock_set("world", Verb::Speak, not_muted(), 3)
        .unwrap();
    core.restore_tag_add(ann.clone(), "muted".to_owned())
        .unwrap();
    core.active_module_hash = Some("module".to_owned());

    let compacted = core.checkpoint_entries("state".to_owned()).unwrap();
    assert!(matches!(
        compacted.first(),
        Some(JournalEntry::Created { version, .. }) if *version >= JOURNAL_VERSION_ADMISSION_LOCKS
    ));
    let restored = WorldCore::restore("w", WorldLimits::default(), compacted).unwrap();
    let stored = restored.core.admission_lock(Verb::Speak).unwrap();
    assert_eq!(stored.lock, not_muted());
    assert_eq!(stored.version, 3);
    assert!(restored.core.tags_of(&ann).contains("muted"));
}

#[tokio::test]
async fn the_admin_edits_locks_and_tags_and_each_change_is_journaled() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (_, ann_token) = issue(&mut core, &ann_credential, "Ann");
    let journal = Recorded::default();
    let handle = WorldHandle::spawn_durable(
        core,
        Box::new(EmptyWorldProgram),
        Some(Box::new(journal.clone())),
    );

    assert_eq!(
        handle
            .set_world_lock(Authority::Admin, Verb::Speak, not_muted())
            .await
            .unwrap(),
        1
    );
    assert!(
        handle
            .add_tag(Authority::Admin, ann.clone(), "muted")
            .await
            .unwrap()
    );
    assert!(
        !handle
            .add_tag(Authority::Admin, ann.clone(), "muted")
            .await
            .unwrap(),
        "a second tag changes nothing"
    );
    assert!(
        handle
            .authorize(ann_token.clone(), WorldScopes::CHAT)
            .await
            .is_err()
    );
    let locks = handle.world_locks(Authority::Admin).await.unwrap();
    assert_eq!(locks.len(), 1);
    assert_eq!(locks[0].verb, Verb::Speak);

    assert!(
        handle
            .remove_tag(Authority::Admin, ann.clone(), "muted")
            .await
            .unwrap()
    );
    handle
        .authorize(ann_token, WorldScopes::CHAT)
        .await
        .expect("an untagged account may speak");
    assert!(
        handle
            .clear_world_lock(Authority::Admin, Verb::Speak)
            .await
            .unwrap()
    );
    assert!(
        !handle
            .clear_world_lock(Authority::Admin, Verb::Speak)
            .await
            .unwrap()
    );

    let entries = journal.admission();
    assert_eq!(entries.len(), 4, "{entries:?}");
    assert!(matches!(
        &entries[0],
        JournalEntry::LockSet { domain, verb: Verb::Speak, version: 1, by: None, at_ms: Some(_), .. }
            if domain == "world"
    ));
    assert!(matches!(
        &entries[1],
        JournalEntry::TagAdded { subject, tag, .. } if *subject == ann && tag == "muted"
    ));
    assert!(matches!(&entries[2], JournalEntry::TagRemoved { .. }));
    assert!(matches!(
        &entries[3],
        JournalEntry::LockCleared {
            verb: Verb::Speak,
            ..
        }
    ));
}

#[tokio::test]
async fn lock_and_tag_edits_need_their_powers() {
    let mut core = core();
    let (ann, _) = account(&mut core, "Ann");
    let handle = WorldHandle::spawn(core);
    let stranger = Authority::Signed("ab".repeat(32));

    for error in [
        handle
            .set_world_lock(stranger.clone(), Verb::Speak, not_muted())
            .await
            .expect_err("editing locks needs edit_locks"),
        handle
            .world_locks(stranger.clone())
            .await
            .map(|_| ())
            .expect_err("reading locks needs see_locks"),
        handle
            .add_tag(stranger.clone(), ann.clone(), "muted")
            .await
            .map(|_| ())
            .expect_err("the muted tag needs mute"),
        handle
            .add_tag(stranger, ann.clone(), "staff")
            .await
            .map(|_| ())
            .expect_err("another tag needs tag"),
    ] {
        assert!(
            matches!(error.downcast_ref::<Refusal>(), Some(Refusal::Forbidden(_))),
            "{error}"
        );
    }
    let error = handle
        .add_tag(Authority::Admin, "no-such-account", "staff")
        .await
        .expect_err("an unknown account cannot be tagged");
    assert!(error.to_string().contains("unknown account"), "{error}");
}

#[test]
fn lock_and_tag_entries_need_the_admission_lock_journal_version() {
    for entry in [
        JournalEntry::LockSet {
            domain: "world".to_owned(),
            verb: Verb::Speak,
            lock: not_muted(),
            version: 1,
            by: None,
            at_ms: None,
        },
        JournalEntry::LockCleared {
            domain: "world".to_owned(),
            verb: Verb::Speak,
            by: None,
            at_ms: None,
        },
        JournalEntry::TagAdded {
            subject: "ann".to_owned(),
            tag: "muted".to_owned(),
            by: None,
            at_ms: None,
        },
        JournalEntry::TagRemoved {
            subject: "ann".to_owned(),
            tag: "muted".to_owned(),
            by: None,
            at_ms: None,
        },
    ] {
        assert_eq!(
            journal_version_required_by(&entry),
            JOURNAL_VERSION_ADMISSION_LOCKS
        );
        let json = serde_json::to_value(&entry).unwrap();
        let back: JournalEntry = serde_json::from_value(json).unwrap();
        assert_eq!(back, entry);
    }
}
