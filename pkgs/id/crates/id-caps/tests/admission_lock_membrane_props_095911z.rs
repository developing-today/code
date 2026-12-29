//! Property-based tests for `admission_lock` and `membrane` invariants.
//!
//! Covers:
//! - `Verb` name round-trip bijection and non-empty scope mapping
//! - `decode_key_hex` 64-hex-char round-trip and malformed-input rejection
//! - `LockExpr` depth, node_count, boolean evaluation laws (`AllOf`, `AnyOf`, `Not`, `Const`), and `validate_lock` negation guard over `Scope`
//! - `Membrane` handle grant/derive tree accounting (`live_count + revoked_count == len`), cascading subtree revocation, idempotent re-revocation, and dead-parent derivation refusal
//! - Cross-module invariant: gating `Membrane::grant`/`derive` behind `admission_lock::evaluate`

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, scope_by_name,
    validate_lock,
};
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn to_hex_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn verb_name_round_trips_and_maps_to_scope(verb in arb_verb()) {
        let name = verb.name();
        prop_assert_eq!(Verb::from_name(name), Some(verb));
        prop_assert_eq!(format!("{verb}"), name);
        prop_assert!(!verb.scope().is_empty());
    }

    #[test]
    fn decode_key_hex_round_trips_valid_32_byte_keys_and_rejects_wrong_len(
        raw in any::<[u8; 32]>(),
        short in "[0-9a-f]{0,63}",
    ) {
        let hex = to_hex_32(&raw);
        prop_assert_eq!(decode_key_hex(&hex), Some(raw));
        prop_assert_eq!(decode_key_hex(&hex.to_ascii_uppercase()), Some(raw));
        prop_assert_eq!(decode_key_hex(&short), None);
    }

    #[test]
    fn lock_expr_boolean_identities_and_scope_negation_guard(
        role in "[a-z]{2,10}",
        has_role in any::<bool>(),
        tag in "[a-z]{2,10}",
        has_tag in any::<bool>(),
    ) {
        let mut facts = AdmissionFacts::default();
        if has_role {
            facts.roles.insert(role.clone());
        }
        if has_tag {
            facts.tags.insert(tag.clone());
        }

        // Empty AllOf passes; empty AnyOf fails.
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        // Conjunction and disjunction over Role and Tag match boolean logic.
        let e_all = LockExpr::AllOf(vec![LockExpr::Role(role.clone()), LockExpr::Tag(tag.clone())]);
        let e_any = LockExpr::AnyOf(vec![LockExpr::Role(role), LockExpr::Tag(tag)]);
        prop_assert_eq!(evaluate(&e_all, &facts, &NoLocks).admitted, has_role && has_tag);
        prop_assert_eq!(evaluate(&e_any, &facts, &NoLocks).admitted, has_role || has_tag);
        prop_assert_eq!(e_all.depth(), 2);
        prop_assert_eq!(e_all.node_count(), 3);
        prop_assert!(validate_lock(&e_all).is_ok());

        // Negating a subject-presented Scope atom is rejected by validate_lock.
        let bad = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert!(validate_lock(&bad).is_err());
        prop_assert!(scope_by_name("join").is_some());
    }

    #[test]
    fn membrane_cascading_revocation_preserves_counts_and_blocks_regrowth(
        boundaries in prop::collection::vec(arb_boundary(), 1..10),
        revoke_pos in 0usize..10usize,
    ) {
        let mut m = Membrane::new();
        let root = m.grant("world.info");
        prop_assert!(m.is_root(root));
        prop_assert_eq!(m.depth(root), Some(0));

        let mut chain = vec![root];
        let mut parent = root;
        for (idx, b) in boundaries.iter().enumerate() {
            let child = match m.derive(parent, *b, "chat.say") {
                Ok(h) => h,
                Err(e) => return Err(TestCaseError::fail(format!("derive failed: {e}"))),
            };
            prop_assert_eq!(m.parent(child), Some(parent));
            prop_assert_eq!(m.boundary(child), Some(*b));
            prop_assert_eq!(m.depth(child), Some(idx + 1));
            chain.push(child);
            parent = child;
        }

        prop_assert_eq!(m.len(), chain.len());
        prop_assert_eq!(m.live_count(), chain.len());
        prop_assert_eq!(m.revoked_count(), 0);

        let cut = revoke_pos % chain.len();
        let target = chain[cut];
        let invalidated = match m.revoke(target) {
            Ok(set) => set,
            Err(e) => return Err(TestCaseError::fail(format!("revoke failed: {e}"))),
        };
        let expected_revoked: BTreeSet<HandleId> = chain[cut..].iter().copied().collect();
        prop_assert_eq!(&invalidated, &expected_revoked);
        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());
        prop_assert_eq!(m.live_count(), cut);
        prop_assert_eq!(m.revoked_count(), chain.len() - cut);

        // Re-revoking an already revoked handle is idempotent (empty set).
        let second = match m.revoke(target) {
            Ok(set) => set,
            Err(e) => return Err(TestCaseError::fail(format!("second revoke failed: {e}"))),
        };
        prop_assert!(second.is_empty());

        // Deriving from a revoked handle is refused.
        prop_assert!(matches!(
            m.derive(target, Boundary::Embed, "chat.say"),
            Err(MembraneError::Revoked(h)) if h == target
        ), "expected Err(MembraneError::Revoked)");
    }

    #[test]
    fn admission_lock_gated_membrane_grants_only_admitted_capabilities(
        roles in prop::collection::vec("[a-z]{3,8}", 1..8),
        required_role in "[a-z]{3,8}",
        boundary in arb_boundary(),
    ) {
        let mut facts = AdmissionFacts::default();
        for r in &roles {
            facts.roles.insert(r.clone());
        }
        let lock = LockExpr::Role(required_role.clone());
        let decision = evaluate(&lock, &facts, &NoLocks);

        let mut membrane = Membrane::new();
        let root = membrane.grant("world.join");
        let granted = if decision.admitted {
            membrane.derive(root, boundary, "chat.say").ok()
        } else {
            None
        };

        let expected = roles.iter().any(|r| r == &required_role);
        prop_assert_eq!(granted.is_some(), expected);
        prop_assert_eq!(membrane.live_count(), 1 + usize::from(expected));
    }
}
