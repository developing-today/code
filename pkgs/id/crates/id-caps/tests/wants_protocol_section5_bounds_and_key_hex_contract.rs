//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — structural bounds and
//! case-insensitive 64-hex key decoding):
//! - Atom depth is `1`; depth `MAX_LOCK_DEPTH` (`12`) passes `validate_lock` and `13` returns
//!   `Err(LockError::TooDeep)`
//! - Node count `MAX_LOCK_NODES` (`128`) passes `validate_lock` and `129` returns
//!   `Err(LockError::TooManyNodes)`
//! - `decode_key_hex` accepts 64 case-insensitive hex characters and rejects wrong length
//!   or non-hex input
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockError, LockExpr, MAX_LOCK_DEPTH, MAX_LOCK_NODES, decode_key_hex, validate_lock,
};

#[test]
fn lock_expr_depth_and_node_count_enforce_exact_bounds() {
    let mut expr = LockExpr::Const(true);
    assert_eq!(expr.depth(), 1);
    assert_eq!(expr.node_count(), 1);

    for _ in 1..MAX_LOCK_DEPTH {
        expr = LockExpr::Not(Box::new(expr));
    }
    assert_eq!(expr.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&expr).is_ok());

    let too_deep = LockExpr::Not(Box::new(expr));
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    assert_eq!(validate_lock(&too_deep), Err(LockError::TooDeep));

    let at_limit = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(at_limit.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&at_limit).is_ok());

    let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(too_many.node_count(), MAX_LOCK_NODES + 1);
    assert_eq!(validate_lock(&too_many), Err(LockError::TooManyNodes));
}

#[test]
fn decode_key_hex_is_case_insensitive_and_requires_64_hex_chars() {
    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    assert_eq!(decode_key_hex(&lower), Some([0xab; 32]));
    assert_eq!(decode_key_hex(&upper), Some([0xab; 32]));
    assert_eq!(decode_key_hex("ab"), None);
    assert_eq!(decode_key_hex(&"zz".repeat(32)), None);
}
