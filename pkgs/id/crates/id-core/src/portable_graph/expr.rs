//! Bounded predicates on matched descriptor fields and assertions.
//! A comparison is true when at least one pair of present values matches.
//! In particular, use NOT (x = v) to require that no value is equal to v.

use std::collections::BTreeSet;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

fn field(reference: &Value) -> Result<(&str, &str)> {
    let var = reference["var"]
        .as_str()
        .context("expected predicate variable")?;
    let key = reference["key"]
        .as_str()
        .context("expected predicate field")?;
    Ok((var, key))
}

fn check_field(reference: &Value, known: &BTreeSet<&str>) -> Result<()> {
    let (var, key) = field(reference)?;
    ensure!(
        reference.as_object().is_some_and(|obj| obj.len() == 2)
            && known.contains(var)
            && [var, key].iter().all(|s| {
                (1..=128).contains(&s.len())
                    && s.trim() == *s
                    && !s.chars().any(|c| {
                        c.is_control()
                            || crate::is_format_char(c)
                            || (c.is_whitespace() && c != ' ')
                    })
            }),
        "invalid field or unknown predicate variable"
    );
    Ok(())
}

fn scalar(value: &Value) -> bool {
    value.is_boolean()
        || value.as_i64().is_some_and(|n| n.unsigned_abs() < 1 << 53)
        || value.as_str().is_some_and(|s| s.len() <= 4096)
}

fn check(expr: &Value, known: &BTreeSet<&str>, depth: usize, nodes: &mut usize) -> Result<()> {
    *nodes += 1;
    ensure!(
        depth <= 12 && *nodes <= 64,
        "predicate tree exceeds 12 levels or 64 nodes"
    );
    let obj = expr.as_object().context("expected predicate object")?;
    if let Some(parts) = obj.get("and").or_else(|| obj.get("or")) {
        let parts = parts.as_array().context("expected predicate list")?;
        ensure!(
            obj.len() == 1 && !parts.is_empty(),
            "invalid boolean predicate"
        );
        for part in parts {
            check(part, known, depth + 1, nodes)?;
        }
        return Ok(());
    }
    if let Some(part) = obj.get("not") {
        ensure!(obj.len() == 1, "unexpected NOT fields");
        return check(part, known, depth + 1, nodes);
    }
    check_field(&expr["left"], known)?;
    let op = expr["op"].as_str().context("missing predicate operator")?;
    if op == "exists" {
        ensure!(obj.len() == 2, "exists takes only a field");
        return Ok(());
    }
    let right = obj.get("right").context("missing predicate operand")?;
    ensure!(obj.len() == 3, "unexpected comparison fields");
    if op == "in" {
        let list = right.as_array().context("expected membership list")?;
        ensure!(
            (1..=64).contains(&list.len()) && list.iter().all(scalar),
            "expected 1..64 scalars"
        );
        return Ok(());
    }
    ensure!(
        matches!(
            op,
            "eq" | "ne" | "lt" | "le" | "gt" | "ge" | "contains" | "starts" | "ends"
        ),
        "unknown predicate operator"
    );
    if right.is_object() {
        return check_field(right, known);
    }
    ensure!(
        scalar(right),
        "expected a safe integer, boolean or short string"
    );
    match op {
        "contains" | "starts" | "ends" => ensure!(right.is_string(), "expected string operand"),
        "lt" | "le" | "gt" | "ge" => ensure!(!right.is_boolean(), "cannot order booleans"),
        _ => {}
    }
    Ok(())
}

/// Validate the entire expression, even branches skipped at execution time.
pub(super) fn validate(expr: &Value, known: &BTreeSet<&str>) -> Result<()> {
    let mut nodes = 0;
    check(expr, known, 1, &mut nodes)?;
    ensure!(
        super::canonical(expr)?.len() <= 16 << 10,
        "predicate exceeds 16 KiB"
    );
    Ok(())
}

/// Collect all field dependencies of a validated expression, including RHS references.
pub(super) fn fields(expr: &Value) -> Vec<(&str, &str)> {
    fn visit<'a>(expr: &'a Value, output: &mut Vec<(&'a str, &'a str)>) {
        if let Some(parts) = expr
            .get("and")
            .or_else(|| expr.get("or"))
            .and_then(Value::as_array)
        {
            for part in parts {
                visit(part, output);
            }
        } else if let Some(part) = expr.get("not") {
            visit(part, output);
        } else {
            for item in [&expr["left"], &expr["right"]] {
                if let Ok(pair) = field(item) {
                    output.push(pair);
                }
            }
        }
    }
    let mut result = Vec::new();
    visit(expr, &mut result);
    result
}

fn compare(op: &str, a: &Value, b: &Value) -> bool {
    match op {
        "eq" | "in" => a == b,
        "ne" => a != b,
        "starts" | "ends" | "contains" => {
            let Some((s, needle)) = a.as_str().zip(b.as_str()) else {
                return false;
            };
            match op {
                "starts" => s.starts_with(needle),
                "ends" => s.ends_with(needle),
                _ => s.contains(needle),
            }
        }
        _ => {
            let order = a
                .as_i64()
                .zip(b.as_i64())
                .map(|(x, y)| x.cmp(&y))
                .or_else(|| a.as_str().zip(b.as_str()).map(|(x, y)| x.cmp(y)));
            order.is_some_and(|o| match op {
                "lt" => o.is_lt(),
                "le" => o.is_le(),
                "gt" => o.is_gt(),
                "ge" => o.is_ge(),
                _ => false,
            })
        }
    }
}

fn spend(remaining: &mut usize) -> Result<()> {
    *remaining = remaining
        .checked_sub(1)
        .context("predicate work limit exceeded")?;
    Ok(())
}

/// Evaluate a validated expression with a host-supplied field lookup. A missing
/// field yields an empty vector. Charge both visited nodes and pair comparisons.
pub(super) fn test<'a>(
    expr: &'a Value,
    get: &mut impl FnMut(&'a str, &'a str) -> Result<Vec<Value>>,
    remaining: &mut usize,
) -> Result<bool> {
    spend(remaining)?;
    for (tag, stop) in [("and", false), ("or", true)] {
        if let Some(children) = expr[tag].as_array() {
            for child in children {
                if test(child, get, remaining)? == stop {
                    return Ok(stop);
                }
            }
            return Ok(!stop);
        }
    }
    if let Some(child) = expr.get("not") {
        return Ok(!test(child, get, remaining)?);
    }
    let (var, key) = field(&expr["left"])?;
    let left = get(var, key)?;
    let op = expr["op"].as_str().context("missing predicate operator")?;
    if op == "exists" || left.is_empty() {
        return Ok(!left.is_empty());
    }
    let rhs = &expr["right"];
    let values;
    let right: &[Value] = if rhs.is_object() {
        let (v, k) = field(rhs)?;
        values = get(v, k)?;
        &values
    } else if let Some(list) = rhs.as_array() {
        list
    } else {
        std::slice::from_ref(rhs)
    };
    for a in &left {
        for b in right {
            spend(remaining)?;
            if compare(op, a, b) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_boolean_fields_and_budget() -> Result<()> {
        // Oracle: only the second score beats the threshold. The absent
        // field fails EXISTS. Six nodes and five comparisons are visited.
        let score = json!({"var":"e","key":"score"});
        let threshold = json!({"var":"a","key":"min"});
        let missing = json!({"var":"a","key":"missing"});
        let expr = json!({"and":[
            {"op":"ge","left":score,"right":threshold},
            {"not":{"op":"exists","left":missing}},
            {"or":[{"op":"in","left":score,"right":[9,"1"]},{"op":"exists","left":missing}]}
        ]});
        validate(&expr, &BTreeSet::from(["a", "e"]))?;
        assert_eq!(
            fields(&expr),
            [
                ("e", "score"),
                ("a", "min"),
                ("a", "missing"),
                ("e", "score"),
                ("a", "missing")
            ]
        );
        let mut get = |_: &str, k: &str| {
            Ok(match k {
                "score" => vec![json!(1), json!(9)],
                "min" => vec![json!(7)],
                _ => vec![],
            })
        };
        let mut remaining = 11;
        assert!(test(&expr, &mut get, &mut remaining)?);
        assert_eq!(remaining, 0);
        let mut short = 10;
        assert!(test(&expr, &mut get, &mut short).is_err());
        Ok(())
    }

    #[test]
    fn test_scalar_operators() {
        // Oracle: typed equality, integer order, and case-sensitive Unicode strings.
        assert!(!compare("eq", &json!(true), &json!(1)));
        assert!(compare("ne", &json!("5"), &json!(5)));
        assert!(!compare("gt", &json!("5"), &json!(1)));
        assert!(compare("le", &json!(-3), &json!(-3)));
        assert!(compare("lt", &json!(-1), &json!(1)));
        for (op, text) in [("starts", "C"), ("contains", "af"), ("ends", "é")] {
            assert!(compare(op, &json!("Café"), &json!(text)));
        }
    }

    #[test]
    fn test_malformed_expressions() {
        // Oracle: every branch is checked before any short-circuit execution.
        let field = json!({"var":"a","key":"x"});
        let valid = json!({"op":"exists","left":field});
        let known = BTreeSet::from(["a"]);
        for invalid in [
            json!({"or":[]}),
            json!({"not":valid,"and":[valid]}),
            json!({"op":"eq","left":field,"right":{"var":"b","key":"x"}}),
            json!({"op":"in","left":field,"right":[null]}),
            json!({"op":"eq","left":field,"right":9_007_199_254_740_992_i64}),
            json!({"op":"exists","left":field,"right":false}),
            json!({"op":"bogus","left":field,"right":false}),
        ] {
            assert!(validate(&json!({"or":[valid,invalid]}), &known).is_err());
        }
        let mut nested = valid;
        for _ in 0..12 {
            nested = json!({"not":nested});
        }
        assert!(validate(&nested, &known).is_err());
    }
}
