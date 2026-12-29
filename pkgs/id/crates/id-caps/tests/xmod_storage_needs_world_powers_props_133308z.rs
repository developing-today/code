//! Cross-module property-based tests for `storage_needs` and `world_powers`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:33:08Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:33:08-06:00
//! - Randomization seed: Gemini|2026-12-27T13:33:08Z|2026-12-27T07:33:08-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::storage_needs::{
    JournalOrdering, NeedKind, STORAGE_NEEDS_SCHEMA, storage_needs_from_app_toml,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn powers_strategy() -> impl Strategy<Value = WorldPowers> {
    let max_bits = WorldPowers::all_recognized().bits();
    (0u16..=max_bits).prop_map(|bits| WorldPowers::from_bits(bits).unwrap())
}

fn scopes_strategy() -> impl Strategy<Value = WorldScopes> {
    prop_oneof![
        Just(WorldScopes::JOIN),
        Just(WorldScopes::CHAT),
        Just(WorldScopes::BUILDER),
        Just(WorldScopes::MODERATOR),
        Just(WorldScopes::BUILDER.union(WorldScopes::MODERATOR)),
    ]
}

proptest! {
    #[test]
    fn need_kind_and_journal_ordering_parse_round_trip(_unit in Just(())) {
        prop_assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(
                kind.is_durable(),
                !matches!(kind, NeedKind::EphemeralSessionScratch)
            );
        }
        prop_assert_eq!(NeedKind::parse("nonexistent_kind"), None);

        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }
        prop_assert_eq!(JournalOrdering::parse("invalid_ordering"), None);
    }

    #[test]
    fn storage_needs_from_app_toml_enforces_ephemeral_and_blob_bounds(
        scratch_bytes in 1u64..=1_000_000u64,
        blob_total in 1u64..=10_000_000u64,
        blob_obj in 1u64..=10_000_000u64,
        scratch_required in any::<bool>(),
    ) {
        // Ephemeral-only manifest parses cleanly and reports is_ephemeral_only() == true.
        let eph_toml = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\nrequired = {scratch_required}\n"
        );
        let parsed = storage_needs_from_app_toml(&eph_toml).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert!(parsed.is_ephemeral_only());
        let reqs: BTreeSet<&str> = parsed.required().collect();
        prop_assert_eq!(reqs.contains("scratch"), scratch_required);

        // Zero max_bytes is always refused.
        let zero_toml = "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 0\n";
        prop_assert!(storage_needs_from_app_toml(zero_toml).is_err());

        // Blob quota succeeds iff max_object_bytes <= max_total_bytes.
        let blob_toml = format!(
            "[storage.needs.assets]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {blob_total}\nmax_object_bytes = {blob_obj}\naccess = \"private_world\"\nrange_read = true\n"
        );
        let blob_res = storage_needs_from_app_toml(&blob_toml);
        prop_assert_eq!(blob_res.is_ok(), blob_obj <= blob_total);
        if let Ok(needs) = blob_res {
            prop_assert!(!needs.is_ephemeral_only());
        }
    }

    #[test]
    fn world_powers_boolean_algebra_and_wire_names_round_trip(
        a in powers_strategy(),
        b in powers_strategy(),
        scopes in scopes_strategy(),
    ) {
        // Bit round-trip and unrecognized-bit rejection.
        prop_assert_eq!(WorldPowers::from_bits(a.bits()), Some(a));
        let invalid_bit = WorldPowers::all_recognized().bits() + 1;
        prop_assert_eq!(WorldPowers::from_bits(invalid_bit), None);

        // Boolean algebra laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.difference(a).is_empty());
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.intersect(b).count() <= a.count());

        // Wire names round-trip cleanly.
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(usize::try_from(a.count()).unwrap(), names.len());
        prop_assert_eq!(WorldPowers::from_names(names), Some(a));
        prop_assert_eq!(WorldPowers::from_name("not_a_real_power"), None);

        // Effective powers equal implied_by(scopes) union granted.
        let eff = WorldPowers::effective(scopes, a);
        prop_assert_eq!(eff, WorldPowers::implied_by(scopes).union(a));
        prop_assert!(eff.contains(a));
    }

    #[test]
    fn power_to_change_tag_guards_muted_tag(
        tag in "[a-z0-9_-]{1,20}",
    ) {
        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }
}
