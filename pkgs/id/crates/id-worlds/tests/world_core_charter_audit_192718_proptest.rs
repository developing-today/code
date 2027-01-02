//! Property-based and unit audit tests for `id_worlds::world::core::charter` (#21495).
//!
//! Run `192718` — strictly additive audit coverage for `WorldCore`'s charter
//! adoption and amendment lifecycle (`charter_at`, `prepare_first_charter`,
//! `prepare_charter_amendment`, `apply_charter_adopted`).
//!
//! Refs #20785

use id_caps::constitution::{Charter, Power, Proposal, Tally, Threshold};
use id_worlds::world::{JournalEntry, WorldCore, WorldLimits};
use proptest::prelude::*;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const BASE_T0: u64 = 1_000 * DAY_MS;
const EXPECTED_MAX_PENDING_CHARTERS: usize = 8;

fn new_core() -> anyhow::Result<WorldCore> {
    WorldCore::new("audit-charter-192718", WorldLimits::default())
}

fn base_charter(appeal_levels: u8) -> Charter {
    Charter {
        notice_ms: DAY_MS,
        amendment_delay_ms: 2 * DAY_MS,
        appeal_levels,
        ..Charter::default()
    }
}

fn passing_tally() -> Tally {
    Tally {
        eligible: 10,
        approve: 9,
        reject: 0,
    }
}

fn amend_proposal(charter: Charter, opened_at_ms: u64) -> Proposal {
    Proposal {
        power: Power::AmendCharter,
        opened_at_ms,
        amended: Some(charter),
    }
}

#[test]
fn first_charter_rejects_second_adoption_and_invalid_threshold() -> anyhow::Result<()> {
    let mut core = new_core()?;
    assert_eq!(core.charter_at(BASE_T0), Charter::default());

    let bad = Charter {
        ordinary: Threshold {
            quorum_percent: 0,
            approve_percent: 51,
        },
        ..Charter::default()
    };
    assert!(core.prepare_first_charter(bad, BASE_T0, None).is_err());

    let first = base_charter(2);
    let entry = core.prepare_first_charter(first.clone(), BASE_T0, None)?;
    assert!(matches!(
        &entry,
        JournalEntry::CharterAdopted {
            version: 1,
            effective_at_ms,
            ..
        } if *effective_at_ms == BASE_T0
    ));
    core.apply_charter_adopted(entry, BASE_T0)?;
    assert_eq!(core.charter_at(BASE_T0), first);

    let second = core.prepare_first_charter(base_charter(3), BASE_T0, None);
    assert!(second.is_err());
    Ok(())
}

#[test]
fn apply_charter_adopted_rejects_non_charter_entry_and_stale_versions() -> anyhow::Result<()> {
    let mut core = new_core()?;
    let non_charter = JournalEntry::Created {
        world_id: "audit-charter-192718".to_owned(),
        version: 1,
    };
    assert!(core.apply_charter_adopted(non_charter, BASE_T0).is_err());

    let first = core.prepare_first_charter(base_charter(2), BASE_T0, None)?;
    core.apply_charter_adopted(first, BASE_T0)?;

    let stale = JournalEntry::CharterAdopted {
        charter: base_charter(3),
        version: 1,
        effective_at_ms: BASE_T0 + DAY_MS,
        by: None,
        at_ms: Some(BASE_T0),
    };
    assert!(core.apply_charter_adopted(stale, BASE_T0).is_err());
    Ok(())
}

#[test]
fn prepare_charter_amendment_rejects_non_amendment_missing_charter_and_early_tally()
-> anyhow::Result<()> {
    let mut core = new_core()?;
    let first = core.prepare_first_charter(base_charter(2), BASE_T0, None)?;
    core.apply_charter_adopted(first, BASE_T0)?;

    let wrong_power = Proposal {
        power: Power::ContentRules,
        opened_at_ms: BASE_T0,
        amended: Some(base_charter(3)),
    };
    assert!(
        core.prepare_charter_amendment(&wrong_power, passing_tally(), BASE_T0 + DAY_MS, None)
            .is_err()
    );

    let missing_charter = Proposal {
        power: Power::AmendCharter,
        opened_at_ms: BASE_T0,
        amended: None,
    };
    assert!(
        core.prepare_charter_amendment(&missing_charter, passing_tally(), BASE_T0 + DAY_MS, None)
            .is_err()
    );

    let early = amend_proposal(base_charter(3), BASE_T0);
    assert!(
        core.prepare_charter_amendment(&early, passing_tally(), BASE_T0, None)
            .is_err()
    );

    let failing = Tally {
        eligible: 10,
        approve: 1,
        reject: 9,
    };
    assert!(
        core.prepare_charter_amendment(&early, failing, BASE_T0 + DAY_MS, None)
            .is_err()
    );
    Ok(())
}

#[test]
fn pending_charters_cap_refuses_ninth_waiting_amendment() -> anyhow::Result<()> {
    let mut core = new_core()?;
    let first = core.prepare_first_charter(base_charter(2), BASE_T0, None)?;
    core.apply_charter_adopted(first, BASE_T0)?;

    for step in 0..EXPECTED_MAX_PENDING_CHARTERS as u64 {
        let pending_entry = JournalEntry::CharterAdopted {
            charter: base_charter(3),
            version: 2 + step,
            effective_at_ms: BASE_T0 + (10 + step) * DAY_MS,
            by: None,
            at_ms: Some(BASE_T0 + DAY_MS),
        };
        core.apply_charter_adopted(pending_entry, BASE_T0 + DAY_MS)?;
    }

    let overflow = core.prepare_charter_amendment(
        &amend_proposal(base_charter(4), BASE_T0),
        passing_tally(),
        BASE_T0 + DAY_MS,
        None,
    );
    assert!(overflow.is_err());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_first_charter_effective_boundary_and_version_one(
        appeal_levels in 1u8..=4u8,
        t0 in 1_000u64..1_000_000_000u64,
        delta in 0u64..100_000u64,
    ) {
        let result: anyhow::Result<()> = (|| {
            let mut core = new_core()?;
            let charter = base_charter(appeal_levels);
            let entry = core.prepare_first_charter(charter.clone(), t0, None)?;
            match &entry {
                JournalEntry::CharterAdopted { version, effective_at_ms, .. }
                    if *version == 1 && *effective_at_ms == t0 => {}
                other => anyhow::bail!("unexpected entry: {other:?}"),
            }
            core.apply_charter_adopted(entry, t0)?;
            if core.charter_at(t0 - 1) != Charter::default() {
                anyhow::bail!("expected default charter before t0");
            }
            if core.charter_at(t0) != charter {
                anyhow::bail!("expected adopted charter at t0");
            }
            if core.charter_at(t0.saturating_add(delta)) != charter {
                anyhow::bail!("expected adopted charter after t0");
            }
            Ok(())
        })();
        prop_assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn prop_amendment_chain_advances_versions_and_respects_delay(
        levels in prop::collection::vec(1u8..=4u8, 1..=5),
    ) {
        let result: anyhow::Result<()> = (|| {
            let mut core = new_core()?;
            let mut current_time = BASE_T0;
            let first = core.prepare_first_charter(base_charter(1), current_time, None)?;
            core.apply_charter_adopted(first, current_time)?;

            let mut expected_version: u64 = 1;
            for lvl in levels {
                let opened = current_time;
                let ratify_now = opened + DAY_MS;
                let expected_effective = ratify_now + 2 * DAY_MS;
                let before_charter = core.charter_at(ratify_now);

                let entry = core.prepare_charter_amendment(
                    &amend_proposal(base_charter(lvl), opened),
                    passing_tally(),
                    ratify_now,
                    None,
                )?;
                expected_version += 1;
                match &entry {
                    JournalEntry::CharterAdopted { version, effective_at_ms, .. }
                        if *version == expected_version && *effective_at_ms == expected_effective => {}
                    other => anyhow::bail!("unexpected amendment entry: {other:?}"),
                }

                core.apply_charter_adopted(entry, ratify_now)?;
                if core.charter_at(ratify_now) != before_charter {
                    anyhow::bail!("amendment took effect before amendment_delay_ms elapsed");
                }
                if core.charter_at(expected_effective).appeal_levels != lvl {
                    anyhow::bail!("amendment did not take effect at expected_effective");
                }
                current_time = expected_effective;
            }
            Ok(())
        })();
        prop_assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn prop_overtaking_adoption_replaces_later_pending_charters(
        early_offset_days in 2u64..6u64,
        extra_days in 1u64..6u64,
        overtaken_level in 1u8..=4u8,
        overtaking_level in 1u8..=4u8,
    ) {
        let result: anyhow::Result<()> = (|| {
            let mut core = new_core()?;
            let first = core.prepare_first_charter(base_charter(1), BASE_T0, None)?;
            core.apply_charter_adopted(first, BASE_T0)?;

            let early_eff = BASE_T0 + early_offset_days * DAY_MS;
            let late_eff = early_eff + extra_days * DAY_MS;

            let later_pending = JournalEntry::CharterAdopted {
                charter: base_charter(overtaken_level),
                version: 2,
                effective_at_ms: late_eff,
                by: None,
                at_ms: Some(BASE_T0 + DAY_MS),
            };
            core.apply_charter_adopted(later_pending, BASE_T0 + DAY_MS)?;

            let overtaking = JournalEntry::CharterAdopted {
                charter: base_charter(overtaking_level),
                version: 3,
                effective_at_ms: early_eff,
                by: None,
                at_ms: Some(BASE_T0 + DAY_MS),
            };
            core.apply_charter_adopted(overtaking, BASE_T0 + DAY_MS)?;

            if core.charter_at(early_eff).appeal_levels != overtaking_level {
                anyhow::bail!("overtaking charter missing at early_eff");
            }
            if core.charter_at(late_eff).appeal_levels != overtaking_level {
                anyhow::bail!("overtaken charter resurfaced at late_eff");
            }
            if core.charter_at(late_eff + DAY_MS).appeal_levels != overtaking_level {
                anyhow::bail!("overtaken charter resurfaced after late_eff");
            }
            Ok(())
        })();
        prop_assert!(result.is_ok(), "{result:?}");
    }
}
