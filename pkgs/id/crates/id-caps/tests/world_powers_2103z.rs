//! Integration tests for `id_caps::world_powers` (#21488): bitset uniqueness,
//! unknown-bit rejection, legacy role implication (`builder`/`moderator`),
//! monotonic attenuation via `intersect`, wire name round-trips, and tag routing.

use anyhow::Result;
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;

#[test]
fn bits_are_disjoint_and_unknown_high_bits_are_rejected() {
    let mut mask = 0_u16;
    for (_, power) in WorldPowers::NAMED {
        assert_eq!(power.bits().count_ones(), 1);
        assert_eq!(mask & power.bits(), 0);
        mask |= power.bits();
    }
    let all = WorldPowers::all_recognized();
    assert_eq!(mask, all.bits());
    assert_eq!(all.count(), WorldPowers::NAMED.len() as u32);
    assert!(WorldPowers::EMPTY.is_empty());
    assert_eq!(WorldPowers::EMPTY.count(), 0);

    assert_eq!(WorldPowers::from_bits(0), Some(WorldPowers::EMPTY));
    assert_eq!(WorldPowers::from_bits(all.bits()), Some(all));
    assert_eq!(WorldPowers::from_bits(1 << 9), None);
    assert_eq!(WorldPowers::from_bits(1 << 15), None);
    assert_eq!(WorldPowers::from_bits(u16::MAX), None);
}

#[test]
fn legacy_scope_implication_and_monotonic_attenuation() -> Result<()> {
    // Participant scopes imply zero operator powers.
    assert_eq!(
        WorldPowers::implied_by(WorldScopes::ALL),
        WorldPowers::EMPTY
    );

    let builder =
        WorldScopes::from_role("builder").ok_or_else(|| anyhow::anyhow!("missing builder role"))?;
    let moderator = WorldScopes::from_role("moderator")
        .ok_or_else(|| anyhow::anyhow!("missing moderator role"))?;

    assert_eq!(WorldPowers::implied_by(builder), WorldPowers::INSTALL);
    let mod_powers = WorldPowers::implied_by(moderator);
    assert_eq!(
        mod_powers,
        WorldPowers::REVOKE
            .union(WorldPowers::BOOT)
            .union(WorldPowers::MUTE)
    );
    assert!(!mod_powers.contains(WorldPowers::TAG));
    assert!(!mod_powers.contains(WorldPowers::EDIT_LOCKS));
    assert!(!mod_powers.contains(WorldPowers::SEE_LOCKS));
    assert!(!mod_powers.contains(WorldPowers::ZONE));
    assert!(!mod_powers.contains(WorldPowers::QUOTA));

    // Effective powers union implied and directly granted powers; intersect strictly narrows.
    let eff = WorldPowers::effective(builder, WorldPowers::SEE_LOCKS.union(WorldPowers::ZONE));
    assert_eq!(eff.count(), 3);
    assert!(eff.contains(WorldPowers::INSTALL));
    assert!(eff.contains(WorldPowers::SEE_LOCKS));
    assert!(eff.contains(WorldPowers::ZONE));

    let ceiling = WorldPowers::SEE_LOCKS.union(WorldPowers::QUOTA);
    let attenuated = eff.intersect(ceiling);
    assert_eq!(attenuated, WorldPowers::SEE_LOCKS);
    assert_eq!(
        eff.difference(WorldPowers::ZONE),
        WorldPowers::INSTALL.union(WorldPowers::SEE_LOCKS)
    );
    Ok(())
}

#[test]
fn wire_names_serde_bits_and_tag_power_routing() -> Result<()> {
    // Names round-trip in canonical bit order regardless of input order.
    let parsed = WorldPowers::from_names(["quota", "install", "edit_locks"])
        .ok_or_else(|| anyhow::anyhow!("valid power names must parse"))?;
    let ordered: Vec<&str> = parsed.names().collect();
    assert_eq!(ordered, vec!["install", "edit_locks", "quota"]);
    assert_eq!(parsed.to_string(), "install,edit_locks,quota");
    assert_eq!(WorldPowers::EMPTY.to_string(), "");

    // Unknown or uppercase names are rejected.
    assert_eq!(WorldPowers::from_name("INSTALL"), None);
    assert_eq!(WorldPowers::from_name("root"), None);
    assert_eq!(WorldPowers::from_names(["install", "unknown"]), None);
    assert_eq!(
        WorldPowers::from_names(std::iter::empty::<&str>()),
        Some(WorldPowers::EMPTY)
    );

    // Serde round-trips raw u16 bits faithfully.
    let json = serde_json::to_string(&parsed)?;
    let decoded: WorldPowers = serde_json::from_str(&json)?;
    assert_eq!(decoded, parsed);
    assert_eq!(decoded.bits(), parsed.bits());

    // Reserved muted tag requires MUTE; all other tags require TAG.
    assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
    assert_eq!(power_to_change_tag("muted-user"), WorldPowers::TAG);
    assert_eq!(power_to_change_tag("verified"), WorldPowers::TAG);
    Ok(())
}
