//! Property-based tests for `id_caps::world_scopes` and `id_caps::library_attach`.
//!
//! Covers `WorldScopes` lattice algebra (`union`, `intersect`, `difference`,
//! `attenuate`, `from_bits`/`bits`, `from_names`/`names`, `implied`,
//! `reads_chat`, `has_admin_authority`) and `LibraryVersion::parse` formatting,
//! ordering, and invalid-syntax rejection.

use id_caps::library_attach::LibraryVersion;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn scopes_strat() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn prop_world_scopes_boolean_lattice_and_attenuation(
        a in scopes_strat(),
        b in scopes_strat(),
        c in scopes_strat(),
    ) {
        // Bit round-trip for every recognized bitmask.
        prop_assert_eq!(WorldScopes::from_bits(a.bits()), Some(a));
        prop_assert_eq!(a.is_empty(), a == WorldScopes::EMPTY);

        // Commutativity and associativity of union & intersect.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));

        // Absorption and difference invariants.
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // Attenuation succeeds iff self holds DELEGATE, requested keeps
        // JOIN, and self's implied set contains requested, returning
        // requested (world_scopes.rs `attenuate`).
        let attenuable = a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b);
        match a.attenuate(b) {
            Some(att) => {
                prop_assert!(attenuable);
                prop_assert_eq!(att, b);
            }
            None => {
                prop_assert!(!attenuable);
            }
        }

        // Name round-trip for every scope set.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(a));

        // Admin authority and chat read helpers.
        prop_assert_eq!(a.has_admin_authority(), a.is_builder() || a.is_moderator());
        prop_assert_eq!(a.reads_chat(), a.contains(WorldScopes::CHAT) || a.contains(WorldScopes::HISTORY));
        prop_assert!(a.implied().contains(a));
    }

    #[test]
    fn prop_world_scopes_rejects_unrecognized_high_bit(
        low in 0u8..=WorldScopes::all_recognized().bits(),
    ) {
        let unrecognized = low | 0b1000_0000;
        prop_assert_eq!(WorldScopes::from_bits(unrecognized), None);
    }

    #[test]
    fn prop_library_version_parse_and_total_order(
        maj1 in 0u64..1_000,
        min1 in 0u64..1_000,
        pat1 in 0u64..1_000,
        maj2 in 0u64..1_000,
        min2 in 0u64..1_000,
        pat2 in 0u64..1_000,
    ) {
        let s1 = format!("{maj1}.{min1}.{pat1}");
        let v1 = LibraryVersion::parse(&s1).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(v1, LibraryVersion { major: maj1, minor: min1, patch: pat1 });

        let s_short = format!("{maj1}.{min1}");
        let v_short = LibraryVersion::parse(&s_short).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(v_short, LibraryVersion { major: maj1, minor: min1, patch: 0 });

        let s_maj = format!("{maj1}");
        let v_maj = LibraryVersion::parse(&s_maj).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(v_maj, LibraryVersion { major: maj1, minor: 0, patch: 0 });

        let v2 = LibraryVersion { major: maj2, minor: min2, patch: pat2 };
        prop_assert_eq!(v1.cmp(&v2), (maj1, min1, pat1).cmp(&(maj2, min2, pat2)));
    }
}

#[test]
fn world_scopes_roles_and_library_version_rejections() {
    for &role in WorldScopes::ROLES {
        assert!(WorldScopes::from_role(role).is_some());
    }
    assert!(WorldScopes::from_role("nonexistent-role").is_none());
    assert!(WorldScopes::from_names(["bogus"]).is_none());

    assert!(LibraryVersion::parse("").is_err());
    assert!(LibraryVersion::parse("1.2.3.4").is_err());
    assert!(LibraryVersion::parse("1..2").is_err());
    assert!(LibraryVersion::parse("v1.0.0").is_err());
    assert!(LibraryVersion::parse("1.2.3-alpha").is_err());
}
