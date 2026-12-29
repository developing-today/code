//! Property projections over complete, authorized ID bindings. LIMIT applies
//! after grouping, duplicate elimination, sorting and offset.
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::canonical;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    select: Vec<Column>,
    #[serde(default)]
    order: Vec<Sort>,
    #[serde(default)]
    distinct: bool,
    #[serde(default)]
    skip: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sort {
    by: String,
    #[serde(default)]
    desc: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    #[serde(rename = "as")]
    alias: String,
    var: Option<String>,
    key: Option<String>,
    agg: Option<Aggregate>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Aggregate {
    Count,
    Sum,
    Min,
    Max,
    Avg,
    Collect,
}

fn name(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.trim() == s && !s.chars().any(char::is_control)
}

fn parse(view: &Value) -> Result<View> {
    // Serde's struct decoder also accepts positional arrays and would
    // otherwise silently interpret null var/key as COUNT(*).
    ensure!(view.is_object(), "expected view object");
    for field in ["select", "order"] {
        for item in view[field].as_array().into_iter().flatten() {
            ensure!(
                item.as_object()
                    .is_some_and(|m| m.values().all(|v| !v.is_null())),
                "expected view entry with non-null fields"
            );
        }
    }
    let parsed = View::deserialize(view)?;
    ensure!(
        (1..=32).contains(&parsed.select.len()),
        "expected 1..32 view columns"
    );
    ensure!(
        parsed.order.len() <= 32 && parsed.skip <= 100_000,
        "view order or offset limit"
    );
    let mut aliases = BTreeSet::new();
    for col in &parsed.select {
        ensure!(
            name(&col.alias) && aliases.insert(&col.alias),
            "invalid or duplicate view alias"
        );
        ensure!(
            match (&col.var, &col.key) {
                (Some(var), Some(key)) => name(var) && name(key),
                (None, None) => col.agg == Some(Aggregate::Count),
                _ => false,
            },
            "expected a field or count(*)"
        );
    }
    let mut sorted = BTreeSet::new();
    for order in &parsed.order {
        ensure!(
            aliases.contains(&order.by) && sorted.insert(&order.by),
            "expected a distinct projected alias for ordering"
        );
    }
    Ok(parsed)
}

pub(super) fn validate(view: &Value, known: &BTreeSet<&str>) -> Result<()> {
    for col in parse(view)?.select {
        if let Some(var) = col.var {
            ensure!(known.contains(var.as_str()), "unknown view variable");
        }
    }
    Ok(())
}

pub(super) fn fields(view: &Value) -> Vec<(&str, &str)> {
    view["select"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|col| Some((col["var"].as_str()?, col["key"].as_str()?)))
        .collect()
}

// Portable graph field values are booleans, safe integers and strings.
// A projected property with multiple asserted values may also be an array.
fn compare(a: &Value, b: &Value) -> Ordering {
    const fn rank(x: &Value) -> u8 {
        match x {
            Value::Bool(_) => 0,
            Value::Number(_) => 1,
            Value::String(_) => 2,
            Value::Array(_) => 3,
            Value::Object(_) => 4,
            Value::Null => 5,
        }
    }
    match (a, b) {
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&b.as_f64().unwrap_or_default()),
        (Value::String(a), Value::String(b)) => a.cmp(b),
        (Value::Array(a), Value::Array(b)) => a
            .iter()
            .zip(b)
            .map(|(x, y)| compare(x, y))
            .find(|c| !c.is_eq())
            .unwrap_or_else(|| a.len().cmp(&b.len())),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn scalar(mut values: Vec<Value>) -> Value {
    values.sort_by(compare);
    values.dedup();
    if values.len() <= 1 {
        values.pop().unwrap_or(Value::Null)
    } else {
        Value::Array(values)
    }
}

// The Avg arm divides in f64 by design: every input value is already
// bounded to the exactly representable range (< 2^53) by the checks in
// the loop below, and an average's result is an f64 whether or not the
// intermediate sum is. No more precise conversion exists to make.
#[allow(clippy::cast_precision_loss)] // bounded inputs, f64 average - see #30152
fn aggregate(agg: Aggregate, values: Vec<Value>) -> Result<Value> {
    match agg {
        Aggregate::Count => Ok(Value::from(values.len())),
        Aggregate::Collect => Ok(Value::Array(values)),
        Aggregate::Min => Ok(values.into_iter().min_by(compare).unwrap_or(Value::Null)),
        Aggregate::Max => Ok(values.into_iter().max_by(compare).unwrap_or(Value::Null)),
        Aggregate::Sum | Aggregate::Avg => {
            let mut sum = 0i128;
            for value in &values {
                let n = value.as_i64().context("expected integers for sum or avg")?;
                ensure!(n.unsigned_abs() < 1 << 53, "unsafe integer");
                sum += i128::from(n);
            }
            if agg == Aggregate::Avg {
                if values.is_empty() {
                    return Ok(Value::Null);
                }
                return Ok(Value::from(sum as f64 / values.len() as f64));
            }
            ensure!(
                sum.unsigned_abs() < 1 << 53,
                "sum exceeds portable integer range"
            );
            Ok(Value::from(i64::try_from(sum)?))
        }
    }
}

struct Group {
    row: Value,
    members: Vec<usize>,
}

pub(super) fn render(
    view: &Value,
    rows: &[Value],
    limit: usize,
    get: &mut impl FnMut(&Value, &str, &str) -> Result<Vec<Value>>,
) -> Result<Vec<Value>> {
    let view = parse(view)?;
    ensure!(
        rows.len() <= 100_000 && (1..=1000).contains(&limit),
        "view row limit"
    );
    let mut cells = 400_000usize;
    let mut bytes = 16usize << 20;
    let mut read = |row: &Value, col: &Column| -> Result<Vec<Value>> {
        let values = get(
            row,
            col.var.as_deref().context("missing field variable")?,
            col.key.as_deref().context("missing field key")?,
        )?;
        cells = cells
            .checked_sub(values.len().max(1))
            .context("view cell limit")?;
        bytes = bytes
            .checked_sub(serde_json::to_vec(&values)?.len() + col.alias.len())
            .context("view input exceeds 16 MiB")?;
        Ok(values)
    };
    let grouped = view.select.iter().any(|c| c.agg.is_some());
    let mut positions = BTreeMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for (i, binding) in rows.iter().enumerate() {
        let mut plain = Map::new();
        for col in view.select.iter().filter(|c| c.agg.is_none()) {
            plain.insert(col.alias.clone(), scalar(read(binding, col)?));
        }
        let row = Value::Object(plain);
        if grouped {
            let index = *positions.entry(canonical(&row)?).or_insert_with(|| {
                groups.push(Group {
                    row,
                    members: Vec::new(),
                });
                groups.len() - 1
            });
            groups[index].members.push(i);
        } else {
            groups.push(Group {
                row,
                members: Vec::new(),
            });
        }
    }
    // Only a global aggregate has a group when no bindings matched.
    if rows.is_empty() && view.select.iter().all(|c| c.agg.is_some()) {
        groups.push(Group {
            row: Value::Object(Map::new()),
            members: Vec::new(),
        });
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    let mut materialized = 16usize << 20;
    for Group { mut row, members } in groups {
        for col in &view.select {
            let Some(agg) = col.agg else { continue };
            row[col.alias.as_str()] = if col.var.is_none() {
                Value::from(members.len())
            } else {
                let mut values = Vec::new();
                for &i in &members {
                    values.extend(read(&rows[i], col)?);
                }
                aggregate(agg, values)?
            };
        }
        let key = canonical(&row)?;
        materialized = materialized
            .checked_sub(key.len())
            .context("view exceeds 16 MiB")?;
        if !view.distinct || seen.insert(key) {
            result.push(row);
        }
    }
    // Stable sort preserves traversal order on ties. Missing values sort
    // last with either direction, independent of the property type.
    if !view.order.is_empty() {
        result.sort_by(|a, b| {
            for sort in &view.order {
                let (x, y) = (&a[sort.by.as_str()], &b[sort.by.as_str()]);
                let mut cmp = compare(x, y);
                if sort.desc && !x.is_null() && !y.is_null() {
                    cmp = cmp.reverse();
                }
                if !cmp.is_eq() {
                    return cmp;
                }
            }
            Ordering::Equal
        });
    }
    Ok(result.into_iter().skip(view.skip).take(limit).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(view: &Value, rows: &[Value], limit: usize) -> Result<Vec<Value>> {
        validate(view, &BTreeSet::from(["e"]))?;
        render(view, rows, limit, &mut |row, _, key| {
            Ok(row[key].as_array().cloned().unwrap_or_default())
        })
    }

    #[test]
    fn test_group_order_and_page() -> Result<()> {
        // Oracle: the two A rows contribute three values and the one B
        // row contributes one. LIMIT must not truncate the input relation.
        let mut view = json!({"select":[{"var":"e","key":"team","as":"t"},
            {"var":"e","key":"score","as":"total","agg":"sum"},
            {"var":"e","key":"score","as":"mean","agg":"avg"},
            {"var":"e","key":"score","as":"n","agg":"count"},
            {"as":"rows","agg":"count"}],"order":[{"by":"total","desc":true}]});
        let rows = [
            json!({"team":["A"],"score":[2,3]}),
            json!({"team":["B"],"score":[8]}),
            json!({"team":["A"],"score":[10]}),
        ];
        assert_eq!(
            run(&view, &rows, 1)?,
            vec![json!({"t":"A","total":15,"mean":5.0,"n":3,"rows":2})]
        );
        view["skip"] = json!(1);
        assert_eq!(run(&view, &rows, 1)?[0]["t"], "B");
        assert_eq!(run(&view, &[], 1)?, [] as [serde_json::Value; 0]);
        Ok(())
    }

    #[test]
    fn test_projection_missing_multivalue_and_distinct() -> Result<()> {
        // Oracle: 10 precedes 2 numerically in descending order, missing
        // scores sort last, and assertions coalesce before DISTINCT.
        let view = json!({"select":[{"var":"e","key":"v","as":"v"}],
            "distinct":true,"order":[{"by":"v","desc":true}]});
        let rows = [
            json!({}),
            json!({"v":[2]}),
            json!({"v":[10]}),
            json!({"v":[10,10]}),
            json!({"v":[3,1,3]}),
        ];
        assert_eq!(
            run(&view, &rows, 10)?,
            vec![
                json!({"v":[1,3]}),
                json!({"v":10}),
                json!({"v":2}),
                json!({"v":null})
            ]
        );
        assert_eq!(fields(&view), vec![("e", "v")]);
        Ok(())
    }

    #[test]
    fn test_empty_global_group_and_invalid_fields() -> Result<()> {
        // Oracle: an empty global group has zero rows and no extrema.
        let view = json!({"select":[{"as":"n","agg":"count"},
            {"var":"e","key":"v","as":"min","agg":"min"},
            {"var":"e","key":"v","as":"list","agg":"collect"}]});
        assert_eq!(
            run(&view, &[], 1)?,
            vec![json!({"n":0,"min":null,"list":[]})]
        );
        for invalid in [
            json!({"select":[{"agg":"count","as":"n","var":null}]}),
            json!({"select":[{"agg":"count","as":"n"}],"order":[{"by":"missing"}]}),
            json!({"select":[{"agg":"sum","as":"s"}]}),
            json!({"select":[{"var":"other","key":"v","as":"v"}]}),
            json!({"select":[{"agg":"count","as":"n"},{"agg":"count","as":"n"}]}),
        ] {
            assert!(run(&invalid, &[], 1).is_err());
        }
        assert!(aggregate(Aggregate::Sum, vec![json!("x")]).is_err());
        assert!(
            aggregate(
                Aggregate::Sum,
                vec![json!(9_007_199_254_740_991_i64), json!(1)]
            )
            .is_err()
        );
        Ok(())
    }
}
