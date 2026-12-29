//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`).
//!
//! Pins the 5 verb-to-`WorldScopes` mappings, the 5 Section 5.1 numeric limits,
//! the 7 recognized scope names, the `not` descendant ban over `scope` and
//! `lock` atoms (`lock.negated_presented_fact`), exact `MAX_LOCK_DOC_BYTES`
//! boundary enforcement (`lock.too_large`), unknown top-level TOML table
//! rejection (`lock.parse`), and empty `all-of` / `any-of` evaluation semantics.

use anyhow::{Result, bail};
use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH,
    MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, evaluate, parse_lock_doc,
    scope_by_name, validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_verb_to_world_scope_and_limits_match_spec() {
    assert_eq!(Verb::ALL.len(), 5);
    assert_eq!(Verb::Enter.name(), "enter");
    assert_eq!(Verb::Enter.scope(), WorldScopes::JOIN);
    assert_eq!(Verb::Use.name(), "use");
    assert_eq!(Verb::Use.scope(), WorldScopes::INPUT);
    assert_eq!(Verb::Speak.name(), "speak");
    assert_eq!(Verb::Speak.scope(), WorldScopes::CHAT);
    assert_eq!(Verb::Build.name(), "build");
    assert_eq!(Verb::Build.scope(), WorldScopes::BUILDER);
    assert_eq!(Verb::Delegate.name(), "delegate");
    assert_eq!(Verb::Delegate.scope(), WorldScopes::DELEGATE);

    for verb in Verb::ALL {
        assert_eq!(Verb::from_name(verb.name()), Some(verb));
    }
    assert_eq!(Verb::from_name("unknown"), None);

    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    for scope_name in [
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ] {
        assert!(
            scope_by_name(scope_name).is_some(),
            "expected recognized scope name {scope_name}"
        );
    }
    assert!(scope_by_name("admin").is_none());
}

#[test]
fn section5_not_ban_rejects_nested_scope_and_lock_atoms_with_stable_code() {
    let negated_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Scope(
        "chat".to_owned(),
    )])));
    assert_eq!(
        validate_lock(&negated_scope).err().map(|err| err.code()),
        Some("lock.negated_presented_fact")
    );

    let negated_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![LockExpr::Lock(LockRef {
        domain: "room-a".to_owned(),
        verb: Verb::Enter,
    })])));
    assert_eq!(
        validate_lock(&negated_lock).err().map(|err| err.code()),
        Some("lock.negated_presented_fact")
    );

    // Negating world-held role/tag atoms remains valid.
    let negated_tag = LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned())));
    assert!(validate_lock(&negated_tag).is_ok());
}

#[test]
fn section5_parse_lock_doc_enforces_exact_doc_byte_bound_and_rejects_unknown_top_level()
-> Result<()> {
    let base_toml = "[lock.speak]\nconst = true\n";
    let exact = format!(
        "{base_toml}{}",
        " ".repeat(MAX_LOCK_DOC_BYTES - base_toml.len())
    );
    assert_eq!(exact.len(), MAX_LOCK_DOC_BYTES);
    let parsed = parse_lock_doc(&exact)?;
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed.get(&Verb::Speak), Some(&LockExpr::Const(true)));

    let over = format!("{exact} ");
    assert_eq!(over.len(), MAX_LOCK_DOC_BYTES + 1);
    match parse_lock_doc(&over) {
        Ok(_) => bail!("expected document exceeding MAX_LOCK_DOC_BYTES to fail"),
        Err(err) => {
            assert_eq!(err, LockError::TooLarge);
            assert_eq!(err.code(), "lock.too_large");
        }
    }

    let unknown_top = "[extra]\nfoo = 1\n";
    match parse_lock_doc(unknown_top) {
        Ok(_) => bail!("expected unknown top-level table to fail"),
        Err(err) => assert_eq!(err.code(), "lock.parse"),
    }

    let unknown_verb = "[lock.fly]\nconst = true\n";
    match parse_lock_doc(unknown_verb) {
        Ok(_) => bail!("expected unknown verb to fail"),
        Err(err) => assert_eq!(err.code(), "lock.unknown_verb"),
    }

    Ok(())
}

#[test]
fn section5_empty_all_of_passes_and_empty_any_of_fails() {
    let facts = AdmissionFacts::default();
    let resolver = NoLocks;

    let empty_all = LockExpr::AllOf(Vec::new());
    let empty_any = LockExpr::AnyOf(Vec::new());

    assert!(validate_lock(&empty_all).is_ok());
    assert!(validate_lock(&empty_any).is_ok());
    assert!(evaluate(&empty_all, &facts, &resolver).admitted);
    assert!(!evaluate(&empty_any, &facts, &resolver).admitted);
}
