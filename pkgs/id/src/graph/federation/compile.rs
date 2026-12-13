//! Split a validated MATCH into exact-relation queries. The origin joins
//! descriptor IDs only. A remote predicate is evaluated on the serving
//! collection, so its signed result is an assertion by that peer.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};

use id_core::portable_graph::{digest, query};

const MAX_WORK: usize = 100_000;

fn columns(hop: &Value) -> Result<[&str; 3]> {
    Ok([
        hop["from"].as_str().context("missing from variable")?,
        hop["edge"].as_str().context("missing edge variable")?,
        hop["to"].as_str().context("missing to variable")?,
    ])
}

fn projection(request: &Value) -> Result<Vec<&str>> {
    request["return"]
        .as_array()
        .context("missing projection")?
        .iter()
        .map(|v| v.as_str().context("expected projected variable"))
        .collect()
}

/// Apply the same disclosure boundary when planning, serving and checking
/// answers. An unrestricted scan has no relation to authorize. Views can
/// expose literals even if an operator has granted only ID projections.
pub(super) fn remote_hops(request: &Value) -> Result<&[Value]> {
    query::neighborhood(request)?;
    let hops = request["match"].as_array().context("missing pattern")?;
    ensure!(
        request.get("view").is_none() && request.get("scan").is_none() && !hops.is_empty(),
        "federation requires a link pattern returning IDs only"
    );
    ensure!(
        hops.iter().all(|hop| hop["relation"].is_string()),
        "federation requires an exact relation per hop"
    );
    Ok(hops)
}

/// Conjunctions can be partitioned. Disjunctions and negations must stay
/// intact, including when their children refer to different variables.
fn conjuncts<'a>(expr: &'a Value, out: &mut Vec<&'a Value>) {
    if let Some(children) = expr["and"].as_array() {
        for child in children {
            conjuncts(child, out);
        }
    } else {
        out.push(expr);
    }
}

/// Preserve each hop's orientation and expose only bindings and complete
/// clauses involving that hop. Project each variable exactly once, even
/// when the same variable is at both ends of a loop.
pub(super) fn fragments(request: &Value) -> Result<Vec<Value>> {
    let hops = remote_hops(request)?;
    let mut clauses = Vec::new();
    if let Some(expr) = request.get("filter") {
        conjuncts(expr, &mut clauses);
    }
    let scope: Vec<_> = clauses.iter().map(|c| query::filter_variables(c)).collect();
    let mut covered = vec![false; clauses.len()];
    let mut parts = Vec::new();
    for hop in hops {
        let vars = columns(hop)?;
        let mut bind = Map::new();
        for name in vars {
            if let Some(value) = request["bind"].get(name) {
                bind.insert(name.to_string(), value.clone());
            }
        }
        let filters: Vec<_> = request["where"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["var"].as_str().is_some_and(|v| vars.contains(&v)))
            .collect();
        let output = if vars[0] == vars[2] {
            &vars[..2]
        } else {
            &vars[..]
        };
        let mut part = json!({
            "match": [hop], "bind": bind, "where": filters,
            "return": output, "limit": 1000
        });
        let mut predicates = Vec::new();
        for (index, names) in scope.iter().enumerate() {
            if names.iter().all(|name| vars.contains(name)) {
                covered[index] = true;
                predicates.push(clauses[index]);
            }
        }
        match predicates.as_slice() {
            [] => {}
            [one] => part["filter"] = (**one).clone(),
            _ => part["filter"] = json!({"and":predicates}),
        }
        query::neighborhood(&part)?;
        parts.push(part);
    }
    ensure!(
        covered.iter().all(|c| *c),
        "a filter compares variables on separate hops, use a whole query without --split"
    );
    Ok(parts)
}

/// Enforce one responder's requested projection, limit and all checkable
/// constraints. The peer may be answering a full query or one fragment.
pub(super) fn validate_rows(fragment: &Value, rows: &[Value]) -> Result<()> {
    remote_hops(fragment)?;
    ensure!(
        rows.len() as u64 <= fragment["limit"].as_u64().unwrap_or(100),
        "peer exceeded row limit"
    );
    check_rows(fragment, rows)
}

fn check_rows(request: &Value, rows: &[Value]) -> Result<()> {
    let output = projection(request)?;
    let hops = request["match"].as_array().context("missing pattern")?;
    for row in rows {
        let fields = row.as_object().context("expected an ID binding")?;
        ensure!(fields.len() == output.len(), "unexpected projection size");
        for &name in &output {
            digest(row[name].as_str().context("expected projected ID")?)?;
            if let Some(id) = request["bind"].get(name) {
                ensure!(id == &row[name], "peer contradicted a bound ID");
            }
        }
        for p in request["where"].as_array().into_iter().flatten() {
            if p["key"] == "id"
                && let Some(id) = row.get(p["var"].as_str().context("expected predicate variable")?)
            {
                ensure!(id == &p["value"], "peer contradicted an ID predicate");
            }
        }
        let mut seen = BTreeSet::new();
        for hop in hops {
            if let Some(id) = row.get(hop["edge"].as_str().context("expected edge variable")?) {
                ensure!(
                    seen.insert(id.as_str().context("expected edge ID")?),
                    "peer repeated an edge"
                );
            }
        }
    }
    Ok(())
}

type Triple<'a> = [&'a str; 3];

/// Index each fragment by all the columns bound by earlier hops. The
/// validated pattern order guarantees at least one join column after the
/// first hop, including when the new endpoint is an earlier edge.
struct Step<'a> {
    names: Triple<'a>,
    common: Vec<usize>,
    groups: BTreeMap<Vec<&'a str>, Vec<Triple<'a>>>,
}

struct Join<'a> {
    output: Vec<&'a str>,
    rows: BTreeSet<Vec<&'a str>>,
    limit: usize,
    remaining: usize,
}

impl<'a> Join<'a> {
    fn walk(
        &mut self,
        steps: &[Step<'a>],
        ids: &BTreeMap<&'a str, &'a str>,
        used: &mut Vec<&'a str>,
    ) -> Result<()> {
        let Some((step, rest)) = steps.split_first() else {
            let projected = self
                .output
                .iter()
                .map(|name| ids.get(name).copied().context("missing output binding"))
                .collect::<Result<Vec<_>>>()?;
            self.rows.insert(projected);
            return Ok(());
        };
        let key = step
            .common
            .iter()
            .map(|&i| {
                ids.get(step.names[i])
                    .copied()
                    .context("missing join binding")
            })
            .collect::<Result<Vec<_>>>()?;
        if let Some(group) = step.groups.get(&key) {
            for triple in group {
                self.remaining = self
                    .remaining
                    .checked_sub(1)
                    .context("federated join work limit")?;
                let edge = triple[1];
                if used.contains(&edge) {
                    continue;
                }
                let mut next = ids.clone();
                next.extend(step.names.into_iter().zip(triple.iter().copied()));
                used.push(edge);
                self.walk(rest, &next, used)?;
                used.pop();
                if self.rows.len() == self.limit {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// Combine per-hop candidate sets, independent of responder order. A work
/// limit is an error, never a silently incomplete answer.
pub(super) fn join(request: &Value, rows: &[Vec<Value>]) -> Result<Value> {
    let parts = fragments(request)?;
    ensure!(rows.len() == parts.len(), "missing or extra candidate sets");
    let mut remaining = MAX_WORK;
    let mut steps = Vec::new();
    let mut bound = BTreeSet::<&str>::new();
    for (part, candidates) in parts.iter().zip(rows) {
        remaining = remaining
            .checked_sub(candidates.len())
            .context("too many federated rows")?;
        check_rows(part, candidates)?;
        let names = columns(&part["match"][0])?;
        let common: Vec<_> = (0..3).filter(|&i| bound.contains(names[i])).collect();
        let mut triples = BTreeSet::new();
        for row in candidates {
            let get = |name: &str| row[name].as_str().context("missing ID");
            triples.insert([get(names[0])?, get(names[1])?, get(names[2])?]);
        }
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for triple in triples {
            let key: Vec<_> = common.iter().map(|&i| triple[i]).collect();
            groups.entry(key).or_default().push(triple);
        }
        bound.extend(names);
        steps.push(Step {
            names,
            common,
            groups,
        });
    }
    let mut search = Join {
        output: projection(request)?,
        rows: BTreeSet::new(),
        limit: usize::try_from(request["limit"].as_u64().unwrap_or(100))?,
        remaining,
    };
    search.walk(&steps, &BTreeMap::new(), &mut Vec::new())?;
    let mut result = Vec::new();
    for ids in search.rows {
        let row = search
            .output
            .iter()
            .zip(ids)
            .map(|(&name, id)| (name.to_string(), Value::from(id)))
            .collect::<Map<_, _>>();
        result.push(Value::Object(row));
    }
    Ok(Value::Array(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::{Objects, cid, file, link, validate};

    fn add(store: &mut Objects, obj: Value) -> Result<String> {
        let id = validate(&obj)?;
        store.insert(id.clone(), obj);
        Ok(id)
    }

    #[test]
    fn test_join_across_peers() -> Result<()> {
        // Oracle: with identical endpoint descriptors the two peer fragments
        // must produce the same path as a single combined collection.
        let mut left = Objects::new();
        let mut right = Objects::new();
        let a = add(&mut left, file(&cid(b"a"), 1, "A", &[], "text")?)?;
        let shared = file(&cid(b"b"), 1, "B", &[], "text")?;
        let b = add(&mut left, shared.clone())?;
        add(&mut right, shared)?;
        let c = add(&mut right, file(&cid(b"c"), 1, "C", &[], "text")?)?;
        add(&mut left, link(&a, "cites", &b, "", false)?)?;
        add(&mut right, link(&b, "supports", &c, "", false)?)?;
        let request = json!({
            "match":[{"from":"a","edge":"e","to":"b","relation":"cites"},
                     {"from":"b","edge":"s","to":"c","relation":"supports"}],
            "where":[{"var":"c","key":"label","value":"C"}],
            "bind":{"a":a},"return":["a","c"],"limit":4
        });
        let parts = fragments(&request)?;
        assert_eq!(parts[0]["where"], json!([]));
        assert_eq!(parts[1]["bind"], json!({}));
        assert_eq!(parts[1]["where"], request["where"]);
        assert_eq!(parts[0]["limit"], 1000);
        let first = query::query(&left, &parts[0])?[0].clone();
        let last = query::query(&right, &parts[1])?[0].clone();
        validate_rows(&parts[0], std::slice::from_ref(&first))?;
        let actual = join(&request, &[vec![first.clone(), first], vec![last]])?;
        left.extend(right);
        assert_eq!(actual, json!([{"a":a,"c":c}]));
        assert_eq!(actual, query::query(&left, &request)?);
        Ok(())
    }

    #[test]
    fn test_predicates_stay_with_their_variables() -> Result<()> {
        // Oracle: each branch sees exactly the clauses it can resolve.
        // A comparison, OR or NOT spanning two hops must never disappear
        // or be broken into stronger/weaker fragment predicates.
        let a = json!({"op":"starts","left":{"var":"a","key":"label"},"right":"A"});
        let c = json!({"op":"ge","left":{"var":"c","key":"score"},"right":90});
        let shared = json!({"op":"exists","left":{"var":"b","key":"status"}});
        let mut request = json!({
            "match":[{"from":"a","edge":"e","to":"b","relation":"cites"},
                     {"from":"b","edge":"s","to":"c","relation":"supports"}],
            "filter":{"and":[{"or":[a,shared]},{"not":c},shared]},"return":["a","c"]
        });
        let parts = fragments(&request)?;
        assert_eq!(
            parts[0]["filter"],
            json!({"and":[{"or":[a,shared]},shared]})
        );
        assert_eq!(parts[1]["filter"], json!({"and":[{"not":c},shared]}));
        for filter in [
            json!({"op":"eq","left":{"var":"a","key":"score"},"right":{"var":"c","key":"score"}}),
            json!({"or":[a,c]}),
            json!({"not":{"and":[a,c]}}),
        ] {
            request["filter"] = filter;
            assert_eq!(super::super::policy::relations(&request)?.len(), 2);
            assert!(fragments(&request).is_err());
        }
        Ok(())
    }

    #[test]
    fn test_link_endpoint_becomes_self_loop_edge() -> Result<()> {
        // Oracle: the pure full snapshot and the split join must return
        // the same referenced loop. A different loop cannot satisfy e.
        let mut objects = Objects::new();
        let a = add(&mut objects, file(&cid(b"a"), 1, "A", &[], "text")?)?;
        let b = add(&mut objects, file(&cid(b"b"), 1, "B", &[], "text")?)?;
        let e = add(&mut objects, link(&b, "loop", &b, "", false)?)?;
        add(&mut objects, link(&a, "loop", &a, "", false)?)?;
        add(&mut objects, link(&a, "ref", &e, "", false)?)?;
        let request = json!({
            "match":[{"from":"a","edge":"p","to":"e","relation":"ref"},
                     {"from":"b","edge":"e","to":"b","relation":"loop"}],
            "return":["a","b","e"]
        });
        let parts = fragments(&request)?;
        assert_eq!(parts[1]["return"], json!(["b", "e"]));
        let mut rows = Vec::new();
        for part in &parts {
            let found: Vec<Value> = serde_json::from_value(query::query(&objects, part)?)?;
            validate_rows(part, &found)?;
            rows.push(found);
        }
        let actual = join(&request, &rows)?;
        assert_eq!(actual, json!([{"a":a,"b":b,"e":e}]));
        assert_eq!(actual, query::query(&objects, &request)?);
        Ok(())
    }

    #[test]
    fn test_trail_and_join_keys() -> Result<()> {
        // Oracle: both shared bindings must agree, an edge can become a
        // later endpoint, and a repeated edge cannot be a second hop.
        let a = cid(b"a");
        let b = cid(b"b");
        let e = cid(b"e");
        let s = cid(b"s");
        let t = cid(b"t");
        let request = json!({
            "match":[{"from":"a","edge":"e","to":"b","relation":"cites"},
                     {"from":"b","edge":"s","to":"e","relation":"supports"}],
            "return":["s"],"limit":1
        });
        let first = json!({"a":a,"e":e,"b":b});
        let invalid = vec![json!({"b":a,"s":s,"e":e}), json!({"b":b,"s":e,"e":e})];
        assert_eq!(join(&request, &[vec![first.clone()], invalid])?, json!([]));
        let mut rest = vec![json!({"b":b,"s":s,"e":e}), json!({"b":b,"s":t,"e":e})];
        let result = join(&request, &[vec![first.clone()], rest.clone()])?;
        rest.reverse();
        assert_eq!(result, join(&request, &[vec![first], rest])?);
        assert_eq!(result.as_array().map(Vec::len), Some(1));
        Ok(())
    }

    #[test]
    fn test_malformed_and_contradictory_peers() -> Result<()> {
        // Oracle: a wire answer cannot extend a projection, contradict
        // the request, substitute a malformed ID, or ignore its limit.
        let a = cid(b"a");
        let other = cid(b"other");
        let mut request = json!({
            "match":[{"from":"a","edge":"e","to":"b","relation":"r"}],
            "bind":{"a":a},"return":["a"],"limit":1
        });
        validate_rows(&request, &[json!({"a":a})])?;
        assert!(validate_rows(&request, &[json!({"a":other})]).is_err());
        assert!(validate_rows(&request, &[json!({"a":a,"b":other})]).is_err());
        assert!(validate_rows(&request, &[json!({"b":a})]).is_err());
        assert!(validate_rows(&request, &[json!({"a":a}), json!({"a":a})]).is_err());
        request["bind"] = json!({});
        assert!(validate_rows(&request, &[json!({"a":"not an ID"})]).is_err());
        assert!(join(&request, &[]).is_err());
        request["match"][0] = json!({"from":"a","edge":"e","to":"b"});
        assert!(fragments(&request).is_err());
        Ok(())
    }
}
