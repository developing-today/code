//! Property-based tests for `id_caps::governance` (Run 213433z).
//!
//! Covers `GovernanceScopes` bit validation, boolean set algebra laws,
//! non-implication of `SUCCEED`, delegation attenuation monotonicity,
//! wire-name parsing, role presets, and serde round-trips.

use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

const WIRE_NAMES: [(&str, GovernanceScopes); 9] = [
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

fn valid_scope() -> impl Strategy<Value = GovernanceScopes> {
    (0u16..=GovernanceScopes::all_recognized().bits()).prop_filter_map(
        "valid recognized governance bits",
        GovernanceScopes::from_bits,
    )
}

proptest! {
    #[test]
    fn from_bits_accepts_only_recognized_mask_and_roundtrips(raw in any::<u16>()) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw);
        if raw & !all_bits == 0 {
            match parsed {
                Some(scope) => prop_assert_eq!(scope.bits(), raw),
                None => return Err(TestCaseError::fail("expected Some for recognized bitmask")),
            }
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn set_algebra_laws_and_non_implication_of_succeed(
        a in valid_scope(),
        b in valid_scope(),
        c in valid_scope(),
    ) {
        // Commutativity, associativity, idempotence.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);

        // Identity and absorbing elements.
        prop_assert_eq!(a.union(GovernanceScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(GovernanceScopes::EMPTY), GovernanceScopes::EMPTY);
        prop_assert_eq!(a.intersect(GovernanceScopes::all_recognized()), a);

        // Containment & non-implication.
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.implied().is_successor(), a.is_successor());
        prop_assert_eq!(a.is_moderator(), a.contains(GovernanceScopes::MODERATION));
    }

    #[test]
    fn attenuate_requires_delegate_and_never_widens_or_manufactures_succeed(
        holder in valid_scope(),
        requested in valid_scope(),
    ) {
        let result = holder.attenuate(requested);
        let allowed = holder.contains(GovernanceScopes::DELEGATE) && holder.contains(requested);

        if allowed {
            prop_assert_eq!(result, Some(requested));
            if let Some(out) = result {
                prop_assert!(holder.contains(out));
                if out.is_successor() {
                    prop_assert!(holder.is_successor());
                }
            }
        } else {
            prop_assert_eq!(result, None);
        }
    }

    #[test]
    fn from_names_matches_bit_union_and_rejects_unknown_names(
        indices in prop::collection::vec(0usize..9, 0..=16),
        bad_name in "[a-z_]{1,12}",
    ) {
        let names: Vec<&str> = indices.iter().map(|&i| WIRE_NAMES[i].0).collect();
        let expected = indices
            .iter()
            .fold(GovernanceScopes::EMPTY, |acc, &i| acc.union(WIRE_NAMES[i].1));
        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        prop_assume!(WIRE_NAMES.iter().all(|(known, _)| *known != bad_name.as_str()));
        let mut with_bad = names;
        with_bad.push(bad_name.as_str());
        prop_assert_eq!(GovernanceScopes::from_names(with_bad), None);
    }

    #[test]
    fn serde_roundtrip_and_role_presets_never_grant_succeed(
        scope in valid_scope(),
        unknown_role in "[a-z0-9_-]{1,16}",
    ) {
        let encoded = serde_json::to_string(&scope)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: GovernanceScopes = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, scope);

        for &role in GovernanceScopes::ROLES {
            let preset = GovernanceScopes::from_role(role);
            match preset {
                Some(p) => prop_assert!(!p.is_successor()),
                None => return Err(TestCaseError::fail(format!("role {role} returned None"))),
            }
        }

        prop_assume!(!GovernanceScopes::ROLES.contains(&unknown_role.as_str()));
        prop_assert_eq!(GovernanceScopes::from_role(&unknown_role), None);
    }
}
