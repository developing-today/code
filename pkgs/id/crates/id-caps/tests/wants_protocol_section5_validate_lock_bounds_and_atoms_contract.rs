//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — bound constants
//! and `validate_lock` atom/depth/node enforcement):
//! - `MAX_LOCK_DEPTH == 12`, `MAX_LOCK_NODES == 128`, `MAX_INDIRECT_HOPS == 4`,
//!   `MAX_NAME_BYTES == 64`, `MAX_LOCK_DOC_BYTES == 16_384`
//! - `validate_lock` rejects `TooDeep`, `TooManyNodes`, `BadName`, `BadKey`, and
//!   `UnknownScope`
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockError, LockExpr, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES,
    MAX_NAME_BYTES, validate_lock,
};

#[test]
fn admission_lock_bound_constants_and_validate_lock_errors_match_section_5() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let mut deep = LockExpr::Const(true);
    for _ in 0..=MAX_LOCK_DEPTH {
        deep = LockExpr::AllOf(vec![deep]);
    }
    assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

    let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(validate_lock(&too_many), Err(LockError::TooManyNodes));

    assert_eq!(validate_lock(&LockExpr::Role(String::new())), Err(LockError::BadName));
    assert_eq!(validate_lock(&LockExpr::Tag(" bad".into())), Err(LockError::BadName));
    assert_eq!(
        validate_lock(&LockExpr::Role("a".repeat(MAX_NAME_BYTES + 1))),
        Err(LockError::BadName)
    );
    assert_eq!(
        validate_lock(&LockExpr::Key("not-hex".into())),
        Err(LockError::BadKey("not-hex".into()))
    );
    assert_eq!(
        validate_lock(&LockExpr::Scope("superadmin".into())),
        Err(LockError::UnknownScope("superadmin".into()))
    );
    assert_eq!(validate_lock(&LockExpr::Scope("chat".into())), Ok(()));
}
