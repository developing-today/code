//! Pure selection and indexed trail queries over an already authorized snapshot.
//! No reads, writes, resolution of locators or implicit expansion of the scope.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{Context, Result, anyhow, ensure};
use serde::Deserialize;
use serde_json::Value;

use super::{Objects, canonical, digest, expr, inventory, plan, reference_pack, view};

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
    scan: Option<String>,
    filter: Option<Value>,
    view: Option<Value>,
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
        for key in ["scan", "filter", "view"] {
            ensure!(
                value.get(key).is_none_or(|v| !v.is_null()),
                "null query option"
            );
        }
        let mut req = Self::deserialize(value)?;
        ensure!(
            req.hops.len() <= 6 && (req.scan.is_some() == req.hops.is_empty()),
            "expected a scan or 1..6 hops"
        );
        ensure!((1..=1000).contains(&req.limit), "expected limit 1..1000");
        let mut known: BTreeSet<&String> = BTreeSet::new();
        if let Some(scan) = &req.scan {
            ensure!(name(scan), "invalid scan variable");
            known.insert(scan);
        }
        let mut edges = BTreeSet::new();
        for h in &req.hops {
            ensure!(
                [&h.from, &h.edge, &h.to].into_iter().all(|s| name(s))
                    && h.from != h.edge
                    && h.to != h.edge
                    && h.relation.as_deref().is_none_or(name),
                "invalid graph hop"
            );
            ensure!(
                edges.insert(&h.edge)
                    && (known.is_empty()
                        || known.contains(&h.from)
                        || known.contains(&h.to)
                        || known.contains(&h.edge)),
                "hops must be connected and traversed edge variables distinct"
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
        let names: BTreeSet<_> = known.into_iter().map(String::as_str).collect();
        if let Some(filter) = &req.filter {
            expr::validate(filter, &names)?;
        }
        if let Some(view) = &req.view {
            view::validate(view, &names)?;
            // A view needs only its input variables. COUNT(*) needs no IDs.
            req.output = view::fields(view)
                .into_iter()
                .map(|(v, _)| v.to_owned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
        }
        Ok(req)
    }

    fn row_limit(&self) -> usize {
        if self.view.as_ref().is_some_and(|view| !streamable(view)) {
            MAX_WORK + 1
        } else {
            self.limit
        }
    }

    fn keys(&self) -> Vec<String> {
        let mut keys = BTreeSet::new();
        for key in self
            .filters
            .iter()
            .map(|p| p.key.as_str())
            .chain(self.filter.iter().flat_map(expr::fields).map(|(_, k)| k))
            .chain(self.view.iter().flat_map(view::fields).map(|(_, k)| k))
        {
            if let Some(prop) = key.strip_prefix("prop:") {
                keys.insert(prop.to_owned());
            } else if !structural(key) {
                keys.insert(key.to_owned());
            }
        }
        keys.into_iter().collect()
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
    remaining_expr: usize,
    remaining_values: usize,
    remaining_bytes: usize,
    remaining_rows: usize,
}

impl Results {
    fn tick(&mut self) -> Result<()> {
        self.work += 1;
        ensure!(self.work <= MAX_WORK, "graph query work limit exceeded");
        Ok(())
    }
}

fn structural(key: &str) -> bool {
    matches!(
        key,
        "id" | "kind"
            | "label"
            | "format"
            | "hash"
            | "size"
            | "sources"
            | "from"
            | "to"
            | "relation"
            | "note"
            | "undirected"
            | "subject"
            | "key"
            | "value"
            | "nodeNamespace"
            | "nodeName"
    )
}

struct Search<'a> {
    req: &'a Request,
    objects: &'a Objects,
    index: Index<'a>,
}

impl<'a> Search<'a> {
    // Fields are shared by WHERE, filtered projections and aggregate inputs.
    // Missing fields are represented by an empty list, never fabricated values.
    fn values(&self, id: &str, key: &str, results: &mut Results) -> Result<Vec<Value>> {
        let Some(obj) = self.objects.get(id) else {
            return Ok(vec![]);
        };
        let mut values = Vec::new();
        let mut push = |v: &Value| -> Result<()> {
            results.remaining_values = results
                .remaining_values
                .checked_sub(1)
                .context("too many graph values")?;
            results.remaining_bytes = results
                .remaining_bytes
                .checked_sub(v.as_str().map_or(8, str::len))
                .context("graph value byte limit")?;
            values.push(v.clone());
            Ok(())
        };
        match key {
            "id" => push(&Value::from(id))?,
            "sources" => {
                for v in obj["sources"].as_array().into_iter().flatten() {
                    push(v)?;
                }
            }
            "undirected" if obj["kind"] == "link" => push(&Value::Bool(obj["undirected"] == true))?,
            "nodeNamespace" | "nodeName" => {
                if let Some(ns) = plan::node_namespace(obj) {
                    if key == "nodeName" {
                        push(&obj["label"])?;
                    } else {
                        push(&Value::from(ns))?;
                    }
                }
            }
            _ if structural(key) => {
                if let Some(v) = obj.get(key) {
                    push(v)?;
                }
            }
            _ => {
                let key = key.strip_prefix("prop:").unwrap_or(key);
                if let Some(props) = self.index.assertions.get(id).and_then(|a| a.get(key)) {
                    for p in props {
                        push(&self.objects[*p]["value"])?;
                    }
                }
            }
        }
        Ok(values)
    }

    fn matches(&self, id: &str, p: &Predicate, results: &mut Results) -> Result<bool> {
        let Some(obj) = self.objects.get(id) else {
            return Ok(false);
        };
        let key = p.key.as_str();
        match key {
            "id" => Ok(p.value.as_str() == Some(id)),
            "nodeName" | "nodeNamespace" => Ok(self.values(id, key, results)?.contains(&p.value)),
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
            if let Some(filter) = &self.req.filter {
                let mut budget = results.remaining_expr;
                let keep = expr::test(
                    filter,
                    &mut |var, key| {
                        let id = ids.get(var).context("missing predicate binding")?;
                        self.values(id, key, results)
                    },
                    &mut budget,
                )?;
                results.remaining_expr = budget;
                if !keep {
                    return Ok(());
                }
            }
            let mut row = serde_json::Map::new();
            for key in &self.req.output {
                let id = ids
                    .get(key.as_str())
                    .ok_or_else(|| anyhow!("unbound output"))?;
                results.remaining_rows = results
                    .remaining_rows
                    .checked_sub(key.len() + id.len() + 6)
                    .context("graph intermediate bindings exceed 16 MiB")?;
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
                if results.rows.len() == self.req.row_limit() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// Can a validated projection consume only the first LIMIT matches?
/// A row-wise projection cannot change multiplicity or input order.
pub fn streamable(view: &Value) -> bool {
    view["distinct"] != true
        && view["skip"].as_u64().unwrap_or_default() == 0
        && view["order"].as_array().is_none_or(Vec::is_empty)
        && view["select"]
            .as_array()
            .is_some_and(|cols| cols.iter().all(|c| c.get("agg").is_none()))
}

/// Variables read by a predicate in a validated request. Split plans must
/// keep a predicate with every input it needs.
pub fn filter_variables(filter: &Value) -> BTreeSet<&str> {
    expr::fields(filter).into_iter().map(|(v, _)| v).collect()
}

/// All non-structural field dependencies needed to answer this request.
pub fn property_keys(value: &Value) -> Result<Vec<String>> {
    Ok(Request::parse(value)?.keys())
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
        keys: request.keys(),
    }))
}

/// Validate the request produced by the textual parser before any I/O.
pub(super) fn validate_query(value: &Value) -> Result<()> {
    Request::parse(value).map(drop)
}

/// Run a structured MATCH over validated descriptors in stable ID order.
///
/// A scan binds one variable per descriptor with `scan` and an empty `match`.
/// Otherwise `match` holds one to six connected `{from,edge,to,relation?,direction?}`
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
    let mut results = Results {
        remaining_expr: 1_000_000,
        remaining_values: 800_000,
        remaining_bytes: 32 << 20,
        remaining_rows: 16 << 20,
        ..Results::default()
    };
    for p in &req.filters {
        if let Some(id) = ids.get(p.var.as_str())
            && !search.matches(id, p, &mut results)?
        {
            return if let Some(v) = &req.view {
                Ok(Value::Array(view::render(
                    v,
                    &[],
                    req.limit,
                    &mut |_, _, _| Ok(vec![]),
                )?))
            } else {
                Ok(Value::Array(Vec::new()))
            };
        }
    }
    if let Some(var) = &req.scan {
        'scan: for id in objects.keys() {
            if ids
                .get(var.as_str())
                .is_some_and(|bound| *bound != id.as_str())
            {
                continue;
            }
            results.tick()?;
            for p in &req.filters {
                if !search.matches(id, p, &mut results)? {
                    continue 'scan;
                }
            }
            let binding = BTreeMap::from([(var.as_str(), id.as_str())]);
            search.walk(&[], &binding, &mut Vec::new(), &mut results)?;
            if results.rows.len() == req.row_limit() {
                break;
            }
        }
    } else {
        search.walk(&plan, &ids, &mut Vec::new(), &mut results)?;
    }
    let raw = std::mem::take(&mut results.rows);
    let rows = Value::Array(if let Some(view) = &req.view {
        view::render(view, &raw, req.limit, &mut |row, var, key| {
            search.values(
                row[var].as_str().context("missing view binding")?,
                key,
                &mut results,
            )
        })?
    } else {
        raw
    });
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
    // Fixture bindings are named after the one-letter node labels they
    // create (a, b) and the edges/properties built from them; longer
    // names would obscure the fixture's shape.
    #[allow(clippy::many_single_char_names)]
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
        let p = add(&mut g, property(&e, "id", &json!(1)).unwrap());
        let q = add(&mut g, property(&p, "id", &json!(2)).unwrap());
        add(&mut g, property(&alias, "private", &json!(true)).unwrap());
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
