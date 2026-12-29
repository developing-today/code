//! Property-based tests for `library_attach`, `world_limits`, and `cap_agreement`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T21:49:36Z
//! - Run (America/Chicago): 2026-12-24T15:49:36-06:00
//! - Seed: Gemini|2026-12-24T21:49:36Z|2026-12-24T15:49:36-06:00
//! - Slice: library_attach × world_limits × cap_agreement

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    InspectionError, SESSION_AGREEMENT_SCHEMA_VERSION, SessionAgreementError, SessionCapInspection,
    SessionCapabilityAgreement, remediate_shortfall,
};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant, ShortfallNode, ShortfallReason};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn library_version_parse_display_roundtrip_and_reject_invalid(
        major in 0u64..=10_000,
        minor in 0u64..=10_000,
        patch in 0u64..=10_000,
        bad in "[a-zA-Z][a-zA-Z0-9._-]{0,12}",
    ) {
        let v = LibraryVersion { major, minor, patch };
        let formatted = v.to_string();
        let Ok(parsed) = LibraryVersion::parse(&formatted) else {
            return Err(TestCaseError::fail("formatted LibraryVersion must parse"));
        };
        prop_assert_eq!(parsed, v);
        prop_assert!(LibraryVersion::parse(&bad).is_err());
        prop_assert!(LibraryVersion::parse("1.2.3.4").is_err());
    }

    #[test]
    fn library_attach_intersection_ceiling_and_tick_snapshot(
        major in 1u64..=5,
        minor in 0u64..=10,
        patch in 0u64..=10,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let ceiling = BTreeSet::from(["time.now".to_owned(), "chat.say".to_owned()]);
        let mut reg = AttachmentRegistry::new(ceiling, BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "npc".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: BTreeSet::from(["time.now".to_owned()]),
        });

        let ver = LibraryVersion { major, minor, patch };

        // Unauthorized actor is refused.
        let unauth = reg.attach(
            "stranger",
            "ent-1",
            LibraryOffer {
                library_id: "lib-a".to_owned(),
                version: ver,
                requirements: BTreeSet::from(["time.now".to_owned()]),
                declares_migration: false,
            },
        );
        prop_assert!(matches!(unauth, Err(AttachRefusal::NotAuthorized { .. })), "expected Err(AttachRefusal::NotAuthorized)");

        // Widening beyond (entity held ∩ world ceiling) is refused even for owner.
        let widen = reg.attach(
            "owner-1",
            "ent-1",
            LibraryOffer {
                library_id: "lib-a".to_owned(),
                version: ver,
                requirements: BTreeSet::from(["time.now".to_owned(), "chat.say".to_owned()]),
                declares_migration: false,
            },
        );
        prop_assert!(widen.is_err());

        // Footprint within intersection stages cleanly and takes effect on begin_tick.
        let ok = reg.attach(
            "owner-1",
            "ent-1",
            LibraryOffer {
                library_id: "lib-a".to_owned(),
                version: ver,
                requirements: BTreeSet::from(["time.now".to_owned()]),
                declares_migration: false,
            },
        );
        prop_assert!(ok.is_ok());
        prop_assert!(reg.attachment("ent-1", "lib-a").is_none());

        let snap = reg.begin_tick();
        prop_assert!(snap.is_attached("ent-1", "lib-a"));
        prop_assert_eq!(snap.resolve("ent-1", "lib-a").map(|a| a.version), Some(ver));

        // State write & read round-trips once attached.
        prop_assert!(reg.put_state("ent-1", "lib-a", payload.clone()).is_ok());
        prop_assert_eq!(reg.get_state("ent-1", "lib-a"), Some(payload.as_slice()));
    }

    #[test]
    fn world_memory_budget_accounting_and_bps_bounds(
        limit in 0u64..=10_000_000u64,
        charges in prop::collection::vec(0u64..=5_000_000u64, 1..=16),
        releases in prop::collection::vec(0u64..=5_000_000u64, 1..=8),
        entry_len in 0usize..=65_536usize,
    ) {
        prop_assert_eq!(
            journal_entry_charge(entry_len),
            (entry_len as u64).saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );

        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_hwm = 0u64;
        let mut expected_refusals = 0u64;

        for c in charges {
            let res = budget.try_charge(c);
            match expected_charged.checked_add(c) {
                Some(next) if next <= limit => {
                    prop_assert!(res.is_ok());
                    expected_charged = next;
                    expected_hwm = expected_hwm.max(expected_charged);
                }
                _ => {
                    let Err(refusal) = res else {
                        return Err(TestCaseError::fail("over-limit charge must be refused"));
                    };
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_bytes, limit);
                    prop_assert_eq!(refusal.charged_bytes, expected_charged);
                    prop_assert_eq!(refusal.requested_bytes, c);
                    let _ = refusal.deficit_bytes();
                }
            }
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hwm);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
        }

        for r in releases {
            budget.release(r);
            expected_charged = expected_charged.saturating_sub(r);
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hwm);
        }
    }

    #[test]
    fn cap_agreement_integrity_peer_match_and_live_inspection(
        world_id in "[a-z0-9_-]{1,20}",
        release_digest in "[0-9a-f]{8,32}",
        platform in "[a-z0-9_-]{1,20}",
        seq in 0u64..=100_000u64,
        digest in prop::array::uniform32(any::<u8>()),
        invocations in 1u64..=100u64,
    ) {
        let mut granted = BTreeMap::new();
        granted.insert(
            "time.now".to_owned(),
            NarrowedCapGrant {
                cap: "time.now".to_owned(),
                params: BTreeMap::new(),
            },
        );
        let outcome = EvalOutcome::Satisfied {
            granted,
            optional_status: Vec::new(),
            agreement_digest: digest,
        };

        // Empty world_id fails closed.
        let empty_err = SessionCapabilityAgreement::from_outcome(
            "   ",
            &release_digest,
            &platform,
            &outcome,
            Vec::new(),
            None,
            seq,
        );
        prop_assert_eq!(
            empty_err,
            Err(SessionAgreementError::EmptyField { field: "world_id" })
        );

        let Ok(agreement) = SessionCapabilityAgreement::from_outcome(
            world_id,
            release_digest,
            platform,
            &outcome,
            vec!["spec-b".to_owned(), "spec-a".to_owned(), "spec-a".to_owned()],
            Some(digest),
            seq,
        ) else {
            return Err(TestCaseError::fail("valid satisfied outcome must build agreement"));
        };
        prop_assert_eq!(agreement.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
        prop_assert!(agreement.verify_integrity().is_ok());
        prop_assert!(agreement.matches_peer(&agreement).is_ok());
        prop_assert_eq!(agreement.agreement_hash_hex().len(), 64);

        // Tampering with agreed_at_seq breaks integrity.
        let mut tampered = agreement.clone();
        tampered.agreed_at_seq = tampered.agreed_at_seq.wrapping_add(1);
        prop_assert!(tampered.verify_integrity().is_err());

        // Live inspection accepts granted capabilities and fails closed on ungranted ones.
        let ok_insp = SessionCapInspection {
            agreement: agreement.clone(),
            invocation_counts: BTreeMap::from([("time.now".to_owned(), invocations)]),
        };
        prop_assert!(ok_insp.verify().is_ok());

        let bad_insp = SessionCapInspection {
            agreement,
            invocation_counts: BTreeMap::from([("http.fetch".to_owned(), 1)]),
        };
        prop_assert!(matches!(
            bad_insp.verify(),
            Err(InspectionError::UngrantedCapabilityInvoked { .. })
        ), "expected Err(InspectionError::UngrantedCapabilityInvoked)");

        // Shortfall remediation always produces at least one hint for an atom.
        let atom = ShortfallNode::Atom {
            cap: "chat.say".to_owned(),
            param: None,
            reason: ShortfallReason::NotOfferedByClient,
            detail: "missing".to_owned(),
        };
        let hints = remediate_shortfall(&atom);
        prop_assert_eq!(hints.len(), 1);
    }
}
