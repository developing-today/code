//! Property-based tests for `account_quota` and `library_attach` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T22:32:35Z / 2026-12-27T16:32:35-06:00
//! - Seed: Gemini|2026-12-27T22:32:35Z|2026-12-27T16:32:35-06:00
//! - Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, LibraryOffer, LibraryVersion,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_validate_requires_all_positive_fields(
        max_worlds in 0u32..=64u32,
        max_storage_bytes in 0u64..=10_000u64,
        max_fuel_per_second in 0u64..=10_000u64,
    ) {
        let q = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let all_pos = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(q.validate().is_ok(), all_pos);
    }

    #[test]
    fn fuel_rate_budget_enforces_window_and_rolls_over(
        limit in 1u64..=10_000u64,
        first in 0u64..=12_000u64,
        second in 0u64..=12_000u64,
    ) {
        let t0 = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.remaining_at(t0), limit);

        let admit1 = budget.would_admit(t0, first);
        let res1 = budget.try_charge(t0, first);
        prop_assert_eq!(res1.is_ok(), admit1);

        if let Err(refusal) = res1 {
            prop_assert_eq!(refusal.remaining_in_window(), limit);
            prop_assert_eq!(refusal.deficit(), first.saturating_sub(limit));
            prop_assert!(refusal.exceeds_limit_alone());
            prop_assert_eq!(budget.charged_in_window(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        } else {
            prop_assert_eq!(budget.charged_in_window(), first);
            prop_assert_eq!(budget.remaining_in_window(), limit - first);
        }

        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
        let res2 = budget.try_charge(t1, second);
        prop_assert_eq!(res2.is_ok(), second <= limit);
    }

    #[test]
    fn library_version_parses_semver_triples_and_rejects_bad(
        major in 0u64..=100u64,
        minor in 0u64..=100u64,
        patch in 0u64..=100u64,
    ) {
        let text = format!("{major}.{minor}.{patch}");
        let parsed = LibraryVersion::parse(&text)
            .map_err(|e| TestCaseError::fail(format!("parse failed: {e}")))?;
        prop_assert_eq!(parsed.to_string(), text);
        prop_assert!(LibraryVersion::parse("not-a-version").is_err());
        // Current contract (library_attach.rs): parse accepts
        // MAJOR[.MINOR[.PATCH]] with missing components defaulting to 0,
        // so "1.2" is 1.2.0 rather than an error; extra components and
        // empty components are still refused.
        prop_assert_eq!(
            LibraryVersion::parse("1.2").map(|v| v.to_string()),
            Ok("1.2.0".to_owned())
        );
        prop_assert!(LibraryVersion::parse("1.2.3.4").is_err());
        prop_assert!(LibraryVersion::parse("1..3").is_err());
        prop_assert!(LibraryVersion::parse("").is_err());
    }

    #[test]
    fn library_attach_enforces_auth_ceiling_and_composes_with_fuel_budget(
        major in 1u64..=10u64,
        fuel_limit in 10u64..=200u64,
        attach_cost in 1u64..=250u64,
        is_authorized in any::<bool>(),
    ) {
        let ceiling: BTreeSet<String> = ["chat.say".to_owned(), "records.read".to_owned()]
            .into_iter()
            .collect();
        let mut attach_capable: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        attach_capable.insert(
            "genre".to_owned(),
            ["author-a".to_owned()].into_iter().collect(),
        );
        let mut reg = AttachmentRegistry::new(ceiling, attach_capable);
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: ["chat.say".to_owned(), "records.read".to_owned()]
                .into_iter()
                .collect(),
        });

        let version = LibraryVersion::parse(&format!("{major}.0.0"))
            .map_err(|e| TestCaseError::fail(format!("version parse failed: {e}")))?;
        let offer = LibraryOffer {
            library_id: "lib-1".to_owned(),
            version,
            requirements: ["chat.say".to_owned()].into_iter().collect(),
            declares_migration: false,
        };

        let actor = if is_authorized { "author-a" } else { "intruder" };
        let mut fuel = FuelRateBudget::new(fuel_limit);
        let now = Instant::now();

        if fuel.try_charge(now, attach_cost).is_ok() {
            let res = reg.attach(actor, "ent-1", offer);
            if is_authorized {
                prop_assert!(res.is_ok());
                let snap = reg.begin_tick();
                prop_assert!(snap.is_attached("ent-1", "lib-1"));
            } else {
                prop_assert!(matches!(res, Err(AttachRefusal::NotAuthorized { .. })), "expected Err(AttachRefusal::NotAuthorized)");
                let snap = reg.begin_tick();
                prop_assert!(!snap.is_attached("ent-1", "lib-1"));
            }
        } else {
            let snap = reg.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "lib-1"));
        }
    }
}
