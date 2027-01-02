//! Property-based tests for `id_caps::governance` (run `235308z`).
//!
//! Covers `GovernanceScopes` bitset lattice laws, `from_bits` boundary
//! validation, `attenuate` monotonicity and `DELEGATE` gating,
//! non-implication of `SUCCEED`, `from_names` wire parsing, and
//! `serde_json` raw-bit round-trips.

use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

fn arb_valid_scopes() -> impl Strategy<Value = GovernanceScopes> {
    let max_bits = GovernanceScopes::all_recognized().bits();
    (0u16..=max_bits).prop_filter_map("recognized bits", GovernanceScopes::from_bits)
}

proptest! {
    #[test]
    fn from_bits_accepts_iff_no_unknown_bits(bits in any::<u16>()) {
        let max_bits = GovernanceScopes::all_recognized().bits();
        let res = GovernanceScopes::from_bits(bits);
        if bits & !max_bits == 0 {
            prop_assert!(res.is_some());
            if let Some(s) = res {
                prop_assert_eq!(s.bits(), bits);
            }
        } else {
            prop_assert_eq!(res, None);
        }
    }

    #[test]
    fn lattice_laws_hold_for_valid_scopes(
        a in arb_valid_scopes(),
        b in arb_valid_scopes(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(GovernanceScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(GovernanceScopes::EMPTY), GovernanceScopes::EMPTY);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.is_successor(), a.contains(GovernanceScopes::SUCCEED));
        prop_assert_eq!(a.is_moderator(), a.contains(GovernanceScopes::MODERATION));
    }

    #[test]
    fn attenuation_requires_delegate_and_only_narrows(
        holder in arb_valid_scopes(),
        requested in arb_valid_scopes(),
    ) {
        let res = holder.attenuate(requested);
        let expected_ok = holder.contains(GovernanceScopes::DELEGATE) && holder.contains(requested);
        prop_assert_eq!(res.is_some(), expected_ok);
        if let Some(att) = res {
            prop_assert_eq!(att, requested);
            prop_assert!(holder.contains(att));
        }
    }

    #[test]
    fn succeed_is_never_implied_without_explicit_bit(s in arb_valid_scopes()) {
        let without_succeed = s.bits() & !GovernanceScopes::SUCCEED.bits();
        if let Some(stripped) = GovernanceScopes::from_bits(without_succeed) {
            prop_assert!(!stripped.implied().is_successor());
            prop_assert!(!stripped.implied().contains(GovernanceScopes::SUCCEED));
        }
    }

    #[test]
    fn from_names_accepts_subset_and_serde_roundtrips(
        s in arb_valid_scopes(),
        mask in prop::collection::vec(any::<bool>(), 9..=9),
    ) {
        let table = [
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
        let mut names = Vec::new();
        let mut expected = GovernanceScopes::EMPTY;
        for (keep, (name, bit)) in mask.into_iter().zip(table.into_iter()) {
            if keep {
                names.push(name);
                expected = expected.union(bit);
            }
        }
        prop_assert_eq!(GovernanceScopes::from_names(names), Some(expected));

        let encoded = serde_json::to_string(&s);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<GovernanceScopes, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(s));
        }
    }
}
