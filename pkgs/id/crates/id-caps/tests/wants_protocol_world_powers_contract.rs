//! Contract tests locking the `world_powers` granular operator-power vocabulary
//! against `WANTS_PROTOCOL.md` (`pkgs/id/crates/id-caps`).
//!
//! Covers:
//! - Exact 9-bit `WorldPowers::NAMED` wire vocabulary, bit-order disjointness,
//!   and `all_recognized()` coverage (`(1 << 9) - 1 == 511`).
//! - Fail-closed `WorldPowers::from_bits` rejection of all unknown high bits
//!   (`bits >= 512`).
//! - Legacy `WorldScopes` back-compatibility (`implied_by`: `BUILDER -> INSTALL`,
//!   `MODERATOR -> REVOKE | BOOT | MUTE`, all participant scopes -> `EMPTY`)
//!   and `effective` union semantics.
//! - Reserved `MUTED_TAG = "muted"` routing in `power_to_change_tag` (`MUTE` vs
//!   `TAG`, exact case/whitespace sensitivity).
//! - Wire-name round-trip (`from_names`, `names`, `Display`) and serde raw-bit
//!   round-trip for all recognized bitsets.
//! - `proptest!` algebraic lattice laws for `union`, `intersect` (attenuation
//!   never widens), `contains`, `from_bits`, and `from_names` round-tripping.

use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

#[test]
fn named_powers_match_exact_nine_bit_wire_table() {
    assert_eq!(WorldPowers::NAMED.len(), 9);
    let expected = [
        ("install", WorldPowers::INSTALL, 1u16 << 0),
        ("revoke", WorldPowers::REVOKE, 1u16 << 1),
        ("boot", WorldPowers::BOOT, 1u16 << 2),
        ("mute", WorldPowers::MUTE, 1u16 << 3),
        ("tag", WorldPowers::TAG, 1u16 << 4),
        ("edit_locks", WorldPowers::EDIT_LOCKS, 1u16 << 5),
        ("see_locks", WorldPowers::SEE_LOCKS, 1u16 << 6),
        ("zone", WorldPowers::ZONE, 1u16 << 7),
        ("quota", WorldPowers::QUOTA, 1u16 << 8),
    ];
    let mut mask = 0u16;
    for ((wire_name, power), (exp_name, exp_power, exp_bit)) in
        WorldPowers::NAMED.iter().zip(expected.iter())
    {
        assert_eq!(wire_name, exp_name);
        assert_eq!(power, exp_power);
        assert_eq!(power.bits(), *exp_bit);
        assert_eq!(power.bits().count_ones(), 1);
        assert_eq!(mask & power.bits(), 0);
        mask |= power.bits();
    }
    assert_eq!(mask, 0x01FF);
    assert_eq!(WorldPowers::all_recognized().bits(), mask);
    assert_eq!(WorldPowers::EMPTY.bits(), 0);
    assert!(WorldPowers::EMPTY.is_empty());
    assert_eq!(WorldPowers::default(), WorldPowers::EMPTY);
}

#[test]
fn legacy_world_scopes_imply_only_documented_admin_powers() {
    // Participant roles never imply any operator power.
    for role in ["spectator", "observer", "player", "guest", "delegator"] {
        let scopes = WorldScopes::from_role(role);
        assert!(scopes.is_some());
        if let Some(s) = scopes {
            assert_eq!(WorldPowers::implied_by(s), WorldPowers::EMPTY);
        }
    }
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::ALL),
        WorldPowers::EMPTY
    );
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::GUEST),
        WorldPowers::EMPTY
    );
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::EMPTY),
        WorldPowers::EMPTY
    );

    // BUILDER implies INSTALL only.
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::BUILDER),
        WorldPowers::INSTALL
    );
    // MODERATOR implies REVOKE | BOOT | MUTE only (never TAG, EDIT_LOCKS, SEE_LOCKS, ZONE, QUOTA).
    let mod_expected = WorldPowers::REVOKE
        .union(WorldPowers::BOOT)
        .union(WorldPowers::MUTE);
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::MODERATOR),
        mod_expected
    );
    assert!(!mod_expected.contains(WorldPowers::TAG));
    assert!(!mod_expected.contains(WorldPowers::EDIT_LOCKS));
    assert!(!mod_expected.contains(WorldPowers::SEE_LOCKS));
    assert!(!mod_expected.contains(WorldPowers::ZONE));
    assert!(!mod_expected.contains(WorldPowers::QUOTA));

    // Combined BUILDER + MODERATOR implies exact union.
    let both = WorldScopes::all_recognized();
    assert_eq!(
        WorldPowers::implied_by(both),
        WorldPowers::INSTALL.union(mod_expected)
    );
}

#[test]
fn effective_unions_implied_and_granted_powers_and_intersect_attenuates() {
    let eff = WorldPowers::effective(WorldScopes::BUILDER, WorldPowers::SEE_LOCKS);
    assert_eq!(eff, WorldPowers::INSTALL.union(WorldPowers::SEE_LOCKS));
    assert!(eff.contains(WorldPowers::INSTALL));
    assert!(eff.contains(WorldPowers::SEE_LOCKS));
    assert!(!eff.contains(WorldPowers::EDIT_LOCKS));

    // Intersecting with a narrower ceiling attenuates without widening.
    let narrowed = eff.intersect(WorldPowers::SEE_LOCKS.union(WorldPowers::QUOTA));
    assert_eq!(narrowed, WorldPowers::SEE_LOCKS);
    assert!(!narrowed.contains(WorldPowers::QUOTA));
}

#[test]
fn muted_tag_routing_is_exact_and_case_sensitive() {
    assert_eq!(MUTED_TAG, "muted");
    assert_eq!(power_to_change_tag("muted"), WorldPowers::MUTE);
    for other in ["", "MUTED", "Muted", " muted", "muted ", "vip", "banned"] {
        assert_eq!(power_to_change_tag(other), WorldPowers::TAG);
    }
}

#[test]
fn from_names_and_display_reject_unknown_and_deduplicate_known() {
    assert_eq!(
        WorldPowers::from_names(std::iter::empty()),
        Some(WorldPowers::EMPTY)
    );
    assert_eq!(format!("{}", WorldPowers::EMPTY), "");

    let dup = WorldPowers::from_names(["quota", "mute", "quota", "install"]);
    let expected = WorldPowers::INSTALL
        .union(WorldPowers::MUTE)
        .union(WorldPowers::QUOTA);
    assert_eq!(dup, Some(expected));
    assert_eq!(format!("{expected}"), "install,mute,quota");

    // Any unknown name fails closed.
    for bad in ["root", "admin", "MUTE", "edit-locks", ""] {
        assert_eq!(WorldPowers::from_names(["mute", bad]), None);
    }
}

#[test]
fn serde_round_trips_every_valid_bitmask_boundary() -> Result<(), String> {
    for bits in [0u16, 1, 96, 0x01FF] {
        let Some(p) = WorldPowers::from_bits(bits) else {
            return Err(format!("expected valid bits {bits}"));
        };
        let encoded = serde_json::to_string(&p).map_err(|err| format!("{err}"))?;
        assert_eq!(encoded, format!("{bits}"));
        let decoded: WorldPowers =
            serde_json::from_str(&encoded).map_err(|err| format!("{err}"))?;
        assert_eq!(decoded, p);
    }
    Ok(())
}

proptest! {
    #[test]
    fn from_bits_accepts_only_recognized_nine_bit_masks(raw in any::<u16>()) {
        let recognized = WorldPowers::all_recognized().bits();
        let parsed = WorldPowers::from_bits(raw);
        if raw & !recognized == 0 {
            prop_assert_eq!(parsed.map(WorldPowers::bits), Some(raw));
            if let Some(p) = parsed {
                let names: Vec<&str> = p.names().collect();
                prop_assert_eq!(WorldPowers::from_names(names), Some(p));
            }
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn attenuation_intersect_never_widens_and_forms_lattice(
        a_raw in 0u16..=0x01FFu16,
        b_raw in 0u16..=0x01FFu16,
    ) {
        if let (Some(a), Some(b)) = (WorldPowers::from_bits(a_raw), WorldPowers::from_bits(b_raw)) {
            let inter = a.intersect(b);
            let uni = a.union(b);
            prop_assert!(a.contains(inter));
            prop_assert!(b.contains(inter));
            prop_assert!(uni.contains(a));
            prop_assert!(uni.contains(b));
            prop_assert_eq!(a.intersect(WorldPowers::all_recognized()), a);
            prop_assert_eq!(a.intersect(WorldPowers::EMPTY), WorldPowers::EMPTY);
            prop_assert_eq!(a.union(WorldPowers::EMPTY), a);
            prop_assert_eq!(a.intersect(b), b.intersect(a));
            prop_assert_eq!(a.union(b), b.union(a));
        }
    }
}
