//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 `decode_key_hex`
//! case-insensitivity and `lock.bad_key` refusal, `facts.agent`/`facts.keys`/
//! `facts.members` matching, and `MAX_INDIRECT_HOPS` + `lock.cycle` boundaries
//! in both `validate_references` and `evaluate`.
//!
//! Refs #31813

use std::collections::BTreeMap;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, LockResolver, MAX_INDIRECT_HOPS, NoLocks, Verb,
    decode_key_hex, evaluate, validate_lock, validate_references,
};

struct MapResolver(BTreeMap<(String, Verb), LockExpr>);

impl LockResolver for MapResolver {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.0.get(&(String::from(domain), verb))
    }
}

#[test]
fn decode_key_hex_case_insensitivity_bad_key_and_facts_matching() {
    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    let mixed = "aB".repeat(32);
    let expected = [0xab_u8; 32];

    assert_eq!(decode_key_hex(&lower), Some(expected));
    assert_eq!(decode_key_hex(&upper), Some(expected));
    assert_eq!(decode_key_hex(&mixed), Some(expected));

    for invalid in [
        "ab".repeat(31) + "a",
        "ab".repeat(32) + "c",
        "zz".repeat(32),
        String::from("0x") + &"ab".repeat(31),
        String::new(),
    ] {
        assert!(decode_key_hex(&invalid).is_none());
        assert!(matches!(
            validate_lock(&LockExpr::Key(invalid.clone())),
            Err(LockError::BadKey(_))
        ));
        assert!(matches!(
            validate_lock(&LockExpr::Member(invalid)),
            Err(LockError::BadKey(_))
        ));
    }
    assert_eq!(LockError::BadKey(String::new()).code(), "lock.bad_key");

    assert!(validate_lock(&LockExpr::Key(mixed.clone())).is_ok());
    assert!(validate_lock(&LockExpr::Member(upper.clone())).is_ok());

    // `key` matches `facts.agent` or any entry in `facts.keys` (case-insensitive hex).
    let mut agent_facts = AdmissionFacts::default();
    agent_facts.agent = expected;
    assert!(evaluate(&LockExpr::Key(upper.clone()), &agent_facts, &NoLocks).admitted);

    let mut account_key_facts = AdmissionFacts::default();
    account_key_facts.keys.insert(expected);
    assert!(evaluate(&LockExpr::Key(mixed), &account_key_facts, &NoLocks).admitted);

    // `member` matches `facts.members` (case-insensitive hex).
    let mut member_facts = AdmissionFacts::default();
    member_facts.members.insert(expected);
    assert!(evaluate(&LockExpr::Member(upper), &member_facts, &NoLocks).admitted);
    assert!(
        !evaluate(
            &LockExpr::Member(lower),
            &AdmissionFacts::default(),
            &NoLocks
        )
        .admitted
    );
}

#[test]
fn validate_references_cycle_and_max_indirect_hops_boundary() {
    assert_eq!(MAX_INDIRECT_HOPS, 4);

    // Build a 4-hop chain: d0 -> d1 -> d2 -> d3 -> d4 (Const(true)).
    let mut map: BTreeMap<(String, Verb), LockExpr> = BTreeMap::new();
    map.insert(
        (String::from("d1"), Verb::Enter),
        LockExpr::Lock(LockRef {
            domain: String::from("d2"),
            verb: Verb::Enter,
        }),
    );
    map.insert(
        (String::from("d2"), Verb::Enter),
        LockExpr::Lock(LockRef {
            domain: String::from("d3"),
            verb: Verb::Enter,
        }),
    );
    map.insert(
        (String::from("d3"), Verb::Enter),
        LockExpr::Lock(LockRef {
            domain: String::from("d4"),
            verb: Verb::Enter,
        }),
    );
    map.insert((String::from("d4"), Verb::Enter), LockExpr::Const(true));

    let resolver_4 = MapResolver(map.clone());
    let at_d0 = LockRef {
        domain: String::from("d0"),
        verb: Verb::Enter,
    };
    let d0_lock = LockExpr::Lock(LockRef {
        domain: String::from("d1"),
        verb: Verb::Enter,
    });

    assert!(validate_references(&at_d0, &d0_lock, &resolver_4).is_ok());
    let facts = AdmissionFacts::default();
    assert!(evaluate(&d0_lock, &facts, &resolver_4).admitted);

    // Extend to 5 hops: d0 -> d1 -> d2 -> d3 -> d4 -> d5 (Const(true)).
    map.insert(
        (String::from("d4"), Verb::Enter),
        LockExpr::Lock(LockRef {
            domain: String::from("d5"),
            verb: Verb::Enter,
        }),
    );
    map.insert((String::from("d5"), Verb::Enter), LockExpr::Const(true));
    let resolver_5 = MapResolver(map.clone());

    assert!(matches!(
        validate_references(&at_d0, &d0_lock, &resolver_5),
        Err(LockError::TooManyHops)
    ));
    assert_eq!(LockError::TooManyHops.code(), "lock.too_many_hops");

    // Evaluating a chain exceeding MAX_INDIRECT_HOPS evaluates false as a branch
    // result, while a sibling passing branch in `any-of` still admits.
    assert!(!evaluate(&d0_lock, &facts, &resolver_5).admitted);
    let any_fallback = LockExpr::AnyOf(vec![d0_lock.clone(), LockExpr::Const(true)]);
    assert!(evaluate(&any_fallback, &facts, &resolver_5).admitted);

    // Direct 2-node cycle: d0 -> d1 -> d0.
    let mut cycle_map: BTreeMap<(String, Verb), LockExpr> = BTreeMap::new();
    cycle_map.insert(
        (String::from("d1"), Verb::Enter),
        LockExpr::Lock(at_d0.clone()),
    );
    let cycle_resolver = MapResolver(cycle_map);
    assert!(matches!(
        validate_references(&at_d0, &d0_lock, &cycle_resolver),
        Err(LockError::Cycle(_))
    ));
    assert_eq!(LockError::Cycle(at_d0).code(), "lock.cycle");
}
