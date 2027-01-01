//! Contract tests locking Section 5 (`Admission locks`, lines 376-451) of
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` against `id_caps::admission_lock`:
//! - All 5 `Verb` -> `WorldScopes` mappings and `Verb::from_name` round-trips
//! - All 5 documented limits (`MAX_LOCK_DEPTH`, `MAX_LOCK_NODES`,
//!   `MAX_INDIRECT_HOPS`, `MAX_NAME_BYTES`, `MAX_LOCK_DOC_BYTES`) and all 7
//!   `scope_by_name` entries
//! - Exact TOML authoring example from Section 5.1 and its documented JSON
//!   serialization shape
//! - Stable refusal codes (`lock.parse`, `lock.too_large`, `lock.unknown_verb`,
//!   `lock.bad_name`, `lock.bad_key`, `lock.unknown_scope`,
//!   `lock.negated_presented_fact`) and case-insensitive 64-hex `decode_key_hex`.

use id_caps::admission_lock::{
    MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES, Verb,
    decode_key_hex, parse_lock_doc, scope_by_name, validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_verbs_scopes_and_limits_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let expected_verbs = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];
    assert_eq!(Verb::ALL.len(), expected_verbs.len());
    for (verb, name, scope) in expected_verbs {
        assert_eq!(verb.name(), name);
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
    }
    assert_eq!(Verb::from_name("unknown"), None);

    let expected_scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in expected_scopes {
        assert_eq!(scope_by_name(name), Some(scope));
    }
    assert_eq!(scope_by_name("admin"), None);
}

#[test]
fn section5_authoring_example_json_shape_and_key_hex_match_spec() {
    let doc = "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(doc);
    assert!(parsed.is_ok(), "Section 5.1 example must parse");
    if let Ok(locks) = parsed {
        let speak = locks.get(&Verb::Speak);
        assert!(speak.is_some(), "parsed doc must contain lock.speak");
        if let Some(expr) = speak {
            assert!(validate_lock(expr).is_ok());
            let json = serde_json::to_string(expr);
            assert!(json.is_ok());
            if let Ok(serialized) = json {
                assert_eq!(
                    serialized,
                    r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#
                );
            }
        }
    }

    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    assert!(decode_key_hex(&lower).is_some());
    assert_eq!(decode_key_hex(&lower), decode_key_hex(&upper));
    assert!(decode_key_hex("abcd").is_none());
    assert!(decode_key_hex(&"zz".repeat(32)).is_none());
}

#[test]
fn section5_parse_and_validation_refusal_codes_match_spec() {
    let cases = [
        ("[extra]\nfoo = 1\n", "lock.parse"),
        ("[lock.fly]\nconst = true\n", "lock.unknown_verb"),
        ("[lock.speak]\nrole = \"\"\n", "lock.bad_name"),
        ("[lock.speak]\nrole = \" member \"\n", "lock.bad_name"),
        ("[lock.speak]\nkey = \"deadbeef\"\n", "lock.bad_key"),
        ("[lock.speak]\nscope = \"root\"\n", "lock.unknown_scope"),
        (
            "[lock.speak]\nnot = { scope = \"chat\" }\n",
            "lock.negated_presented_fact",
        ),
        (
            "[lock.speak]\nnot = { lock = { domain = \"lobby\", verb = \"enter\" } }\n",
            "lock.negated_presented_fact",
        ),
    ];

    for (input, expected_code) in cases {
        let res = parse_lock_doc(input).and_then(|locks| {
            for expr in locks.values() {
                validate_lock(expr)?;
            }
            Ok(())
        });
        assert!(res.is_err(), "expected refusal {expected_code}");
        if let Err(err) = res {
            assert_eq!(err.code(), expected_code);
        }
    }

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    let too_large = parse_lock_doc(&oversized);
    assert!(too_large.is_err());
    if let Err(err) = too_large {
        assert_eq!(err.code(), "lock.too_large");
    }
}
