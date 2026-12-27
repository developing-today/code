//! Pure selection and indexed trail queries over an already authorized snapshot.
//! No reads, writes, resolution of locators or implicit expansion of the scope.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{Result, anyhow, ensure};
use serde::Deserialize;
use serde_json::Value;

use super::{Objects, canonical, digest, inventory, reference_pack};

const MAX_WORK: usize = 100_000;

fn field<'a>(object: &'a Value, key: &str) -> Result<&'a str> {
    object[key]
        .as_str()
        .ok_or_else(|| anyhow!("expected graph field {key}"))
}

fn name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.trim() == s
}

fn check_snapshot(objects: &Objects) -> Result<()> {
    ensure!(objects.len() <= MAX_WORK, "too many graph objects");
    inventory(objects)?;
    Ok(())
}

/// Include the minimum closed set of descriptors for the requested IDs.
/// Same-hash file aliases and recursively attached assertions are opt-in.
/// Adjacency alone never puts another link in a selection.
pub fn select(
    objects: &Objects,
    roots: &[String],
    aliases: bool,
    properties: bool,
    keys: &[String],
) -> Result<Objects> {
    ensure!((1..=50_000).contains(&roots.len()), "expected 1..50000 IDs");
    ensure!(
        keys.len() <= 32 && keys.iter().all(|k| name(k)) && (!properties || keys.is_empty()),
        "choose all properties or up to 32 exact keys"
    );
    for root in roots {
        digest(root)?;
        ensure!(objects.contains_key(root), "unknown root ID");
    }
    check_snapshot(objects)?;

    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut attached: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (id, obj) in objects {
        match field(obj, "kind")? {
            "file" if aliases => files.entry(field(obj, "hash")?).or_default().push(id),
            "property" if properties || keys.iter().any(|k| obj["key"] == k.as_str()) => {
                attached.entry(field(obj, "subject")?).or_default().push(id);
            }
            _ => {}
        }
    }

    let mut result = Objects::new();
    let mut pending: VecDeque<_> = roots.iter().map(String::as_str).collect();
    let mut bytes = 0;
    while let Some(id) = pending.pop_front() {
        if result.contains_key(id) {
            continue;
        }
        let obj = objects
            .get(id)
            .ok_or_else(|| anyhow!("missing dependency"))?;
        bytes += canonical(obj)?.len() + id.len() + 4;
        ensure!(bytes <= 8 << 20, "graph selection exceeds 8 MiB");
        result.insert(id.to_owned(), obj.clone());
        match field(obj, "kind")? {
            "link" => pending.extend([field(obj, "from")?, field(obj, "to")?]),
            "property" => pending.push_back(field(obj, "subject")?),
            "file" if aliases => {
                // Drain each hash once, even when all its aliases are roots.
                if let Some(group) = files.remove(field(obj, "hash")?) {
                    pending.extend(group);
                }
            }
            _ => {}
        }
        if let Some(group) = attached.remove(id) {
            pending.extend(group);
        }
    }
    // Check exact framed size and closure before handing the subset to a host.
    reference_pack(&result)?;
    Ok(result)
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Direction {
    #[default]
    Out,
    In,
    Either,
    Undirected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hop {
    from: String,
    edge: String,
    to: String,
    #[serde(default)]
    direction: Direction,
    relation: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Predicate {
    var: String,
    key: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(rename = "match")]
    hops: Vec<Hop>,
    #[serde(default)]
    bind: BTreeMap<String, String>,
    #[serde(rename = "where", default)]
    filters: Vec<Predicate>,
    #[serde(rename = "return")]
    output: Vec<String>,
    #[serde(default = "default_limit")]
    limit: usize,
}

const fn default_limit() -> usize {
    100
}

impl Request {
    fn parse(value: &Value) -> Result<Self> {
        ensure!(value.is_object(), "expected query object");
        ensure!(canonical(value)?.len() <= 16 << 10, "query exceeds 16 KiB");
        // Serde can otherwise accept tuple-shaped structs and null as a
        // wildcard relation. Keep an omitted field distinct from a bad one.
        for hop in value["match"].as_array().into_iter().flatten() {
            ensure!(
                hop.is_object() && hop.get("relation").is_none_or(Value::is_string),
                "expected hop object with optional relation string"
            );
        }
        for filter in value["where"].as_array().into_iter().flatten() {
            ensure!(filter.is_object(), "expected predicate object");
        }
        let req = Self::deserialize(value)?;
        ensure!((1..=6).contains(&req.hops.len()), "expected 1..6 hops");
        ensure!((1..=1000).contains(&req.limit), "expected limit 1..1000");
        let mut known: BTreeSet<&String> = BTreeSet::new();
        for h in &req.hops {
            ensure!(
                [&h.from, &h.edge, &h.to].into_iter().all(|s| name(s))
                    && h.from != h.to
                    && h.from != h.edge
                    && h.to != h.edge
                    && h.relation.as_deref().is_none_or(name),
                "invalid graph hop"
            );
            ensure!(
                !known.contains(&h.edge)
                    && (known.is_empty() || known.contains(&h.from) || known.contains(&h.to)),
                "hops must be connected and edge variables fresh"
            );
            known.extend([&h.from, &h.edge, &h.to]);
        }
        for (var, id) in &req.bind {
            ensure!(known.contains(var), "unknown bound variable");
            digest(id)?;
        }
        ensure!(
            !req.output.is_empty()
                && req.output.iter().all(|v| known.contains(v))
                && req.output.iter().collect::<BTreeSet<_>>().len() == req.output.len(),
            "expected distinct return variables"
        );
        ensure!(req.filters.len() <= 16, "too many predicates");
        let mut comparisons = BTreeMap::new();
        for p in &req.filters {
            ensure!(known.contains(&p.var) && name(&p.key), "bad predicate");
            ensure!(
                p.value.is_boolean()
                    || p.value.as_str().is_some_and(|s| s.len() <= 4096)
                    || p.value.as_i64().is_some_and(|n| n.unsigned_abs() < 1 << 53),
                "expected a boolean, safe integer or short string"
            );
            if let Some(old) = comparisons.insert((&p.var, &p.key), &p.value) {
                ensure!(old == &p.value, "contradictory predicates");
            }
        }
        Ok(req)
    }

    // After the anchor, every join must share a variable already visited.
    fn plan(&self) -> Result<Vec<&Hop>> {
        let mut pending: Vec<_> = self.hops.iter().collect();
        let mut reached: BTreeSet<&String> = BTreeSet::new();
        let mut plan = Vec::new();
        while !pending.is_empty() {
            let bound = |v: &String| reached.contains(v) || self.bind.contains_key(v);
            let (index, _) = pending
                .iter()
                .enumerate()
                .filter(|(_, h)| {
                    reached.is_empty()
                        || [&h.from, &h.edge, &h.to]
                            .iter()
                            .any(|v| reached.contains(*v))
                })
                .max_by_key(|(i, h)| {
                    (
                        bound(&h.edge),
                        usize::from(bound(&h.from)) + usize::from(bound(&h.to)),
                        h.relation.is_some(),
                        std::cmp::Reverse(*i),
                    )
                })
                .ok_or_else(|| anyhow!("disconnected query"))?;
            let h = pending.remove(index);
            reached.extend([&h.from, &h.edge, &h.to]);
            plan.push(h);
        }
        Ok(plan)
    }
}

type Lists<'a> = BTreeMap<&'a str, Vec<&'a str>>;
type Bindings<'a> = BTreeMap<&'a str, &'a str>;

#[derive(Default)]
struct Index<'a> {
    links: Vec<&'a str>,
    outgoing: Lists<'a>,
    incoming: Lists<'a>,
    relations: Lists<'a>,
    assertions: BTreeMap<&'a str, Lists<'a>>,
}

impl<'a> Index<'a> {
    fn new(objects: &'a Objects) -> Result<Self> {
        let mut index = Self::default();
        for (id, obj) in objects {
            match field(obj, "kind")? {
                "link" => {
                    index.links.push(id);
                    index
                        .outgoing
                        .entry(field(obj, "from")?)
                        .or_default()
                        .push(id);
                    index
                        .incoming
                        .entry(field(obj, "to")?)
                        .or_default()
                        .push(id);
                    index
                        .relations
                        .entry(field(obj, "relation")?)
                        .or_default()
                        .push(id);
                }
                "property" => index
                    .assertions
                    .entry(field(obj, "subject")?)
                    .or_default()
                    .entry(field(obj, "key")?)
                    .or_default()
                    .push(id),
                _ => {}
            }
        }
        Ok(index)
    }

    fn candidates<'b>(&'b self, h: &Hop, ids: &'b Bindings<'a>, reverse: bool) -> &'b [&'a str] {
        if let Some(edge) = ids.get(h.edge.as_str()) {
            return std::slice::from_ref(edge);
        }
        let (src, dst) = if reverse {
            (&h.to, &h.from)
        } else {
            (&h.from, &h.to)
        };
        let mut best = self.links.as_slice();
        for (index, key) in [
            (&self.outgoing, ids.get(src.as_str()).copied()),
            (&self.incoming, ids.get(dst.as_str()).copied()),
            (&self.relations, h.relation.as_deref()),
        ] {
            if let Some(k) = key {
                let Some(list) = index.get(k) else {
                    return &[];
                };
                if list.len() < best.len() {
                    best = list;
                }
            }
        }
        best
    }
}

#[derive(Default)]
struct Results {
    work: usize,
    rows: Vec<Value>,
}

impl Results {
    fn tick(&mut self) -> Result<()> {
        self.work += 1;
        ensure!(self.work <= MAX_WORK, "graph query work limit exceeded");
        Ok(())
    }
}

struct Search<'a> {
    req: &'a Request,
    objects: &'a Objects,
    index: Index<'a>,
}

impl<'a> Search<'a> {
    fn matches(&self, id: &str, p: &Predicate, results: &mut Results) -> Result<bool> {
        let Some(obj) = self.objects.get(id) else {
            return Ok(false);
        };
        let key = p.key.as_str();
        match key {
            "id" => Ok(p.value.as_str() == Some(id)),
            "undirected" if obj["kind"] == "link" => {
                Ok(p.value.as_bool() == Some(obj["undirected"] == true))
            }
            "sources" => Ok(obj["sources"]
                .as_array()
                .is_some_and(|a| a.contains(&p.value))),
            "kind" | "label" | "format" | "hash" | "size" | "from" | "relation" | "to" | "note"
            | "undirected" | "subject" | "key" | "value" => Ok(obj[key] == p.value),
            _ => {
                let key = key.strip_prefix("prop:").unwrap_or(key);
                if let Some(props) = self.index.assertions.get(id).and_then(|a| a.get(key)) {
                    for prop in props {
                        results.tick()?;
                        if self.objects[*prop]["value"] == p.value {
                            return Ok(true);
                        }
                    }
                }
                Ok(false)
            }
        }
    }

    fn walk(
        &self,
        plan: &[&'a Hop],
        ids: &Bindings<'a>,
        used: &mut Vec<&'a str>,
        results: &mut Results,
    ) -> Result<()> {
        let Some((&h, tail)) = plan.split_first() else {
            let mut row = serde_json::Map::new();
            for key in &self.req.output {
                let id = ids
                    .get(key.as_str())
                    .ok_or_else(|| anyhow!("unbound output"))?;
                row.insert(key.clone(), Value::from(*id));
            }
            results.rows.push(Value::Object(row));
            return Ok(());
        };
        let directions: &[bool] = match h.direction {
            Direction::In => &[true],
            Direction::Out => &[false],
            Direction::Either | Direction::Undirected => &[false, true],
        };
        for &rev in directions {
            results.tick()?;
            'edge: for &edge in self.index.candidates(h, ids, rev) {
                results.tick()?;
                let Some(obj) = self.objects.get(edge) else {
                    continue;
                };
                if obj["kind"] != "link"
                    || used.contains(&edge)
                    || h.relation.as_deref().is_some_and(|r| obj["relation"] != r)
                {
                    continue;
                }
                let shared = obj["undirected"] == true;
                if matches!(h.direction, Direction::In | Direction::Out) && shared
                    || h.direction == Direction::Undirected && !shared
                {
                    continue;
                }
                let (mut left, mut right) = (field(obj, "from")?, field(obj, "to")?);
                if rev {
                    if left == right && h.direction != Direction::In {
                        continue;
                    }
                    std::mem::swap(&mut left, &mut right);
                }
                let mut next = ids.clone();
                for (var, id) in [
                    (h.from.as_str(), left),
                    (h.edge.as_str(), edge),
                    (h.to.as_str(), right),
                ] {
                    if next.insert(var, id).is_some_and(|old| old != id) {
                        continue 'edge;
                    }
                    if !ids.contains_key(var) {
                        for p in self.req.filters.iter().filter(|p| p.var == var) {
                            if !self.matches(id, p, results)? {
                                continue 'edge;
                            }
                        }
                    }
                }
                used.push(edge);
                self.walk(tail, &next, used, results)?;
                used.pop();
                if results.rows.len() == self.req.limit {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// Upper bound on the connected neighborhood needed by a bound query.
/// A link is incident to its own ID as well as both of its endpoints.
#[derive(Debug)]
pub struct Neighborhood {
    /// One known variable value in the connected pattern.
    pub anchor: String,
    /// Maximum number of link expansions.
    pub hops: usize,
    /// Assertion keys that might be consulted by a predicate.
    pub keys: Vec<String>,
}

/// Validate the query before storage access. With no bound ID the host
/// must supply its full authorized snapshot.
pub fn neighborhood(value: &Value) -> Result<Option<Neighborhood>> {
    let request = Request::parse(value)?;
    Ok(request.bind.values().next().map(|id| Neighborhood {
        anchor: id.clone(),
        hops: request.hops.len(),
        keys: request
            .filters
            .iter()
            .map(|p| p.key.strip_prefix("prop:").unwrap_or(&p.key).to_owned())
            .collect(),
    }))
}

/// Validate the request produced by the textual parser before any I/O.
pub(super) fn validate_query(value: &Value) -> Result<()> {
    Request::parse(value).map(drop)
}

/// Run a structured MATCH over validated descriptors in stable ID order.
///
/// `match` holds one to six connected `{from,edge,to,relation?,direction?}`
/// hops. Optional `bind` maps variables to IDs. Optional `where` holds
/// `{var,key,value}` equalities. `return` lists variables to project as IDs.
/// `limit` defaults to 100 and never exceeds 1000. Each link can occur only
/// once per result, even if the next step traverses it backwards.
pub fn query(objects: &Objects, request: &Value) -> Result<Value> {
    let req = Request::parse(request)?;
    check_snapshot(objects)?;
    let plan = req.plan()?;
    let ids: Bindings<'_> = req
        .bind
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let search = Search {
        objects,
        req: &req,
        index: Index::new(objects)?,
    };
    let mut results = Results::default();
    for p in &req.filters {
        if let Some(id) = ids.get(p.var.as_str())
            && !search.matches(id, p, &mut results)?
        {
            return Ok(Value::Array(Vec::new()));
        }
    }
    search.walk(&plan, &ids, &mut Vec::new(), &mut results)?;
    let rows = Value::Array(results.rows);
    ensure!(
        canonical(&rows)?.len() <= 8 << 20,
        "query output exceeds 8 MiB"
    );
    Ok(rows)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::super::{cid, link, property, validate};
    use super::*;

    fn add(graph: &mut Objects, obj: Value) -> String {
        let id = validate(&obj).unwrap();
        graph.insert(id.clone(), obj);
        id
    }

    fn file(graph: &mut Objects, label: &str, hash: &str) -> String {
        add(
            graph,
            json!({
                "kind":"file", "hash":hash, "label":label, "size":1, "sources":[], "format":"bytes"
            }),
        )
    }

    #[test]
    fn test_project_assertion_and_selection() {
        // Oracle: the matching evidence link needs both its endpoints, including
        // the citation. Another alias, its properties and adjacent links are opt-in.
        let mut g = Objects::new();
        let a = file(&mut g, "A", &cid(b"a"));
        let alias = file(&mut g, "Alias", &cid(b"a"));
        let b = file(&mut g, "B", &cid(b"b"));
        let e = add(&mut g, link(&a, "cites", &b, "", false).unwrap());
        let s = add(&mut g, link(&b, "supports", &e, "", false).unwrap());
        add(&mut g, link(&alias, "cites", &b, "", false).unwrap());
        let p = add(&mut g, property(&e, "id", json!(1)).unwrap());
        let q = add(&mut g, property(&p, "id", json!(2)).unwrap());
        add(&mut g, property(&alias, "private", json!(true)).unwrap());
        let mut request = json!({
            "match":[{"from":"a","edge":"e","to":"b","relation":"cites"},
                     {"from":"b","edge":"s","to":"e","relation":"supports"}],
            "where":[{"var":"e","key":"prop:id","value":1}],
            "bind":{"s":s}, "return":["s"]
        });
        assert_eq!(query(&g, &request).unwrap(), json!([{"s":s}]));
        request["where"][0]["value"] = json!(true);
        assert_eq!(query(&g, &request).unwrap(), json!([]));
        let roots = [s.clone()];
        let base = select(&g, &roots, false, false, &[]).unwrap();
        assert_eq!(
            base.keys().collect::<BTreeSet<_>>(),
            BTreeSet::from([&a, &b, &e, &s])
        );
        let expanded = select(&g, &roots, true, false, &["id".into()]).unwrap();
        assert_eq!(
            expanded.keys().collect::<BTreeSet<_>>(),
            BTreeSet::from([&a, &alias, &b, &e, &s, &p, &q])
        );
        assert!(select(&g, &[], true, true, &[]).is_err());
        assert!(select(&g, &roots, false, true, &["id".into()]).is_err());
        assert!(select(&g, &[cid(b"unknown")], false, false, &[]).is_err());
    }

    #[test]
    fn test_trails_and_directions() {
        // Oracle: either gives two orientations of each non-loop link
        // and a symmetric self-loop. Following only the directed edge twice
        // in opposite directions is never a valid two-edge trail.
        let mut g = Objects::new();
        let a = file(&mut g, "A", &cid(b"a"));
        let b = file(&mut g, "B", &cid(b"b"));
        add(&mut g, link(&a, "r", &b, "", false).unwrap());
        add(&mut g, link(&b, "r", &a, "", true).unwrap());
        add(&mut g, link(&a, "r", &a, "", true).unwrap());
        let mut req = json!({"match":[{"from":"x","edge":"e","to":"y"}],"return":["x","y"]});
        for (direction, count) in [("out", 1), ("in", 1), ("either", 5), ("undirected", 3)] {
            req["match"][0]["direction"] = json!(direction);
            assert_eq!(query(&g, &req).unwrap().as_array().unwrap().len(), count);
        }
        req["match"][0]["direction"] = json!("out");
        req["match"][0]["relation"] = json!("r");
        req["match"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from":"y","edge":"f","to":"x","direction":"in"}));
        assert_eq!(query(&g, &req).unwrap(), json!([]));
        req["match"][1]["direction"] = json!("undirected");
        assert_eq!(query(&g, &req).unwrap(), json!([{"x":a,"y":b}]));
        req["match"][1]["from"] = json!("z");
        req["match"][1]["to"] = json!("w");
        assert!(query(&g, &req).is_err());
        req["match"][1] = json!({"from":"y","edge":"e","to":"x"});
        assert!(query(&g, &req).is_err());
        req["match"] = json!([{"from":"x","edge":"e","to":"y","relation":null}]);
        assert!(query(&g, &req).is_err());
    }
}
