//! `WANTS_PROTOCOL.md` vs `id_caps::governance` drift-check contract suite.
//!
//! Pins the public 9-bit `GovernanceScopes` vocabulary, wire names,
//! role presets, non-implication of `SUCCEED`, monotonic `DELEGATE`-gated
//! attenuation, and raw-bit `serde` / `from_bits` boundary (`Refs #20792`,
//! `Refs #20785`, `Refs #28216`).
//!
//! ABI drift-audit scope (Run 229, 2026-12-31T18:11:50Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `82fc60566434`.
//! This file is a pure Rust `id-caps` governance contract test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use id_caps::governance::GovernanceScopes;
use proptest::prelude::*;

const ALL_ACTIONS: [(GovernanceScopes, &str, u16); 9] = [
    (GovernanceScopes::FLAG, "flag", 0b0_0000_0001),
    (GovernanceScopes::HIDE, "hide", 0b0_0000_0010),
    (
        GovernanceScopes::CLOSE_REPORT,
        "close_report",
        0b0_0000_0100,
    ),
    (
        GovernanceScopes::DECIDE_APPEAL,
        "decide_appeal",
        0b0_0000_1000,
    ),
    (GovernanceScopes::REVOKE, "revoke", 0b0_0001_0000),
    (GovernanceScopes::ADMIT, "admit", 0b0_0010_0000),
    (GovernanceScopes::EXPEL, "expel", 0b0_0100_0000),
    (GovernanceScopes::SUCCEED, "succeed", 0b0_1000_0000),
    (GovernanceScopes::DELEGATE, "delegate", 0b1_0000_0000),
];

const RECOGNIZED_MASK: u16 = 0b1_1111_1111;

#[test]
fn bitmask_layout_presets_and_wire_names_contract() -> Result<(), String> {
    assert_eq!(GovernanceScopes::EMPTY.bits(), 0);
    assert_eq!(GovernanceScopes::all_recognized().bits(), RECOGNIZED_MASK);
    assert_eq!(
        GovernanceScopes::from_bits(0),
        Some(GovernanceScopes::EMPTY)
    );
    assert_eq!(
        GovernanceScopes::from_bits(RECOGNIZED_MASK),
        Some(GovernanceScopes::all_recognized())
    );

    // Every action has an exact single-bit mask, pairwise disjoint, and round-trips via from_names.
    let mut combined = GovernanceScopes::EMPTY;
    for (idx, &(scope, name, expected_bits)) in ALL_ACTIONS.iter().enumerate() {
        assert_eq!(scope.bits(), expected_bits);
        assert_eq!(expected_bits.count_ones(), 1);
        assert_eq!(GovernanceScopes::from_bits(expected_bits), Some(scope));
        assert_eq!(GovernanceScopes::from_names([name]), Some(scope));
        for &(other_scope, _, _) in &ALL_ACTIONS[(idx + 1)..] {
            assert_eq!(scope.intersect(other_scope), GovernanceScopes::EMPTY);
        }
        combined = combined.union(scope);
    }
    assert_eq!(combined, GovernanceScopes::all_recognized());

    // MODERATION preset is exactly actions 1..=5, excluding ADMIT, EXPEL, SUCCEED, DELEGATE.
    let expected_mod = GovernanceScopes::FLAG
        .union(GovernanceScopes::HIDE)
        .union(GovernanceScopes::CLOSE_REPORT)
        .union(GovernanceScopes::DECIDE_APPEAL)
        .union(GovernanceScopes::REVOKE);
    assert_eq!(GovernanceScopes::MODERATION, expected_mod);
    assert!(GovernanceScopes::MODERATION.is_moderator());
    assert!(!GovernanceScopes::MODERATION.is_successor());
    assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::ADMIT));
    assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::EXPEL));
    assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::SUCCEED));
    assert!(!GovernanceScopes::MODERATION.contains(GovernanceScopes::DELEGATE));

    // Role presets contract: only "moderator" is recognized, and no preset grants SUCCEED.
    assert_eq!(GovernanceScopes::ROLES, &["moderator"]);
    for &role in GovernanceScopes::ROLES {
        let Some(preset) = GovernanceScopes::from_role(role) else {
            return Err(format!(
                "GovernanceScopes::from_role({role:?}) returned None"
            ));
        };
        assert!(!preset.is_successor());
        assert!(!preset.implied().is_successor());
    }
    assert_eq!(
        GovernanceScopes::from_role("moderator"),
        Some(GovernanceScopes::MODERATION)
    );
    for invalid_role in [
        "",
        "MODERATOR",
        " moderator ",
        "admin",
        "owner",
        "successor",
    ] {
        assert_eq!(GovernanceScopes::from_role(invalid_role), None);
    }

    // Wire-name negative cases.
    let empty_names: [&str; 0] = [];
    assert_eq!(
        GovernanceScopes::from_names(empty_names),
        Some(GovernanceScopes::EMPTY)
    );
    for invalid_name in ["", "FLAG", " flag ", "close-report", "moderator", "unknown"] {
        assert_eq!(GovernanceScopes::from_names([invalid_name]), None);
    }
    Ok(())
}

#[test]
fn succession_non_implication_and_attenuation_firewall_contract() -> Result<(), String> {
    // No combination of the other 8 recognized bits implies SUCCEED.
    let all_except_succeed_bits = RECOGNIZED_MASK & !GovernanceScopes::SUCCEED.bits();
    let Some(all_except_succeed) = GovernanceScopes::from_bits(all_except_succeed_bits) else {
        return Err("all_except_succeed_bits unexpectedly rejected".to_owned());
    };
    assert!(!all_except_succeed.is_successor());
    assert!(!all_except_succeed.implied().is_successor());
    assert_eq!(all_except_succeed.implied(), all_except_succeed);

    // Attenuation requires DELEGATE and strictly refuses widening or minting SUCCEED.
    assert_eq!(
        all_except_succeed.attenuate(GovernanceScopes::SUCCEED),
        None
    );
    assert_eq!(
        all_except_succeed.attenuate(GovernanceScopes::MODERATION),
        Some(GovernanceScopes::MODERATION)
    );
    assert_eq!(
        GovernanceScopes::MODERATION.attenuate(GovernanceScopes::FLAG),
        None
    );
    assert_eq!(
        GovernanceScopes::EMPTY.attenuate(GovernanceScopes::EMPTY),
        None
    );
    assert_eq!(
        GovernanceScopes::DELEGATE.attenuate(GovernanceScopes::EMPTY),
        Some(GovernanceScopes::EMPTY)
    );

    // Serde raw-bit round-trip vs from_bits/attenuate firewall for unknown high bits.
    let high_bit: u16 = 0b10_0000_0000;
    assert_eq!(GovernanceScopes::from_bits(high_bit), None);
    assert_eq!(GovernanceScopes::from_bits(u16::MAX), None);

    let raw_holder_bits =
        GovernanceScopes::DELEGATE.bits() | GovernanceScopes::FLAG.bits() | high_bit;
    let holder: GovernanceScopes = serde_json::from_str(&format!("{raw_holder_bits}"))
        .map_err(|err| format!("deserialize raw holder bits failed: {err}"))?;
    assert_eq!(holder.bits(), raw_holder_bits);
    let requested_unknown: GovernanceScopes = serde_json::from_str(&format!("{high_bit}"))
        .map_err(|err| format!("deserialize raw unknown bit failed: {err}"))?;
    assert_eq!(holder.attenuate(requested_unknown), None);
    assert_eq!(
        holder.attenuate(GovernanceScopes::FLAG.union(requested_unknown)),
        None
    );
    assert_eq!(
        holder.attenuate(GovernanceScopes::FLAG),
        Some(GovernanceScopes::FLAG)
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_from_bits_roundtrip_and_high_bit_rejection(bits in any::<u16>()) {
        if bits & !RECOGNIZED_MASK == 0 {
            let Some(scopes) = GovernanceScopes::from_bits(bits) else {
                return Err(TestCaseError::fail("recognized bits rejected by from_bits"));
            };
            prop_assert_eq!(scopes.bits(), bits);
            prop_assert_eq!(scopes.implied(), scopes);
            prop_assert_eq!(scopes.is_successor(), (bits & GovernanceScopes::SUCCEED.bits()) != 0);
            prop_assert_eq!(
                scopes.is_moderator(),
                (bits & GovernanceScopes::MODERATION.bits()) == GovernanceScopes::MODERATION.bits()
            );
        } else {
            prop_assert_eq!(GovernanceScopes::from_bits(bits), None);
        }
    }

    #[test]
    fn prop_lattice_boolean_algebra_and_implied_identity(
        a_bits in 0_u16..=RECOGNIZED_MASK,
        b_bits in 0_u16..=RECOGNIZED_MASK,
        c_bits in 0_u16..=RECOGNIZED_MASK,
    ) {
        let Some(a) = GovernanceScopes::from_bits(a_bits) else {
            return Err(TestCaseError::fail("a_bits rejected"));
        };
        let Some(b) = GovernanceScopes::from_bits(b_bits) else {
            return Err(TestCaseError::fail("b_bits rejected"));
        };
        let Some(c) = GovernanceScopes::from_bits(c_bits) else {
            return Err(TestCaseError::fail("c_bits rejected"));
        };

        // Commutativity, idempotence, and associativity.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));

        // Absorption and identity/annihilator elements.
        prop_assert_eq!(a.union(GovernanceScopes::EMPTY), a);
        prop_assert_eq!(a.intersect(GovernanceScopes::EMPTY), GovernanceScopes::EMPTY);
        prop_assert_eq!(a.intersect(GovernanceScopes::all_recognized()), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));

        // No governance action implies another.
        prop_assert_eq!(a.implied(), a);
    }

    #[test]
    fn prop_attenuation_monotonicity_delegate_gate_and_no_succeed_escalation(
        holder_bits in 0_u16..=RECOGNIZED_MASK,
        req_bits in 0_u16..=RECOGNIZED_MASK,
    ) {
        let Some(holder) = GovernanceScopes::from_bits(holder_bits) else {
            return Err(TestCaseError::fail("holder_bits rejected"));
        };
        let Some(req) = GovernanceScopes::from_bits(req_bits) else {
            return Err(TestCaseError::fail("req_bits rejected"));
        };

        let result = holder.attenuate(req);
        let expected_ok = holder.contains(GovernanceScopes::DELEGATE) && holder.contains(req);
        if expected_ok {
            prop_assert_eq!(result, Some(req));
            if !holder.is_successor() {
                prop_assert!(!req.is_successor());
            }
        } else {
            prop_assert_eq!(result, None);
        }
    }

    #[test]
    fn prop_from_names_order_independence_idempotence_and_bit_equivalence(
        bits in 0_u16..=RECOGNIZED_MASK,
    ) {
        let mut names: Vec<&'static str> = ALL_ACTIONS
            .iter()
            .filter(|&&(scope, _, _)| (bits & scope.bits()) != 0)
            .map(|&(_, name, _)| name)
            .collect();
        let Some(expected) = GovernanceScopes::from_bits(bits) else {
            return Err(TestCaseError::fail("bits rejected"));
        };

        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        // Reversed order and duplicated names yield identical GovernanceScopes.
        names.reverse();
        let mut doubled = names.clone();
        doubled.extend(names.iter().copied());
        prop_assert_eq!(GovernanceScopes::from_names(names), Some(expected));
        prop_assert_eq!(GovernanceScopes::from_names(doubled), Some(expected));
    }

    #[test]
    fn prop_serde_raw_bits_roundtrip_and_unknown_bit_attenuation_firewall(
        recognized_bits in 0_u16..=RECOGNIZED_MASK,
        high_bits in 1_u16..=0b111_1111_u16,
    ) {
        let Some(scopes) = GovernanceScopes::from_bits(recognized_bits) else {
            return Err(TestCaseError::fail("recognized_bits rejected"));
        };
        let Ok(json) = serde_json::to_string(&scopes) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        prop_assert_eq!(&json, &format!("{recognized_bits}"));
        let Ok(decoded) = serde_json::from_str::<GovernanceScopes>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        prop_assert_eq!(decoded, scopes);

        // Even if a holder carries deserialized unknown high bits alongside DELEGATE,
        // attenuation refuses any request containing unknown high bits.
        let shifted_high = high_bits << 9;
        let polluted_holder_bits = recognized_bits | GovernanceScopes::DELEGATE.bits() | shifted_high;
        let Ok(polluted_holder) =
            serde_json::from_str::<GovernanceScopes>(&format!("{polluted_holder_bits}"))
        else {
            return Err(TestCaseError::fail("deserialize polluted_holder failed"));
        };
        let Ok(polluted_req) =
            serde_json::from_str::<GovernanceScopes>(&format!("{shifted_high}"))
        else {
            return Err(TestCaseError::fail("deserialize polluted_req failed"));
        };
        prop_assert_eq!(polluted_holder.attenuate(polluted_req), None);
        prop_assert_eq!(polluted_holder.attenuate(scopes), Some(scopes));
    }
}
