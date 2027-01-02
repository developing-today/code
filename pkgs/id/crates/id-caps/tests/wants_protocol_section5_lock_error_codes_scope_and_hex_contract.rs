//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — `LockError::code()`,
//! `scope_by_name()`, and `decode_key_hex()`):
//! - All 11 `LockError` variants map to their stable `lock.*` refusal codes
//! - `scope_by_name` resolves all 7 documented world scope names and rejects unknown names
//! - `decode_key_hex` decodes 64-character hex keys (lowercase and uppercase) and rejects
//!   wrong lengths or non-hex input
//!
//! Refs #2341, #31813.

use id_caps::WorldScopes;
use id_caps::admission_lock::{LockError, LockRef, Verb, decode_key_hex, scope_by_name};

#[test]
fn lock_error_codes_scope_by_name_and_decode_key_hex_match_section_5() {
    let errors = [
        (LockError::Parse("bad".into()), "lock.parse"),
        (LockError::TooLarge, "lock.too_large"),
        (LockError::UnknownVerb("fly".into()), "lock.unknown_verb"),
        (LockError::TooDeep, "lock.too_deep"),
        (LockError::TooManyNodes, "lock.too_many_nodes"),
        (LockError::BadName, "lock.bad_name"),
        (LockError::BadKey("zz".into()), "lock.bad_key"),
        (LockError::UnknownScope("root".into()), "lock.unknown_scope"),
        (LockError::NegatedPresentedFact, "lock.negated_presented_fact"),
        (
            LockError::Cycle(LockRef {
                domain: "world".into(),
                verb: Verb::Enter,
            }),
            "lock.cycle",
        ),
        (LockError::TooManyHops, "lock.too_many_hops"),
    ];
    for (err, expected) in errors {
        assert_eq!(err.code(), expected);
    }

    let scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in scopes {
        assert_eq!(scope_by_name(name), Some(scope));
    }
    assert_eq!(scope_by_name("JOIN"), None);
    assert_eq!(scope_by_name("owner"), None);

    assert_eq!(decode_key_hex(&"ab".repeat(32)), Some([0xab; 32]));
    assert_eq!(decode_key_hex(&"AB".repeat(32)), Some([0xab; 32]));
    assert_eq!(decode_key_hex(&"ab".repeat(31)), None);
    assert_eq!(decode_key_hex(&"zz".repeat(32)), None);
}
