//! The governance actions expel and admit (#18842).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::directory::Refusal;
use std::sync::{Arc, Mutex};

/// A journal that keeps every entry the actor appends.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<JournalEntry>>>);

impl Recorded {
    /// The membership-relevant entries, in append order.
    fn membership(&self) -> Vec<JournalEntry> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| {
                matches!(
                    entry,
                    JournalEntry::Revoked { .. }
                        | JournalEntry::Expelled { .. }
                        | JournalEntry::Admitted { .. }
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

#[test]
fn an_expelled_account_is_minted_nothing_until_admitted() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (_, bo_credential) = account(&mut core, "Bo");
    core.restore_expulsion(
        ann.clone(),
        Expulsion {
            by: None,
            at_ms: None,
        },
    )
    .unwrap();
    assert!(core.is_expelled(&ann));

    let error = core
        .issue_for_account(
            &ann_credential,
            WorldScopes::GUEST,
            CapabilityBounds::default(),
            "Ann",
        )
        .expect_err("an expelled account is minted nothing");
    assert!(error.to_string().contains("expelled"), "{error}");
    issue(&mut core, &bo_credential, "Bo");

    core.restore_admission(&ann).unwrap();
    assert!(!core.is_expelled(&ann));
    issue(&mut core, &ann_credential, "Ann");
}

#[tokio::test]
async fn expel_revokes_the_accounts_live_capabilities_and_journals_them_first() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (_, bo_credential) = account(&mut core, "Bo");
    let (first, first_token) = issue(&mut core, &ann_credential, "Ann");
    let (second, second_token) = issue(&mut core, &ann_credential, "Ann again");
    let (_, bo_token) = issue(&mut core, &bo_credential, "Bo");
    let journal = Recorded::default();
    let handle = WorldHandle::spawn_durable(
        core,
        Box::new(EmptyWorldProgram),
        Some(Box::new(journal.clone())),
    );

    assert!(handle.expel(Authority::Admin, ann.clone()).await.unwrap());
    assert!(
        !handle.expel(Authority::Admin, ann.clone()).await.unwrap(),
        "a second expulsion changes nothing"
    );
    for token in [first_token, second_token] {
        assert!(handle.authorize(token, WorldScopes::JOIN).await.is_err());
    }
    handle
        .authorize(bo_token, WorldScopes::JOIN)
        .await
        .expect("another account keeps its capability");

    let entries = journal.membership();
    assert_eq!(entries.len(), 3, "{entries:?}");
    assert!(matches!(
        &entries[0],
        JournalEntry::Revoked { participant_id, by: None, revoked_at: Some(_) }
            if *participant_id == first.id
    ));
    assert!(matches!(
        &entries[1],
        JournalEntry::Revoked { participant_id, by: None, revoked_at: Some(_) }
            if *participant_id == second.id
    ));
    assert!(matches!(
        &entries[2],
        JournalEntry::Expelled { subject, by: None, at_ms: Some(_) } if *subject == ann
    ));

    assert!(handle.admit(Authority::Admin, ann.clone()).await.unwrap());
    assert!(
        !handle.admit(Authority::Admin, ann.clone()).await.unwrap(),
        "admitting an account that is not expelled changes nothing"
    );
    let entries = journal.membership();
    assert_eq!(entries.len(), 4, "{entries:?}");
    assert!(matches!(
        &entries[3],
        JournalEntry::Admitted { subject, by: None, at_ms: Some(_) } if *subject == ann
    ));
}

#[tokio::test]
async fn expel_and_admit_need_their_governance_actions() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (_, ann_token) = issue(&mut core, &ann_credential, "Ann");
    let handle = WorldHandle::spawn(core);
    let stranger = Authority::Signed("00".repeat(32));

    let error = handle
        .expel(stranger.clone(), ann.clone())
        .await
        .expect_err("a key without expel is refused");
    assert!(
        matches!(error.downcast_ref::<Refusal>(), Some(Refusal::Forbidden(message)) if message.contains("expel")),
        "{error}"
    );
    handle
        .authorize(ann_token, WorldScopes::JOIN)
        .await
        .expect("a refused expulsion revokes nothing");

    assert!(handle.expel(Authority::Admin, ann.clone()).await.unwrap());
    let error = handle
        .admit(stranger, ann.clone())
        .await
        .expect_err("a key without admit is refused");
    assert!(
        matches!(error.downcast_ref::<Refusal>(), Some(Refusal::Forbidden(message)) if message.contains("admit")),
        "{error}"
    );

    let error = handle
        .expel(Authority::Admin, "no-such-account")
        .await
        .expect_err("an unknown account cannot be expelled");
    assert!(error.to_string().contains("unknown account"), "{error}");
}

#[test]
fn a_checkpoint_keeps_the_expulsion_and_restore_checks_it() {
    let mut core = core();
    let (ann, ann_credential) = account(&mut core, "Ann");
    let (participant, _) = issue(&mut core, &ann_credential, "Ann");
    assert_eq!(core.live_capabilities_for(&ann), vec![participant.id]);
    assert!(
        core.restore_expulsion(
            ann.clone(),
            Expulsion {
                by: None,
                at_ms: None,
            },
        )
        .is_err(),
        "an expulsion must follow the revocation of every live capability"
    );
    core.revoke_tree_at(participant.id, None, Some(5));
    let by = Some("ab".repeat(32));
    core.restore_expulsion(
        ann.clone(),
        Expulsion {
            by: by.clone(),
            at_ms: Some(5),
        },
    )
    .unwrap();
    core.active_module_hash = Some("module".to_owned());

    let compacted = core.checkpoint_entries("state".to_owned()).unwrap();
    assert!(compacted.iter().any(|entry| matches!(
        entry,
        JournalEntry::Expelled { subject, by: recorded, at_ms: Some(5) }
            if *subject == ann && *recorded == by
    )));
    assert!(matches!(
        compacted.first(),
        Some(JournalEntry::Created { version, .. }) if *version >= JOURNAL_VERSION_MEMBERSHIP
    ));
    let restored = WorldCore::restore("w", WorldLimits::default(), compacted.clone()).unwrap();
    assert!(restored.core.is_expelled(&ann));

    let mut doubled = compacted.clone();
    doubled.push(JournalEntry::Expelled {
        subject: ann.clone(),
        by: None,
        at_ms: None,
    });
    assert!(
        WorldCore::restore("w", WorldLimits::default(), doubled).is_err(),
        "a journal that expels an account twice is refused"
    );
    let mut stray = compacted;
    stray.push(JournalEntry::Admitted {
        subject: "someone-else".to_owned(),
        by: None,
        at_ms: None,
    });
    assert!(
        WorldCore::restore("w", WorldLimits::default(), stray).is_err(),
        "a journal that admits an account that is not expelled is refused"
    );
}

#[test]
fn membership_entries_need_the_membership_journal_version() {
    for entry in [
        JournalEntry::Expelled {
            subject: "ann".to_owned(),
            by: None,
            at_ms: None,
        },
        JournalEntry::Admitted {
            subject: "ann".to_owned(),
            by: None,
            at_ms: None,
        },
    ] {
        assert_eq!(
            journal_version_required_by(&entry),
            JOURNAL_VERSION_MEMBERSHIP
        );
    }
    assert_eq!(MAX_JOURNAL_VERSION, JOURNAL_VERSION_GOVERNANCE_GRANTS);
}
