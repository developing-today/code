//! RFC 6902 JSON Patch + RFC 7396 JSON Merge Patch (code#25109).
//!
//! The two PATCH media types differ in ways handlers routinely get
//! wrong, so both live here behind one conformance surface:
//!
//! * `application/json-patch+json` (RFC 6902) — an ordered array of
//!   operations (`add` / `remove` / `replace` / `move` / `copy` /
//!   `test`) addressed by JSON Pointer (RFC 6901). Evaluation is
//!   **atomic** (§5): if any operation fails — a `test` whose value
//!   does not compare equal, a `remove` of a location that does not
//!   exist, an out-of-range array index — the whole patch fails and
//!   the target document is left exactly as it was. [`apply_json_patch`]
//!   honours this by patching a clone and only returning it on full
//!   success; the caller's document is never mutated.
//! * `application/merge-patch+json` (RFC 7396) — the patch *is* the
//!   desired merge: object members merge recursively, a member whose
//!   patch value is `null` is **removed**, and any non-object patch
//!   value — including an array — **replaces** the target wholesale.
//!   Merge Patch therefore cannot set a member to `null`, cannot
//!   merge arrays element-wise, and cannot touch one array element;
//!   those limits are inherent to the format, and the tests pin them
//!   as specified behaviour, not bugs.
//!
//! Named oracles: RFC 6902 Appendix A and RFC 7396 Appendix A — the
//! conformance tests in `tests/json_patch_rfc6902_rfc7396.rs` are
//! those examples, case for case.

use serde_json::Value;

/// Media type for RFC 6902 JSON Patch documents.
pub const JSON_PATCH_MEDIA_TYPE: &str = "application/json-patch+json";
/// Media type for RFC 7396 JSON Merge Patch documents.
pub const MERGE_PATCH_MEDIA_TYPE: &str = "application/merge-patch+json";

/// Why a JSON Patch could not be applied. `op_index` is the position
/// of the failing operation in the patch array (RFC 6902 §5: the
/// operations are evaluated in order, and the first failure aborts
/// the whole patch).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchError {
    /// The patch document is not an array of operation objects, an
    /// operation is missing `op`/`path` (or `from`), or the `op`
    /// name is not one of the six defined operations.
    InvalidOperation { op_index: usize, reason: String },
    /// A JSON Pointer is malformed: it neither is empty nor starts
    /// with `/`, or it contains a `~` not followed by `0` or `1`.
    InvalidPointer { op_index: usize, pointer: String },
    /// The addressed location (or the parent of an `add` target)
    /// does not exist in the document being patched.
    NotFound { op_index: usize, pointer: String },
    /// An array index token is not a valid index for the operation:
    /// non-numeric, a leading-zero form such as `01`, `-` used with
    /// an operation other than `add`, or out of range.
    InvalidIndex { op_index: usize, pointer: String },
    /// A `test` operation compared unequal (RFC 6902 §4.6), or the
    /// tested location does not exist.
    TestFailed { op_index: usize, pointer: String },
    /// A `move` whose `from` is a proper prefix of `path`: a
    /// location MUST NOT be moved into one of its own children
    /// (RFC 6902 §4.4).
    MoveIntoOwnChild { op_index: usize },
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PatchError::InvalidOperation { op_index, reason } => {
                write!(f, "operation {op_index}: invalid operation: {reason}")
            }
            PatchError::InvalidPointer { op_index, pointer } => {
                write!(f, "operation {op_index}: invalid JSON Pointer {pointer:?}")
            }
            PatchError::NotFound { op_index, pointer } => {
                write!(f, "operation {op_index}: no such location {pointer:?}")
            }
            PatchError::InvalidIndex { op_index, pointer } => {
                write!(
                    f,
                    "operation {op_index}: invalid array index in {pointer:?}"
                )
            }
            PatchError::TestFailed { op_index, pointer } => {
                write!(f, "operation {op_index}: test failed at {pointer:?}")
            }
            PatchError::MoveIntoOwnChild { op_index } => {
                write!(
                    f,
                    "operation {op_index}: cannot move a location into its own child"
                )
            }
        }
    }
}

impl std::error::Error for PatchError {}

/// Split a JSON Pointer (RFC 6901) into reference tokens, applying
/// the `~1` → `/` then `~0` → `~` unescaping in the order §3
/// mandates (transforming `~01` to `~1`, never to `/`).
fn pointer_tokens(op_index: usize, pointer: &str) -> Result<Vec<String>, PatchError> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(PatchError::InvalidPointer {
            op_index,
            pointer: pointer.to_string(),
        });
    }
    let mut tokens = Vec::new();
    for raw in pointer[1..].split('/') {
        let mut token = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            if c == '~' {
                match chars.next() {
                    Some('0') => token.push('~'),
                    Some('1') => token.push('/'),
                    _ => {
                        return Err(PatchError::InvalidPointer {
                            op_index,
                            pointer: pointer.to_string(),
                        });
                    }
                }
            } else {
                token.push(c);
            }
        }
        tokens.push(token);
    }
    Ok(tokens)
}

/// Parse an array-index token. `-` is reported separately by the
/// caller: it is only meaningful to `add` (append). RFC 6902 §4.1
/// array indices have no leading zeros (`0` itself is fine).
fn array_index(op_index: usize, pointer: &str, token: &str) -> Result<usize, PatchError> {
    let invalid = || PatchError::InvalidIndex {
        op_index,
        pointer: pointer.to_string(),
    };
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    if token.len() > 1 && token.starts_with('0') {
        return Err(invalid());
    }
    token.parse::<usize>().map_err(|_| invalid())
}

/// Walk to the value at `tokens`, if every step exists.
fn get_at<'a>(mut cur: &'a Value, tokens: &[String]) -> Option<&'a Value> {
    for token in tokens {
        cur = match cur {
            Value::Object(map) => map.get(token)?,
            Value::Array(arr) => {
                if token == "-" {
                    return None;
                }
                arr.get(token.parse::<usize>().ok()?)?
            }
            _ => return None,
        };
    }
    Some(cur)
}

/// The value-equality `test` uses (RFC 6902 §4.6): strings, booleans
/// and null compare by value; numbers compare *numerically* (so `1`
/// and `1.0` are equal); arrays compare element-wise in order;
/// objects compare by member set, order-insensitive. Values of
/// different types are never equal.
fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => numbers_equal(x, y),
        (Value::Array(xs), Value::Array(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(x, y)| values_equal(x, y))
        }
        (Value::Object(xs), Value::Object(ys)) => {
            xs.len() == ys.len()
                && xs
                    .iter()
                    .all(|(k, x)| ys.get(k).is_some_and(|y| values_equal(x, y)))
        }
        _ => a == b,
    }
}

fn numbers_equal(x: &serde_json::Number, y: &serde_json::Number) -> bool {
    if let (Some(a), Some(b)) = (x.as_i64(), y.as_i64()) {
        return a == b;
    }
    if let (Some(a), Some(b)) = (x.as_u64(), y.as_u64()) {
        return a == b;
    }
    match (x.as_f64(), y.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Apply one mutation step (`add` / `remove` / `replace`) at the
/// last token of `tokens` inside `doc`. Returns the removed value
/// for `remove`. The root pointer (empty tokens) is handled by the
/// caller for `add`/`replace`; `remove` of the root is not a
/// defined operation result and is rejected by the caller.
#[allow(clippy::too_many_arguments)]
fn mutate_at(
    op_index: usize,
    pointer: &str,
    doc: &mut Value,
    tokens: &[String],
    op: &str,
    value: Option<Value>,
) -> Result<Option<Value>, PatchError> {
    let (last, parents) = tokens.split_last().expect("non-empty tokens");
    let mut cur = doc;
    for token in parents {
        cur = match cur {
            Value::Object(map) => map.get_mut(token).ok_or_else(|| PatchError::NotFound {
                op_index,
                pointer: pointer.to_string(),
            })?,
            Value::Array(arr) => {
                let idx = array_index(op_index, pointer, token)?;
                arr.get_mut(idx).ok_or_else(|| PatchError::NotFound {
                    op_index,
                    pointer: pointer.to_string(),
                })?
            }
            _ => {
                return Err(PatchError::NotFound {
                    op_index,
                    pointer: pointer.to_string(),
                });
            }
        };
    }
    match cur {
        Value::Object(map) => match op {
            "add" => {
                map.insert(last.clone(), value.expect("add carries a value"));
                Ok(None)
            }
            "remove" => map
                .remove(last)
                .map(Some)
                .ok_or_else(|| PatchError::NotFound {
                    op_index,
                    pointer: pointer.to_string(),
                }),
            "replace" => {
                if !map.contains_key(last) {
                    return Err(PatchError::NotFound {
                        op_index,
                        pointer: pointer.to_string(),
                    });
                }
                map.insert(last.clone(), value.expect("replace carries a value"));
                Ok(None)
            }
            _ => unreachable!(),
        },
        Value::Array(arr) => match op {
            "add" => {
                if last == "-" {
                    arr.push(value.expect("add carries a value"));
                    return Ok(None);
                }
                let idx = array_index(op_index, pointer, last)?;
                if idx > arr.len() {
                    return Err(PatchError::InvalidIndex {
                        op_index,
                        pointer: pointer.to_string(),
                    });
                }
                arr.insert(idx, value.expect("add carries a value"));
                Ok(None)
            }
            "remove" => {
                let idx = array_index(op_index, pointer, last)?;
                if idx >= arr.len() {
                    return Err(PatchError::InvalidIndex {
                        op_index,
                        pointer: pointer.to_string(),
                    });
                }
                Ok(Some(arr.remove(idx)))
            }
            "replace" => {
                let idx = array_index(op_index, pointer, last)?;
                if idx >= arr.len() {
                    return Err(PatchError::InvalidIndex {
                        op_index,
                        pointer: pointer.to_string(),
                    });
                }
                arr[idx] = value.expect("replace carries a value");
                Ok(None)
            }
            _ => unreachable!(),
        },
        _ => Err(PatchError::NotFound {
            op_index,
            pointer: pointer.to_string(),
        }),
    }
}

/// Apply an RFC 6902 JSON Patch to `target`, returning the patched
/// document. The patch is evaluated in order against a working
/// copy; **any failure aborts the whole patch** and `target` is
/// left untouched (atomicity, RFC 6902 §5) — there is no partial
/// application for a caller to observe.
pub fn apply_json_patch(target: &Value, patch: &Value) -> Result<Value, PatchError> {
    let ops = patch
        .as_array()
        .ok_or_else(|| PatchError::InvalidOperation {
            op_index: 0,
            reason: "patch document is not an array".to_string(),
        })?;
    let mut doc = target.clone();
    for (op_index, op_doc) in ops.iter().enumerate() {
        let invalid = |reason: &str| PatchError::InvalidOperation {
            op_index,
            reason: reason.to_string(),
        };
        let obj = op_doc
            .as_object()
            .ok_or_else(|| invalid("operation is not an object"))?;
        let op = obj
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("operation is missing its `op` member"))?;
        let path = obj
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("operation is missing its `path` member"))?;
        let tokens = pointer_tokens(op_index, path)?;
        match op {
            "add" | "replace" => {
                let value = obj
                    .get("value")
                    .cloned()
                    .ok_or_else(|| invalid("operation is missing its `value` member"))?;
                if tokens.is_empty() {
                    doc = value;
                } else {
                    mutate_at(op_index, path, &mut doc, &tokens, op, Some(value))?;
                }
            }
            "remove" => {
                if tokens.is_empty() {
                    return Err(invalid("remove of the document root is not defined"));
                }
                mutate_at(op_index, path, &mut doc, &tokens, "remove", None)?;
            }
            "move" | "copy" => {
                let from = obj
                    .get("from")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("operation is missing its `from` member"))?;
                let from_tokens = pointer_tokens(op_index, from)?;
                let value =
                    get_at(&doc, &from_tokens)
                        .cloned()
                        .ok_or_else(|| PatchError::NotFound {
                            op_index,
                            pointer: from.to_string(),
                        })?;
                if op == "move" {
                    if tokens.len() > from_tokens.len()
                        && tokens[..from_tokens.len()] == from_tokens[..]
                    {
                        return Err(PatchError::MoveIntoOwnChild { op_index });
                    }
                    if from_tokens.is_empty() {
                        return Err(invalid("move from the document root is not defined"));
                    }
                    mutate_at(op_index, from, &mut doc, &from_tokens, "remove", None)?;
                }
                if tokens.is_empty() {
                    doc = value;
                } else {
                    mutate_at(op_index, path, &mut doc, &tokens, "add", Some(value))?;
                }
            }
            "test" => {
                let expected = obj
                    .get("value")
                    .ok_or_else(|| invalid("operation is missing its `value` member"))?;
                let actual = get_at(&doc, &tokens);
                match actual {
                    Some(actual) if values_equal(actual, expected) => {}
                    _ => {
                        return Err(PatchError::TestFailed {
                            op_index,
                            pointer: path.to_string(),
                        });
                    }
                }
            }
            _ => return Err(invalid("unknown `op` name")),
        }
    }
    Ok(doc)
}

/// Apply an RFC 7396 JSON Merge Patch to `target` and return the
/// result. Neither input is mutated.
///
/// The algorithm is the RFC's own (§2): a non-object patch replaces
/// the target entirely (arrays included — Merge Patch has no
/// element-wise array merge); an object patch merges member by
/// member against the target object (a non-object target is first
/// treated as an empty object), where a `null` patch member removes
/// the target member and any other member merges recursively.
pub fn apply_merge_patch(target: &Value, patch: &Value) -> Value {
    let patch_obj = match patch.as_object() {
        Some(obj) => obj,
        None => return patch.clone(),
    };
    let mut result = match target.as_object() {
        Some(obj) => obj.clone(),
        None => serde_json::Map::new(),
    };
    for (key, patch_value) in patch_obj {
        if patch_value.is_null() {
            result.remove(key);
        } else {
            let merged = match result.get(key) {
                Some(existing) => apply_merge_patch(existing, patch_value),
                None => apply_merge_patch(&Value::Null, patch_value),
            };
            result.insert(key.clone(), merged);
        }
    }
    Value::Object(result)
}
