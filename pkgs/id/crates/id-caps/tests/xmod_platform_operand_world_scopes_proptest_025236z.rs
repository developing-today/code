//! Property-based tests for `world_scopes` Boolean-lattice invariants
//! and `platform_operand` degradation/refusal structure invariants.
//!
//! Covers:
//! - `WorldScopes::from_bits` exact recognition mask vs unrecognized high bits.
//! - Boolean lattice laws (`union`, `intersect`, `difference`, `contains`).
//! - `WorldScopes::attenuate` strict non-widening semantics.
//! - `WorldScopes::names` / `from_names` round-trip bijection and `reads_chat` / role predicates.
//! - `platform_operand` (`Absence`, `Degraded`, `Fallback`, `RequiredAbsent`) equality & formatting.

use id_caps::platform_operand::{Absence, Degraded, Fallback, RequiredAbsent};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    let mask = WorldScopes::all_recognized().bits();
    (0_u8..=mask).prop_filter_map("valid recognized scope bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn world_scopes_from_bits_accepts_only_recognized_bits(raw in any::<u8>()) {
        let mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);
        if raw & !mask == 0 {
            let Some(s) = parsed else {
                return Err(TestCaseError::fail(format!("expected valid bits for {raw:#010b}")));
            };
            prop_assert_eq!(s.bits(), raw);
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn world_scopes_boolean_lattice_and_difference_laws(
        a in arb_scopes(),
        b in arb_scopes(),
        c in arb_scopes(),
    ) {
        // Commutativity, associativity, idempotency
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);

        // Absorption & difference disjointness
        prop_assert_eq!(a.union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(a.union(b)), a);
        let diff = a.difference(b);
        prop_assert!(diff.intersect(b).is_empty());
        prop_assert_eq!(diff.union(a.intersect(b)), a);

        // Containment partial order
        prop_assert!(a.contains(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
    }

    #[test]
    fn world_scopes_attenuate_never_widens_and_names_roundtrip(
        parent in arb_scopes(),
        requested in arb_scopes(),
    ) {
        // Current production contract (world_scopes.rs `attenuate`):
        // `Some(requested)` iff the parent holds DELEGATE, `requested`
        // keeps JOIN, and `requested` is a subset of the parent's
        // *implied* set (CHAT implies HISTORY, so a CHAT parent may
        // delegate HISTORY even though it does not literally contain it).
        let att = parent.attenuate(requested);
        let expected_att = if parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested)
        {
            Some(requested)
        } else {
            None
        };
        prop_assert_eq!(att, expected_att);
        // Never widens beyond the implied parent set.
        if let Some(granted) = att {
            prop_assert!(parent.implied().contains(granted));
            prop_assert!(granted.contains(WorldScopes::JOIN));
        }

        let names: Vec<&'static str> = parent.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(parent));
        prop_assert_eq!(
            parent.reads_chat(),
            parent.contains(WorldScopes::CHAT) || parent.contains(WorldScopes::HISTORY)
        );
        prop_assert_eq!(parent.is_builder(), parent.contains(WorldScopes::BUILDER));
        prop_assert_eq!(parent.is_moderator(), parent.contains(WorldScopes::MODERATOR));
    }

    #[test]
    fn platform_operand_degraded_and_required_absent_preserve_metadata(
        platform in "[a-z][a-z0-9_-]{1,14}",
        component in "[a-z][a-z0-9_-]{1,14}",
        missing_caps in prop::collection::vec("[a-z]{2,8}\\.[a-z]{2,8}", 1..5),
        refuse in any::<bool>(),
    ) {
        let fb = if refuse {
            Fallback::Refuse
        } else {
            Fallback::Unspecialized
        };
        prop_assert_eq!(fb == Fallback::Refuse, refuse);

        let d1 = Degraded {
            component: component.clone(),
            why: Absence::MissingComponent,
        };
        let d2 = Degraded {
            component: component.clone(),
            why: Absence::MissingCapabilities(missing_caps.clone()),
        };
        prop_assert_ne!(&d1, &d2);

        let req_absent = RequiredAbsent {
            platform: platform.clone(),
            missing: vec![d1, d2],
        };
        prop_assert_eq!(req_absent.platform, platform);
        prop_assert_eq!(req_absent.missing.len(), 2);
        prop_assert_eq!(req_absent.missing[0].component.clone(), component);
    }
}
