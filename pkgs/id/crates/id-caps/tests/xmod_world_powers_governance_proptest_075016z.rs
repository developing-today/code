//! Cross-module property-based tests for `world_powers` and `governance`
//! (`Refs #4403`, `Refs #25105`).
//!
//! Verifies `WorldPowers` bitmask lattice identities, wire-name round-trips,
//! legacy `WorldScopes::BUILDER`/`MODERATOR` implication rules, reserved
//! `MUTED_TAG` gating, and `GovernanceScopes` succession non-implication and
//! `DELEGATE`-gated attenuation monotonicity.

use id_caps::governance::GovernanceScopes;
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_powers_bitmask_lattice_names_and_tag_gating(
        raw_a in 0u16..=511u16,
        raw_b in 0u16..=511u16,
        invalid_high in 512u16..=u16::MAX,
        tag in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert!(WorldPowers::from_bits(invalid_high).is_none());

        let Some(a) = WorldPowers::from_bits(raw_a) else {
            prop_assert!(false, "valid bits {} rejected", raw_a);
            return Ok(());
        };
        let Some(b) = WorldPowers::from_bits(raw_b) else {
            prop_assert!(false, "valid bits {} rejected", raw_b);
            return Ok(());
        };

        prop_assert_eq!(a.bits(), raw_a);
        prop_assert_eq!(a.is_empty(), raw_a == 0);
        prop_assert_eq!(a.count(), raw_a.count_ones());

        // Wire-name round-trip.
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(names.len(), a.count() as usize);
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(WorldPowers::from_name("not_a_power"), None);

        // Display comma-joins names cleanly.
        let display = a.to_string();
        prop_assert_eq!(display, names.join(","));

        // Boolean lattice identities.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(WorldPowers::all_recognized()), a);

        // Tag gating: MUTED_TAG requires MUTE; any other tag requires TAG.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn world_powers_legacy_scope_implication_and_effective_union(
        raw_granted in 0u16..=511u16,
        has_builder in any::<bool>(),
        has_moderator in any::<bool>(),
    ) {
        let Some(granted) = WorldPowers::from_bits(raw_granted) else {
            return Ok(());
        };

        // Participant-only presets imply zero operator powers.
        prop_assert_eq!(WorldPowers::implied_by(WorldScopes::EMPTY), WorldPowers::EMPTY);
        prop_assert_eq!(WorldPowers::implied_by(WorldScopes::GUEST), WorldPowers::EMPTY);
        prop_assert_eq!(WorldPowers::implied_by(WorldScopes::ALL), WorldPowers::EMPTY);

        let mut scopes = WorldScopes::ALL;
        let mut expected_implied = WorldPowers::EMPTY;
        if has_builder {
            scopes = scopes.union(WorldScopes::BUILDER);
            expected_implied = expected_implied.union(WorldPowers::INSTALL);
        }
        if has_moderator {
            scopes = scopes.union(WorldScopes::MODERATOR);
            expected_implied = expected_implied
                .union(WorldPowers::REVOKE)
                .union(WorldPowers::BOOT)
                .union(WorldPowers::MUTE);
        }

        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied, expected_implied);
        prop_assert_eq!(
            WorldPowers::effective(scopes, granted),
            implied.union(granted)
        );
    }

    #[test]
    fn governance_scopes_never_imply_succeed_and_attenuate_monotonically(
        raw_holder in 0u16..=511u16,
        raw_req in 0u16..=511u16,
        invalid_high in 512u16..=u16::MAX,
    ) {
        prop_assert!(GovernanceScopes::from_bits(invalid_high).is_none());

        let Some(holder) = GovernanceScopes::from_bits(raw_holder) else {
            return Ok(());
        };
        let Some(req) = GovernanceScopes::from_bits(raw_req) else {
            return Ok(());
        };

        // Implication is the identity and never synthesizes SUCCEED.
        prop_assert_eq!(holder.implied(), holder);
        prop_assert_eq!(holder.is_successor(), holder.contains(GovernanceScopes::SUCCEED));
        if !holder.is_successor() {
            prop_assert!(!holder.implied().is_successor());
        }

        // Moderator role preset never carries SUCCEED, ADMIT, or EXPEL.
        let mod_role = GovernanceScopes::from_role("moderator");
        prop_assert_eq!(mod_role, Some(GovernanceScopes::MODERATION));
        if let Some(m) = mod_role {
            prop_assert!(m.is_moderator());
            prop_assert!(!m.is_successor());
            prop_assert!(!m.contains(GovernanceScopes::ADMIT));
            prop_assert!(!m.contains(GovernanceScopes::EXPEL));
        }
        prop_assert_eq!(GovernanceScopes::from_role("successor"), None);

        // Attenuation succeeds iff holder carries DELEGATE and contains requested.
        let attenuated = holder.attenuate(req);
        let should_succeed =
            holder.contains(GovernanceScopes::DELEGATE) && holder.contains(req);
        if should_succeed {
            prop_assert_eq!(attenuated, Some(req));
            if let Some(child) = attenuated {
                prop_assert!(holder.contains(child));
                if !holder.is_successor() {
                    prop_assert!(!child.is_successor());
                }
            }
        } else {
            prop_assert_eq!(attenuated, None);
        }

        // Known wire names parse cleanly; unknown names return None.
        let all_from_names = GovernanceScopes::from_names([
            "flag",
            "hide",
            "close_report",
            "decide_appeal",
            "revoke",
            "admit",
            "expel",
            "succeed",
            "delegate",
        ]);
        prop_assert_eq!(all_from_names, Some(GovernanceScopes::all_recognized()));
        prop_assert_eq!(GovernanceScopes::from_names(["flag", "unknown_action"]), None);
    }
}
