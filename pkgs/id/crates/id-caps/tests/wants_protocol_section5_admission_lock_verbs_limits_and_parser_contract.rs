//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — verb-to-scope table,
//! structural limit constants, and `parse_lock_doc` TOML authoring contract):
//! - All 5 verbs (`enter`/`JOIN`, `use`/`INPUT`, `speak`/`CHAT`, `build`/`BUILDER`,
//!   `delegate`/`DELEGATE`) and `Verb::from_name`
//! - `MAX_LOCK_DEPTH == 12`, `MAX_LOCK_NODES == 128`, `MAX_INDIRECT_HOPS == 4`,
//!   `MAX_NAME_BYTES == 64`, `MAX_LOCK_DOC_BYTES == 16_384`
//! - `parse_lock_doc` accepts valid `[lock.<verb>]` TOML and rejects unknown top-level tables
//!   (`LockError::Parse`), oversized docs (`LockError::TooLarge`), and unknown verbs
//!   (`LockError::UnknownVerb`)
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockError, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES,
    MAX_NAME_BYTES, Verb, parse_lock_doc,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn admission_lock_verb_table_and_limit_constants_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let expected = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    assert_eq!(Verb::ALL.len(), expected.len());
    for (verb, name, scope) in expected {
        assert_eq!(verb.name(), name);
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
    }
    assert_eq!(Verb::from_name("unknown"), None);
}

#[test]
fn parse_lock_doc_accepts_spec_example_and_rejects_schema_and_size_violations() {
    let valid = "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    assert!(parse_lock_doc(valid).is_ok());

    let unknown_top_level = "[other]\nfoo = true\n";
    assert!(matches!(
        parse_lock_doc(unknown_top_level),
        Err(LockError::Parse(_))
    ));

    let unknown_verb = "[lock.fly]\nconst = true\n";
    assert!(matches!(
        parse_lock_doc(unknown_verb),
        Err(LockError::UnknownVerb(ref v)) if v == "fly"
    ));

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert!(matches!(
        parse_lock_doc(&oversized),
        Err(LockError::TooLarge)
    ));
}
