//! The world charter in the world (#21495).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use id_caps::constitution::{Charter, Power, Proposal, Tally, Threshold};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

const T0: u64 = 1_000 * DAY_MS;

fn core() -> WorldCore {
    WorldCore::new("w", WorldLimits::default()).unwrap()
}

fn first() -> Charter {
    Charter {
        notice_ms: DAY_MS,
        amendment_delay_ms: 2 * DAY_MS,
        ..Charter::default()
    }
}

fn amended(appeal_levels: u8) -> Charter {
    Charter {
        appeal_levels,
        ..first()
    }
}

fn amend(charter: Charter, opened_at_ms: u64) -> Proposal {
    Proposal {
        power: Power::AmendCharter,
        opened_at_ms,
        amended: Some(charter),
    }
}

const fn passing() -> Tally {
    Tally {
        eligible: 10,
        approve: 9,
        reject: 0,
    }
}

fn adopt_first(core: &mut WorldCore) {
    let entry = core.prepare_first_charter(first(), T0, None).unwrap();
    core.apply_charter_adopted(entry, T0).unwrap();
}

#[test]
fn a_world_without_a_charter_runs_under_the_default_until_the_admin_sets_one() {
    let mut core = core();
    assert_eq!(core.charter_at(T0), Charter::default());
    let entry = core.prepare_first_charter(first(), T0, None).unwrap();
    assert!(matches!(
        &entry,
        JournalEntry::CharterAdopted { version: 1, effective_at_ms, .. } if *effective_at_ms == T0
    ));
    core.apply_charter_adopted(entry, T0).unwrap();
    assert_eq!(core.charter_at(T0), first());
    let again = core
        .prepare_first_charter(amended(3), T0, None)
        .unwrap_err();
    assert!(again.to_string().contains("only an amendment"), "{again}");
}

#[test]
fn an_out_of_range_first_charter_is_refused() {
    let bad = Charter {
        ordinary: Threshold {
            quorum_percent: 0,
            approve_percent: 51,
        },
        ..Charter::default()
    };
    assert!(core().prepare_first_charter(bad, T0, None).is_err());
}

#[test]
fn an_amendment_takes_effect_after_the_delay_of_the_charter_in_force() {
    let mut core = core();
    adopt_first(&mut core);
    let now = T0 + DAY_MS;
    let entry = core
        .prepare_charter_amendment(&amend(amended(3), T0), passing(), now, None)
        .unwrap();
    assert!(matches!(
        &entry,
        JournalEntry::CharterAdopted { version: 2, effective_at_ms, .. }
            if *effective_at_ms == now + 2 * DAY_MS
    ));
    core.apply_charter_adopted(entry, now).unwrap();
    assert_eq!(core.charter_at(now), first());
    assert_eq!(core.charter_at(now + 2 * DAY_MS).appeal_levels, 3);
}

#[test]
fn an_amendment_that_is_not_adopted_is_refused_with_its_outcome() {
    let mut core = core();
    adopt_first(&mut core);
    let early = core
        .prepare_charter_amendment(&amend(amended(3), T0), passing(), T0, None)
        .unwrap_err();
    assert!(early.to_string().contains("NoticePending"), "{early}");
    let failing = Tally {
        eligible: 10,
        approve: 1,
        reject: 9,
    };
    let lost = core
        .prepare_charter_amendment(&amend(amended(3), T0), failing, T0 + DAY_MS, None)
        .unwrap_err();
    assert!(lost.to_string().contains("NotPassed"), "{lost}");
    let ordinary = Proposal {
        power: Power::ContentRules,
        opened_at_ms: T0,
        amended: None,
    };
    assert!(
        core.prepare_charter_amendment(&ordinary, passing(), T0 + DAY_MS, None)
            .is_err()
    );
}

#[test]
fn a_newer_adoption_replaces_a_waiting_one_it_overtakes() {
    let mut core = core();
    adopt_first(&mut core);
    core.restore_charter_adopted(amended(3), 2, T0 + 10 * DAY_MS)
        .unwrap();
    core.restore_charter_adopted(amended(4), 3, T0 + 5 * DAY_MS)
        .unwrap();
    assert_eq!(core.charter_at(T0 + 20 * DAY_MS).appeal_levels, 4);
    assert_eq!(core.charter_entries().len(), 2);
}

#[test]
fn waiting_adoptions_are_bounded() {
    let mut core = core();
    adopt_first(&mut core);
    for step in 0..crate::world::core::charter::MAX_PENDING_CHARTERS as u64 {
        core.restore_charter_adopted(amended(3), 2 + step, T0 + (10 + step) * DAY_MS)
            .unwrap();
    }
    let full = core
        .prepare_charter_amendment(&amend(amended(4), T0), passing(), T0 + DAY_MS, None)
        .unwrap_err();
    assert!(full.to_string().contains("waiting"), "{full}");
}

#[test]
fn replay_refuses_a_bad_charter_or_an_old_version() {
    let mut core = core();
    adopt_first(&mut core);
    let bad = Charter {
        appeal_levels: 0,
        ..Charter::default()
    };
    assert!(core.restore_charter_adopted(bad, 2, T0).is_err());
    assert!(core.restore_charter_adopted(amended(3), 1, T0).is_err());
    assert!(core.restore_charter_adopted(amended(3), 5, T0).is_ok());
}

#[test]
fn a_checkpoint_keeps_the_charters_in_force_and_waiting() {
    let mut core = core();
    adopt_first(&mut core);
    let now = T0 + DAY_MS;
    let entry = core
        .prepare_charter_amendment(&amend(amended(3), T0), passing(), now, None)
        .unwrap();
    core.apply_charter_adopted(entry, now).unwrap();
    core.active_module_hash = Some("module".to_owned());

    let compacted = core.checkpoint_entries("state".to_owned()).unwrap();
    assert!(matches!(
        compacted.first(),
        Some(JournalEntry::Created { version, .. }) if *version >= JOURNAL_VERSION_CONSTITUTION
    ));
    let restored = WorldCore::restore("w", WorldLimits::default(), compacted).unwrap();
    assert_eq!(restored.core.charter_at(now), first());
    assert_eq!(restored.core.charter_at(now + 2 * DAY_MS).appeal_levels, 3);
}

#[test]
fn charter_entries_need_the_constitution_journal_version() {
    let entry = JournalEntry::CharterAdopted {
        charter: first(),
        version: 1,
        effective_at_ms: T0,
        by: Some("ab".repeat(32)),
        at_ms: Some(T0),
    };
    assert_eq!(
        journal_version_required_by(&entry),
        JOURNAL_VERSION_CONSTITUTION
    );
    let json = serde_json::to_value(&entry).unwrap();
    assert_eq!(json["entry"], "charter_adopted");
    let back: JournalEntry = serde_json::from_value(json).unwrap();
    assert_eq!(back, entry);
}
