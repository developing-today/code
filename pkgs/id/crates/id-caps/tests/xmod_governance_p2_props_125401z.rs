//! Property-based tests for `id_caps::governance`.
//!
//! Covers `GovernanceScopes` lattice/bitset algebra, `from_bits` boundary
//! validation, attenuation monotonicity and `DELEGATE` gating, succession
//! non-implication, `from_names` / `from_role` invariants, and serde raw-bit
//! round-trips (including rejection of unknown bits during attenuation).

use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

const ALL_NAMED: [(&str, GovernanceScopes); 9] = [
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

fn arb_recognized_scopes() -> impl Strategy<Value = GovernanceScopes> {
    let max_bits = GovernanceScopes::all_recognized().bits();
    (0_u16..=max_bits).prop_filter_map("recognized bits only", GovernanceScopes::from_bits)
}

proptest! {
    #[test]
    fn from_bits_accepts_only_recognized_bitmasks(bits in any::<u16>()) {
        let recognized = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(bits);
        if bits & !recognized == 0 {
            let scopes = match parsed {
                Some(s) => s,
                None => return Err(TestCaseError::fail("expected Some for recognized bits")),
            };
            prop_assert_eq!(scopes.bits(), bits);
            prop_assert_eq!(scopes.implied(), scopes);
            prop_assert_eq!(scopes.is_successor(), scopes.contains(GovernanceScopes::SUCCEED));
            prop_assert_eq!(scopes.is_moderator(), scopes.contains(GovernanceScopes::MODERATION));
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn lattice_laws_hold_for_union_intersect_and_contains(
        a in arb_recognized_scopes(),
        b in arb_recognized_scopes(),
        c in arb_recognized_scopes(),
    ) {
        // Identity & idempotence.
        prop_assert_eq!(a.union(GovernanceScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(GovernanceScopes::all_recognized()), a);
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);

        // Commutativity & associativity.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));

        // Absorption & containment equivalence.
        prop_assert_eq!(a.union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(a.union(b)), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.contains(b), a.intersect(b) == b);
    }

    #[test]
    fn attenuate_only_narrows_requires_delegate_and_never_mints_succeed(
        holder in arb_recognized_scopes(),
        requested in arb_recognized_scopes(),
    ) {
        let result = holder.attenuate(requested);
        if holder.contains(GovernanceScopes::DELEGATE) && holder.contains(requested) {
            prop_assert_eq!(result, Some(requested));
            prop_assert!(holder.contains(requested));
            if !holder.is_successor() {
                prop_assert!(!requested.is_successor());
            }
        } else {
            prop_assert_eq!(result, None);
        }
    }

    #[test]
    fn succession_is_never_implied_without_explicit_succeed_bit(
        scopes in arb_recognized_scopes(),
    ) {
        let without_succeed = scopes.intersect(
            GovernanceScopes::from_bits(
                GovernanceScopes::all_recognized().bits() & !GovernanceScopes::SUCCEED.bits(),
            )
            .unwrap_or(GovernanceScopes::EMPTY),
        );
        prop_assert!(!without_succeed.implied().is_successor());
        prop_assert!(!without_succeed.implied().contains(GovernanceScopes::SUCCEED));
    }

    #[test]
    fn from_names_matches_exact_union_and_rejects_unknown_names(
        mask in 0_u16..(1_u16 << ALL_NAMED.len()),
        bad_name in "[A-Z][a-z_]{1,12}",
    ) {
        let mut names = Vec::new();
        let mut expected = GovernanceScopes::EMPTY;
        for (idx, (name, bit)) in ALL_NAMED.iter().enumerate() {
            if (mask & (1_u16 << idx)) != 0 {
                names.push(*name);
                expected = expected.union(*bit);
            }
        }
        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        // Duplicate entries are idempotent.
        if let Some(&first) = names.first() {
            names.push(first);
            prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));
        }

        // Adding any unknown/wrong-case name returns None.
        let mut with_bad = names;
        with_bad.push(bad_name.as_str());
        prop_assert_eq!(GovernanceScopes::from_names(with_bad), None);

        // No role preset grants SUCCEED.
        for role in GovernanceScopes::ROLES {
            if let Some(role_scopes) = GovernanceScopes::from_role(role) {
                prop_assert!(!role_scopes.is_successor());
            }
        }
    }

    #[test]
    fn serde_round_trips_bits_and_attenuate_refuses_unknown_deserialized_bits(
        raw_bits in any::<u16>(),
    ) {
        let serialized = format!("{raw_bits}");
        let deserialized: GovernanceScopes = match serde_json::from_str(&serialized) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(deserialized.bits(), raw_bits);
        let re_encoded = match serde_json::to_string(&deserialized) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        prop_assert_eq!(re_encoded, serialized);

        let all_recognized = GovernanceScopes::all_recognized().bits();
        if raw_bits & !all_recognized != 0 {
            let super_holder: GovernanceScopes =
                match serde_json::from_str(&format!("{}", raw_bits | GovernanceScopes::DELEGATE.bits())) {
                    Ok(s) => s,
                    Err(err) => return Err(TestCaseError::fail(format!("holder deserialize failed: {err}"))),
                };
            prop_assert_eq!(super_holder.attenuate(deserialized), None);
        }
    }
}
