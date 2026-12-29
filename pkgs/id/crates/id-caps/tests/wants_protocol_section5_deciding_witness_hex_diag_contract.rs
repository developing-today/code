//! Contract tests pinning `WANTS_PROTOCOL.md` §5 `Decision::deciding`
//! witness semantics, `decode_key_hex` case/length rules, `AdmissionFacts`
//! key/scope matching, and `LockError` stable codes & `Display` diagnostics.
//! ABI.md drift audit (2026-12-27, base cd657265c69f):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust contract tests for id_caps::admission_lock;
//! zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, Decision, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_deciding_witness_short_circuit_and_empty_combinator_semantics() {
    let mut roles = BTreeSet::new();
    roles.insert(String::from("member"));
    let facts = AdmissionFacts {
        roles,
        ..AdmissionFacts::default()
    };

    // Empty combinators and their negations yield deciding == None.
    let empty_all = LockExpr::AllOf(Vec::new());
    assert_eq!(
        evaluate(&empty_all, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: None,
        }
    );

    let empty_any = LockExpr::AnyOf(Vec::new());
    assert_eq!(
        evaluate(&empty_any, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: None,
        }
    );

    let not_empty_all = LockExpr::Not(Box::new(LockExpr::AllOf(Vec::new())));
    assert_eq!(
        evaluate(&not_empty_all, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: None,
        }
    );

    let not_empty_any = LockExpr::Not(Box::new(LockExpr::AnyOf(Vec::new())));
    assert_eq!(
        evaluate(&not_empty_any, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: None,
        }
    );

    // all-of refusal short-circuits left to right on the first failing atom.
    let pass_role = LockExpr::Role(String::from("member"));
    let fail_first = LockExpr::Role(String::from("admin"));
    let fail_second = LockExpr::Tag(String::from("vip"));
    let all_fail = LockExpr::AllOf(vec![
        pass_role.clone(),
        fail_first.clone(),
        fail_second.clone(),
    ]);
    assert_eq!(
        evaluate(&all_fail, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(fail_first.clone()),
        }
    );

    // all-of pass records the last passing atom.
    let pass_const = LockExpr::Const(true);
    let all_pass = LockExpr::AllOf(vec![pass_role.clone(), pass_const.clone()]);
    assert_eq!(
        evaluate(&all_pass, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: Some(pass_const.clone()),
        }
    );

    // any-of pass short-circuits left to right on the first passing atom.
    let any_pass = LockExpr::AnyOf(vec![
        fail_first.clone(),
        pass_role.clone(),
        pass_const.clone(),
    ]);
    assert_eq!(
        evaluate(&any_pass, &facts, &NoLocks),
        Decision {
            admitted: true,
            deciding: Some(pass_role),
        }
    );

    // any-of refusal records the last failing alternative.
    let any_fail = LockExpr::AnyOf(vec![fail_first, fail_second.clone()]);
    assert_eq!(
        evaluate(&any_fail, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(fail_second),
        }
    );
}

#[test]
fn section5_indirect_lock_witness_falls_back_to_lock_atom_when_target_is_empty_or_missing() {
    let facts = AdmissionFacts::default();
    let target_ref = LockRef {
        domain: String::from("lobby"),
        verb: Verb::Enter,
    };
    let lock_atom = LockExpr::Lock(target_ref.clone());

    // Missing target evaluates false with deciding == Some(Lock(target_ref)).
    assert_eq!(
        evaluate(&lock_atom, &facts, &NoLocks),
        Decision {
            admitted: false,
            deciding: Some(lock_atom.clone()),
        }
    );

    // Target is empty all-of (passes with why == None): Lock falls back to Some(Lock(target_ref)).
    let mut resolver = BTreeMap::new();
    resolver.insert(target_ref, LockExpr::AllOf(Vec::new()));
    assert_eq!(
        evaluate(&lock_atom, &facts, &resolver),
        Decision {
            admitted: true,
            deciding: Some(lock_atom),
        }
    );
}

#[test]
fn section5_decode_key_hex_and_admission_facts_key_and_scope_matching() {
    let lower_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let upper_hex = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
    let mixed_hex = "0123456789AbCdEf0123456789aBcDeF0123456789ABCDEF0123456789abcdef";

    let expected_bytes: [u8; 32] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd,
        0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
        0xcd, 0xef,
    ];

    assert_eq!(decode_key_hex(lower_hex), Some(expected_bytes));
    assert_eq!(decode_key_hex(upper_hex), Some(expected_bytes));
    assert_eq!(decode_key_hex(mixed_hex), Some(expected_bytes));

    // Length and non-hex boundaries.
    assert_eq!(decode_key_hex(&lower_hex[..63]), None);
    let mut too_long = String::from(lower_hex);
    too_long.push('0');
    assert_eq!(decode_key_hex(&too_long), None);
    assert_eq!(
        decode_key_hex("g123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
        None
    );

    // Key atom matches either facts.agent or facts.keys, case-insensitively.
    let secondary_key = [0x5a; 32];
    let secondary_upper = "5A".repeat(32);
    let mut keys = BTreeSet::new();
    keys.insert(secondary_key);
    let facts_no_scopes = AdmissionFacts {
        agent: expected_bytes,
        keys,
        scopes: None,
        ..AdmissionFacts::default()
    };

    assert!(
        evaluate(
            &LockExpr::Key(String::from(upper_hex)),
            &facts_no_scopes,
            &NoLocks
        )
        .admitted
    );
    assert!(evaluate(&LockExpr::Key(secondary_upper), &facts_no_scopes, &NoLocks).admitted);

    // Scope atom evaluates false when facts.scopes is None, and true when present.
    let scope_chat = LockExpr::Scope(String::from("chat"));
    assert!(!evaluate(&scope_chat, &facts_no_scopes, &NoLocks).admitted);

    let facts_with_chat = AdmissionFacts {
        scopes: Some(WorldScopes::CHAT),
        ..facts_no_scopes
    };
    assert!(evaluate(&scope_chat, &facts_with_chat, &NoLocks).admitted);
    assert!(
        !evaluate(
            &LockExpr::Scope(String::from("moderator")),
            &facts_with_chat,
            &NoLocks
        )
        .admitted
    );
}

#[test]
fn section5_lock_error_codes_and_display_diagnostics_match_spec_constants() {
    let cases: &[(LockError, &str, &str)] = &[
        (
            LockError::Parse(String::from("bad toml")),
            "lock.parse",
            "not a lock document: bad toml",
        ),
        (
            LockError::TooLarge,
            "lock.too_large",
            "lock document is larger than 16384 bytes",
        ),
        (
            LockError::UnknownVerb(String::from("fly")),
            "lock.unknown_verb",
            "unknown verb \"fly\"",
        ),
        (
            LockError::TooDeep,
            "lock.too_deep",
            "lock is deeper than 12",
        ),
        (
            LockError::TooManyNodes,
            "lock.too_many_nodes",
            "lock has more than 128 nodes",
        ),
        (
            LockError::BadName,
            "lock.bad_name",
            "a name is empty, longer than 64 bytes, has leading or trailing whitespace, or contains a control character",
        ),
        (
            LockError::BadKey(String::from("abcd")),
            "lock.bad_key",
            "\"abcd\" is not 64 hex characters",
        ),
        (
            LockError::UnknownScope(String::from("root")),
            "lock.unknown_scope",
            "unknown scope \"root\"",
        ),
        (
            LockError::NegatedPresentedFact,
            "lock.negated_presented_fact",
            "`not` may not wrap `scope` or `lock`: the subject could pass it by presenting less",
        ),
        (
            LockError::Cycle(LockRef {
                domain: String::from("world"),
                verb: Verb::Speak,
            }),
            "lock.cycle",
            "indirect lock world/speak is part of a cycle",
        ),
        (
            LockError::TooManyHops,
            "lock.too_many_hops",
            "indirect lock chain is longer than 4",
        ),
    ];

    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    for (err, expected_code, expected_display) in cases {
        assert_eq!(err.code(), *expected_code);
        assert_eq!(format!("{err}"), *expected_display);
    }
}
