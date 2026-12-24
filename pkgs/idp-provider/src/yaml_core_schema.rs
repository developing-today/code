//! YAML 1.2.2 Core Schema conformance (#25308).
//!
//! Oracle: YAML 1.2.2 §10.3.2 (Core Schema tag resolution). Plain
//! scalars resolve against exactly the core-schema regular
//! expressions:
//! - `null` values: `~`, `null`, `Null`, `NULL`, and the empty
//!   scalar;
//! - booleans: `true`, `True`, `TRUE`, `false`, `False`, `FALSE` —
//!   the YAML 1.1 spellings `y|n|yes|no|on|off` (and their case
//!   variants) are plain strings under 1.2.2 and must NOT be
//!   coerced to booleans;
//! - integers: `[-+]?[0-9]+`, octal `0o[0-7]+`, hex `0x[0-9a-fA-F]+`
//!   — leading-zero forms such as `0755` are strings, not octals;
//! - floats: the core-schema float expression including `.inf` /
//!   `.nan` spellings.
//!
//! The module also bounds alias expansion (§7.1): expanding a
//! document whose anchors are aliased repeatedly must stop at a
//! caller-supplied node budget instead of materialising an
//! exponential tree (the "billion laughs" shape).

/// How a plain scalar resolves under the Core Schema.
#[derive(Debug, Clone, PartialEq)]
pub enum Scalar {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

fn is_core_null(s: &str) -> bool {
    matches!(s, "" | "~" | "null" | "Null" | "NULL")
}

fn core_bool(s: &str) -> Option<bool> {
    match s {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

/// YAML 1.1 boolean spellings that 1.2.2 deliberately dropped.
/// Exposed so adapters can lint for them explicitly.
pub fn is_yaml11_bool_spelling(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "y" | "n" | "yes" | "no" | "on" | "off"
    ) && !matches!(s, "true" | "True" | "TRUE" | "false" | "False" | "FALSE")
}

fn parse_core_int(s: &str) -> Option<i64> {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1i64, s.strip_prefix('+').unwrap_or(s)),
    };
    if let Some(hex) = digits.strip_prefix("0x") {
        if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return i64::from_str_radix(hex, 16).ok().map(|v| sign * v);
        }
        return None;
    }
    if let Some(oct) = digits.strip_prefix("0o") {
        if !oct.is_empty() && oct.chars().all(|c| ('0'..='7').contains(&c)) {
            return i64::from_str_radix(oct, 8).ok().map(|v| sign * v);
        }
        return None;
    }
    // Core-schema decimal: `0` or a non-zero-led digit run. A
    // leading zero on a multi-digit run ("0755", "0123") is NOT an
    // integer under 1.2.2 — it resolves as a string.
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    digits.parse::<i64>().ok().map(|v| sign * v)
}

fn parse_core_float(s: &str) -> Option<f64> {
    match s {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Some(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => return Some(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Some(f64::NAN),
        _ => {}
    }
    // Core-schema float: [-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?
    // with the requirement that a '.' or an exponent is present.
    let body = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (mantissa, exp) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    if let Some(exp) = exp {
        let exp_digits = exp.strip_prefix(['-', '+']).unwrap_or(exp);
        if exp_digits.is_empty() || !exp_digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let has_dot = mantissa.contains('.');
    if !has_dot && exp.is_none() {
        return None;
    }
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (mantissa, None),
    };
    if int_part.is_empty() && frac_part == Some("") {
        return None;
    }
    if !int_part.is_empty() && !int_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(frac) = frac_part {
        if !frac.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    if int_part.len() > 1 && int_part.starts_with('0') {
        return None;
    }
    s.parse::<f64>().ok()
}

/// Resolve a plain scalar under the YAML 1.2.2 Core Schema.
pub fn resolve_plain_scalar(s: &str) -> Scalar {
    if is_core_null(s) {
        return Scalar::Null;
    }
    if let Some(b) = core_bool(s) {
        return Scalar::Bool(b);
    }
    if let Some(i) = parse_core_int(s) {
        return Scalar::Int(i);
    }
    if let Some(f) = parse_core_float(s) {
        return Scalar::Float(f);
    }
    Scalar::Str(s.to_string())
}

/// A document node for alias-expansion accounting: anchors are
/// defined once and referenced by alias, mirroring §7.1.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Scalar(String),
    Seq(Vec<Node>),
    /// Reference to the anchor index in the document's anchor table.
    Alias(usize),
}

/// Error returned when alias expansion exceeds the node budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpansionBudgetExceeded {
    /// The budget that was exceeded.
    pub budget: usize,
}

/// Count the fully-expanded node total of `node`, resolving
/// aliases against `anchors`, stopping with
/// [`ExpansionBudgetExceeded`] as soon as the running total passes
/// `budget`. Each alias occurrence counts its anchored subtree in
/// full — that is the expansion a naive materialiser would build.
pub fn expanded_node_count(
    node: &Node,
    anchors: &[Node],
    budget: usize,
) -> Result<usize, ExpansionBudgetExceeded> {
    fn count(
        node: &Node,
        anchors: &[Node],
        budget: usize,
        depth: usize,
    ) -> Result<usize, ExpansionBudgetExceeded> {
        if depth > 128 {
            return Err(ExpansionBudgetExceeded { budget });
        }
        match node {
            Node::Scalar(_) => Ok(1),
            Node::Seq(items) => {
                let mut total = 1usize;
                for item in items {
                    total += count(item, anchors, budget, depth + 1)?;
                    if total > budget {
                        return Err(ExpansionBudgetExceeded { budget });
                    }
                }
                Ok(total)
            }
            Node::Alias(idx) => {
                let target = anchors
                    .get(*idx)
                    .ok_or(ExpansionBudgetExceeded { budget })?;
                count(target, anchors, budget, depth + 1)
            }
        }
    }
    count(node, anchors, budget, 0)
}
