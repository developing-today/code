//! Cross-module property tests for `world_powers` and `surface_host`.
//!
//! Telemetry: model=Gemini (generic), run_utc=2026-12-25T08:01:48Z,
//! run_chicago=2026-12-25T02:01:48-06:00,
//! seed=Gemini|2026-12-25T08:01:48Z|2026-12-25T02:01:48-06:00.

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, EditOp, SurfaceActor, SurfaceId, WorkSurfaces,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("valid WorldPowers bits", WorldPowers::from_bits)
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid WorldScopes bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn world_powers_boolean_algebra_and_wire_names_roundtrip(
        a in arb_powers(),
        b in arb_powers(),
        scopes in arb_scopes(),
    ) {
        // Union/intersect/difference lattice laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.difference(a), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.count() as usize, a.names().count());

        // Wire name round-trip.
        let names: Vec<&str> = a.names().collect();
        let parsed = WorldPowers::from_names(names.iter().copied());
        prop_assert_eq!(parsed, Some(a));
        if a.is_empty() {
            prop_assert!(a.to_string().is_empty());
        } else {
            let joined = a.to_string();
            let reparsed = WorldPowers::from_names(joined.split(','));
            prop_assert_eq!(reparsed, Some(a));
        }

        // Implied and effective powers.
        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
        prop_assert_eq!(
            implied.contains(WorldPowers::REVOKE.union(WorldPowers::BOOT).union(WorldPowers::MUTE)),
            scopes.is_moderator()
        );
        let eff = WorldPowers::effective(scopes, a);
        prop_assert!(eff.contains(implied));
        prop_assert!(eff.contains(a));
    }

    #[test]
    fn world_powers_unrecognized_bits_and_tag_routing(raw_bits in 0u16..=u16::MAX, tag in "[a-z0-9_-]{1,16}") {
        let valid_mask = WorldPowers::all_recognized().bits();
        let parsed = WorldPowers::from_bits(raw_bits);
        if raw_bits & !valid_mask == 0 {
            prop_assert!(parsed.is_some());
        } else {
            prop_assert!(parsed.is_none());
        }

        let needed = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(needed, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(needed, WorldPowers::TAG);
        }
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
    }

    #[test]
    fn surface_host_serializes_append_edits_and_abandonment(
        doc_name in "[a-z][a-z0-9_-]{1,12}",
        edits in prop::collection::vec("[a-z0-9 ]{1,24}", 1..=5),
        max_attempts in 1u32..=4,
        base_ts in 100u64..10_000,
    ) {
        prop_assert_eq!(EVENT_HOST_REFUSED, "surface.host.refused");

        let host = SurfaceHost::new(WorkSurfaces::new("arena"));
        prop_assert!(host.serializes());

        let owner = SurfaceActor::owner("owner-1");
        let registry = RoleRegistry::new("arena");
        let doc_id = SurfaceId::Document(doc_name.clone());

        let def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::new(),
        };
        let Ok(def_ver) = host.write(&owner, &doc_id, base_ts, |s| {
            s.define_document(&owner, def, base_ts)
        }) else {
            return Err(TestCaseError::fail("define_document should succeed for owner"));
        };
        prop_assert_eq!(def_ver, 1);

        let mut expected_rev = 0u64;
        for (idx, line) in edits.iter().enumerate() {
            let ts = base_ts.saturating_add((idx as u64).saturating_add(1));
            let text = format!("{line}\n");
            let outcome = match host.edit_with_retry(
                &registry,
                &owner,
                &doc_name,
                max_attempts,
                ts,
                |_view, _stale| Some(EditOp::Append { text: text.clone() }),
            ) {
                Ok(out) => out,
                Err(err) => return Err(TestCaseError::fail(format!("edit failed: {err:?}"))),
            };
            expected_rev = expected_rev.saturating_add(1);
            prop_assert!(outcome.is_edited());
            prop_assert!(!outcome.is_abandoned());
            prop_assert!(!outcome.had_conflicts());
            prop_assert_eq!(outcome.rejections(), 0);
            prop_assert_eq!(outcome.revision(), Some(expected_rev));
        }

        // Abandonment leaves revision unchanged.
        let abandon_ts = base_ts.saturating_add(100);
        let abandoned = match host.edit_with_retry(
            &registry,
            &owner,
            &doc_name,
            max_attempts,
            abandon_ts,
            |_view, _stale| None,
        ) {
            Ok(out) => out,
            Err(err) => return Err(TestCaseError::fail(format!("abandon failed: {err:?}"))),
        };
        prop_assert_eq!(&abandoned, &RetryOutcome::Abandoned { rejections: 0 });
        prop_assert!(abandoned.is_abandoned());
        prop_assert_eq!(abandoned.revision(), None);

        let surfaces = host.into_surfaces();
        prop_assert_eq!(surfaces.world(), "arena");
        prop_assert!(surfaces.revision() > expected_rev);
    }
}
