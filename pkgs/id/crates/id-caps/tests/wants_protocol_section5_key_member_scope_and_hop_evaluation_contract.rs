//! Contract tests for `WANTS_PROTOCOL.md` §5.1 & §5.2 (`evaluate` atom and indirect-hop
//! evaluation semantics):
//! - `Key` matches `facts.agent` or `facts.keys` with case-insensitive 64-hex encoding
//! - `Member` matches `facts.members` with case-insensitive 64-hex encoding
//! - `Scope` matches `facts.scopes` when present and evaluates false when `facts.scopes` is `None`
//! - Indirect `Lock` chain admits at `MAX_INDIRECT_HOPS` (`4`) hops and evaluates false at `5`
//!   hops while allowing another `any-of` branch to admit
//!
//! Refs #2341, #31813.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, LockRef, LockResolver, NoLocks, Verb, evaluate,
};
use id_caps::world_scopes::WorldScopes;

struct MapResolver(BTreeMap<(String, Verb), LockExpr>);

impl LockResolver for MapResolver {
    fn lock(&self, domain: &str, verb: Verb) -> Option<&LockExpr> {
        self.0.get(&(domain.to_owned(), verb))
    }
}

#[test]
fn key_member_and_scope_atoms_evaluate_against_admission_facts() {
    let agent_key = [0xAA; 32];
    let account_key = [0xBB; 32];
    let writer_set = [0xCC; 32];
    let mut keys = BTreeSet::new();
    keys.insert(account_key);
    let mut members = BTreeSet::new();
    members.insert(writer_set);

    let facts = AdmissionFacts {
        agent: agent_key,
        keys,
        roles: BTreeSet::new(),
        tags: BTreeSet::new(),
        members,
        scopes: Some(WorldScopes::GUEST),
    };

    // Case-insensitive 64-hex matching for agent key, account key, and writer-set member.
    assert!(evaluate(&LockExpr::Key("aa".repeat(32)), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Key("BB".repeat(32)), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Key("dd".repeat(32)), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Member("cC".repeat(32)), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Member("ee".repeat(32)), &facts, &NoLocks).admitted);

    // Scope atom checks presented WorldScopes.
    assert!(evaluate(&LockExpr::Scope("chat".to_owned()), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Scope("builder".to_owned()), &facts, &NoLocks).admitted);

    let no_scopes = AdmissionFacts::default();
    assert!(!evaluate(&LockExpr::Scope("join".to_owned()), &no_scopes, &NoLocks).admitted);
}

#[test]
fn indirect_lock_evaluation_passes_at_four_hops_and_fails_branch_at_five() {
    let mut map = BTreeMap::new();
    for i in 1..=4 {
        map.insert(
            (format!("hop{i}"), Verb::Enter),
            LockExpr::Lock(LockRef {
                domain: format!("hop{}", i + 1),
                verb: Verb::Enter,
            }),
        );
    }
    map.insert(("hop5".to_owned(), Verb::Enter), LockExpr::Const(true));
    let resolver = MapResolver(map);
    let facts = AdmissionFacts::default();

    // Starting at hop2 -> hop3 -> hop4 -> hop5 takes 4 indirect hops and passes.
    let four_hops = LockExpr::Lock(LockRef {
        domain: "hop2".to_owned(),
        verb: Verb::Enter,
    });
    assert!(evaluate(&four_hops, &facts, &resolver).admitted);

    // Starting at hop1 -> hop2 -> hop3 -> hop4 -> hop5 requires 5 hops and evaluates false.
    let five_hops = LockExpr::Lock(LockRef {
        domain: "hop1".to_owned(),
        verb: Verb::Enter,
    });
    assert!(!evaluate(&five_hops, &facts, &resolver).admitted);

    // Hop overflow is a branch result; another `any-of` branch can still admit.
    let recovered = LockExpr::AnyOf(vec![five_hops, LockExpr::Const(true)]);
    assert!(evaluate(&recovered, &facts, &resolver).admitted);
}
