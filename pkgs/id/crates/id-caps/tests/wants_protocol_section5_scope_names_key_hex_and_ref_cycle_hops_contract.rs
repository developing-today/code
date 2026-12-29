//! Contract tests for `WANTS_PROTOCOL.md` §5 ("Admission locks" — §5.1 & §5.2):
//! - `scope_by_name` exact 7 lowercase scope names and `lock.unknown_scope` refusal
//! - `decode_key_hex` case-insensitive 64-hex decoding and `lock.bad_key` refusal
//! - `validate_references` self-cycle (`lock.cycle`), missing-target allowance with `any-of` fallback,
//!   and `MAX_INDIRECT_HOPS` (4) vs 5-hop (`lock.too_many_hops`) boundaries
//!
//! Refs #2341, #31813.

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, LockResolver, MAX_INDIRECT_HOPS, NoLocks, Verb,
    decode_key_hex, evaluate, scope_by_name, validate_lock, validate_references,
};
use id_caps::world_scopes::WorldScopes;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct MapResolver(BTreeMap<LockRef, LockExpr>);

impl LockResolver for MapResolver {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.0.get(&LockRef {
            domain: domain.to_owned(),
            verb,
        })
    }
}

#[test]
fn scope_by_name_accepts_only_seven_lowercase_names_and_rejects_variants() {
    let expected = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in expected {
        assert_eq!(scope_by_name(name), Some(scope));
        assert_eq!(validate_lock(&LockExpr::Scope(name.to_owned())), Ok(()));
    }

    for bad in ["JOIN", " join ", "admin", ""] {
        assert_eq!(scope_by_name(bad), None);
        let err = validate_lock(&LockExpr::Scope(bad.to_owned()));
        assert_eq!(err, Err(LockError::UnknownScope(bad.to_owned())));
        assert_eq!(
            LockError::UnknownScope(bad.to_owned()).code(),
            "lock.unknown_scope"
        );
    }
}

#[test]
fn decode_key_hex_is_case_insensitive_64_hex_and_rejects_bad_lengths_or_digits() -> TestResult {
    let lower = "0123456789abcdef".repeat(4);
    let upper = "0123456789ABCDEF".repeat(4);
    let Some(bytes_lower) = decode_key_hex(&lower) else {
        return Err("expected lowercase 64-hex key to decode".into());
    };
    let Some(bytes_upper) = decode_key_hex(&upper) else {
        return Err("expected uppercase 64-hex key to decode".into());
    };
    assert_eq!(bytes_lower, bytes_upper);
    assert_eq!(bytes_lower[0], 0x01);
    assert_eq!(bytes_lower[7], 0xef);

    validate_lock(&LockExpr::Key(lower))?;
    validate_lock(&LockExpr::Member(upper))?;

    for bad in [
        "0".repeat(63),
        "0".repeat(65),
        format!("g{}", "0".repeat(63)),
    ] {
        assert_eq!(decode_key_hex(&bad), None);
        assert_eq!(
            validate_lock(&LockExpr::Key(bad.clone())),
            Err(LockError::BadKey(bad.clone()))
        );
        assert_eq!(LockError::BadKey(bad).code(), "lock.bad_key");
    }
    Ok(())
}

#[test]
fn validate_references_enforces_cycle_missing_target_and_exact_hop_limit() -> TestResult {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    // Self-reference is a cycle.
    let self_ref = LockRef {
        domain: "room:a".to_owned(),
        verb: Verb::Enter,
    };
    let self_lock = LockExpr::Lock(self_ref.clone());
    assert_eq!(
        validate_references(&self_ref, &self_lock, &NoLocks),
        Err(LockError::Cycle(self_ref.clone()))
    );
    assert_eq!(LockError::Cycle(self_ref).code(), "lock.cycle");

    // Missing target is legal to save, evaluates false, and allows an any-of fallback to pass.
    let missing_ref = LockRef {
        domain: "room:missing".to_owned(),
        verb: Verb::Speak,
    };
    let at_root = LockRef {
        domain: "world".to_owned(),
        verb: Verb::Speak,
    };
    let missing_lock = LockExpr::Lock(missing_ref);
    validate_references(&at_root, &missing_lock, &NoLocks)?;

    let facts = AdmissionFacts::default();
    assert!(!evaluate(&missing_lock, &facts, &NoLocks).admitted);
    let fallback = LockExpr::AnyOf(vec![missing_lock, LockExpr::Const(true)]);
    assert!(evaluate(&fallback, &facts, &NoLocks).admitted);

    // Build a chain: h0 -> h1 -> h2 -> h3 -> h4 (4 hops, valid) and extend to h5 (5 hops, too_many_hops).
    let mut map = BTreeMap::new();
    for i in 1..MAX_INDIRECT_HOPS {
        map.insert(
            LockRef {
                domain: format!("room:h{i}"),
                verb: Verb::Enter,
            },
            LockExpr::Lock(LockRef {
                domain: format!("room:h{}", i + 1),
                verb: Verb::Enter,
            }),
        );
    }
    map.insert(
        LockRef {
            domain: format!("room:h{MAX_INDIRECT_HOPS}"),
            verb: Verb::Enter,
        },
        LockExpr::Const(true),
    );
    let resolver_ok = MapResolver(map.clone());
    let head = LockRef {
        domain: "room:h0".to_owned(),
        verb: Verb::Enter,
    };
    let head_lock = LockExpr::Lock(LockRef {
        domain: "room:h1".to_owned(),
        verb: Verb::Enter,
    });
    validate_references(&head, &head_lock, &resolver_ok)?;

    // Adding a 5th hop from h4 -> h5 exceeds MAX_INDIRECT_HOPS.
    map.insert(
        LockRef {
            domain: format!("room:h{MAX_INDIRECT_HOPS}"),
            verb: Verb::Enter,
        },
        LockExpr::Lock(LockRef {
            domain: format!("room:h{}", MAX_INDIRECT_HOPS + 1),
            verb: Verb::Enter,
        }),
    );
    let resolver_deep = MapResolver(map);
    assert_eq!(
        validate_references(&head, &head_lock, &resolver_deep),
        Err(LockError::TooManyHops)
    );
    assert_eq!(LockError::TooManyHops.code(), "lock.too_many_hops");
    Ok(())
}
