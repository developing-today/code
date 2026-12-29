#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `world_caps::purity`, `agent_delegation`, and `lock_diff`
//! (`id-caps` audit batch `20261223-065912z`, Refs #4403, Refs #25105).

use id_caps::admission_lock::{DomainLocks, LockExpr, Verb};
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS,
};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_simple_lock() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        Just(LockExpr::AllOf(Vec::new())),
        Just(LockExpr::AnyOf(Vec::new())),
        "[a-z]{2,10}".prop_map(LockExpr::Role),
        "[a-z]{2,10}".prop_map(LockExpr::Tag),
    ]
}

proptest! {
    #[test]
    fn purity_level_wire_roundtrip_and_join_lattice(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        prop_assert_eq!(PurityLevel::from_wire_name(a.wire_name()), Some(a));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(b).ordinal(), a.ordinal().max(b.ordinal()));
        prop_assert_eq!(a.is_certified(), a != PurityLevel::UnscopedImpure);
        let legacy = a.to_legacy_class();
        prop_assert_eq!(legacy.is_pure(), legacy.impurity_kind().is_none());
    }

    #[test]
    fn unknown_provider_name_fails_closed_to_unscoped_impure(
        suffix in "[a-z0-9_]{3,20}",
    ) {
        let name = format!("unregistered_provider_{suffix}");
        prop_assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(&name),
            PurityLevel::UnscopedImpure
        );
        prop_assert!(!PROVIDER_REGISTRY.purity_for_name(&name).is_pure());
    }

    #[test]
    fn agent_id_hex_and_lifetime_bounds(bytes in any::<[u8; 32]>()) {
        let id = AgentId(bytes);
        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert!(MIN_LIFETIME_SECS > 0);
        prop_assert!(MIN_LIFETIME_SECS <= DEFAULT_LIFETIME_SECS);
        prop_assert!(DEFAULT_LIFETIME_SECS <= MAX_LIFETIME_SECS);
        prop_assert_eq!(DELEGATION_DEPTH, 1);
    }

    #[test]
    fn edge_scopes_parse_order_independent_and_rejects_incomplete(
        world in "[a-z][a-z0-9_-]{1,18}",
        role in "[a-z][a-z0-9_-]{1,18}",
        flip in any::<bool>(),
    ) {
        let raw = if flip {
            format!("role:{role} world:{world}")
        } else {
            format!("world:{world} role:{role}")
        };
        let parsed = EdgeScopes::parse(&raw).expect("valid world+role scopes must parse");
        prop_assert_eq!(parsed.world.as_str(), world.as_str());
        prop_assert_eq!(parsed.role.as_str(), role.as_str());

        let missing_role = EdgeScopes::parse(&format!("world:{world}"));
        prop_assert!(missing_role.is_err());
        if let Err(refusal) = missing_role {
            prop_assert!(!refusal.code().is_empty());
        }
    }

    #[test]
    fn lock_diff_reflexive_and_symmetric(
        verb in arb_verb(),
        lock_a in proptest::option::of(arb_simple_lock()),
        lock_b in proptest::option::of(arb_simple_lock()),
    ) {
        let mut before = DomainLocks::new();
        let mut after = DomainLocks::new();
        if let Some(la) = lock_a {
            before.insert(verb, la);
        }
        if let Some(lb) = lock_b {
            after.insert(verb, lb);
        }

        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert_eq!(assess_effect(&before, &before, verb, &[]), LockEffect::Neutral);

        let forward = diff_locks(&before, &after);
        let backward = diff_locks(&after, &before);
        prop_assert_eq!(forward.len(), backward.len());
        for (f, b) in forward.iter().zip(backward.iter()) {
            prop_assert_eq!(f.verb(), b.verb());
            match (f, b) {
                (LockChange::Added { .. }, LockChange::Removed { .. })
                | (LockChange::Removed { .. }, LockChange::Added { .. })
                | (LockChange::Changed { .. }, LockChange::Changed { .. }) => {}
                other => prop_assert!(false, "unexpected asymmetric pair: {other:?}"),
            }
        }

        let empty = DomainLocks::new();
        // Current contract: the empty conjunction simplifies to
        // LockExpr::Const(true).
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
    }
}
