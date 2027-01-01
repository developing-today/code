//! Defensive offline-replay verification guards for `id_caps::world_powers`.
//!
//! Covers fail-closed bit/name decoding, monotonic attenuation via `intersect`,
//! legacy role-to-power implication boundaries, and reserved `MUTED_TAG` power
//! isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;

#[test]
fn unknown_bits_and_wire_names_fail_closed() {
    assert_eq!(WorldPowers::from_bits(0), Some(WorldPowers::EMPTY));
    assert_eq!(WorldPowers::from_bits(1 << 9), None);
    assert_eq!(WorldPowers::from_bits(1 << 15), None);
    assert_eq!(WorldPowers::from_bits(u16::MAX), None);

    assert_eq!(WorldPowers::from_name("unknown_power"), None);
    assert_eq!(WorldPowers::from_name("MUTE"), None);
    assert_eq!(WorldPowers::from_names(["mute", "bogus"]), None);
}

#[test]
fn attenuation_chain_intersect_never_escalates_powers() {
    let parent = WorldPowers::INSTALL
        .union(WorldPowers::MUTE)
        .union(WorldPowers::SEE_LOCKS);
    let child_request = WorldPowers::MUTE
        .union(WorldPowers::EDIT_LOCKS)
        .union(WorldPowers::QUOTA);

    let attenuated = parent.intersect(child_request);
    assert_eq!(attenuated, WorldPowers::MUTE);
    assert!(parent.contains(attenuated));
    assert!(!attenuated.contains(WorldPowers::EDIT_LOCKS));
    assert!(!attenuated.contains(WorldPowers::QUOTA));
    assert!(!attenuated.contains(WorldPowers::INSTALL));
}

#[test]
fn participant_all_scope_implies_no_operator_powers_and_roles_stay_bounded() {
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::ALL),
        WorldPowers::EMPTY
    );

    let builder_scopes = WorldScopes::from_role("builder").expect("builder role exists");
    let builder_powers = WorldPowers::implied_by(builder_scopes);
    assert_eq!(builder_powers, WorldPowers::INSTALL);
    assert!(!builder_powers.contains(WorldPowers::REVOKE));
    assert!(!builder_powers.contains(WorldPowers::EDIT_LOCKS));

    let mod_scopes = WorldScopes::from_role("moderator").expect("moderator role exists");
    let mod_powers = WorldPowers::implied_by(mod_scopes);
    assert_eq!(
        mod_powers,
        WorldPowers::REVOKE
            .union(WorldPowers::BOOT)
            .union(WorldPowers::MUTE)
    );
    assert!(!mod_powers.contains(WorldPowers::INSTALL));
    assert!(!mod_powers.contains(WorldPowers::EDIT_LOCKS));
    assert!(!mod_powers.contains(WorldPowers::TAG));
}

#[test]
fn reserved_muted_tag_requires_mute_not_generic_tag_power() {
    assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
    assert_eq!(power_to_change_tag("vip"), WorldPowers::TAG);
    assert_eq!(power_to_change_tag("muted_extra"), WorldPowers::TAG);
    assert_ne!(power_to_change_tag(MUTED_TAG), WorldPowers::TAG);
}
