//! Deterministic shortest nonempty paths over explicit graph links.
//!
//! File content, property subjects and link IDs are not implicit arcs.
//! Like any descriptor, a link or property can be an explicit endpoint.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use super::{Objects, digest, inventory, text, validate};

const MAX_VISITS: usize = 100_000;

fn default_direction() -> String {
    "out".to_owned()
}

const fn default_depth() -> usize {
    16
}

/// A shortest path request. Equal endpoints select the shortest cycle
/// through that descriptor, including a one-edge self-loop.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct PathQuery {
    /// Start descriptor ID.
    pub from: String,
    /// Destination descriptor ID.
    pub to: String,
    /// Up to sixteen exact relation names. An empty list allows any relation.
    #[serde(default)]
    pub relations: Vec<String>,
    /// MATCH direction: out, in, either or undirected.
    #[serde(default = "default_direction")]
    pub direction: String,
    /// Inclusive hop bound from one to 64. Defaults to sixteen.
    #[serde(default = "default_depth")]
    pub max_hops: usize,
}

// Entries form both the FIFO queue and the predecessor tree. Index zero
// represents the start and has no incoming edge.
struct Step {
    node: String,
    edge: String,
    parent: usize,
    first: usize,
    depth: usize,
}

fn report(tree: &[Step], mut at: usize, last_edge: &str, end: &str) -> Value {
    let mut nodes = vec![end];
    let mut edges = vec![last_edge];
    while at != 0 {
        let step = &tree[at];
        nodes.push(&step.node);
        edges.push(&step.edge);
        at = step.parent;
    }
    nodes.push(&tree[0].node);
    nodes.reverse();
    edges.reverse();
    json!({"nodes":nodes,"edges":edges,"length":edges.len()})
}

impl PathQuery {
    /// Check all query parameters before reading a snapshot or opening a cursor.
    pub fn validate(&self) -> Result<()> {
        digest(&self.from)?;
        digest(&self.to)?;
        ensure!((1..=64).contains(&self.max_hops), "expected 1..64 hops");
        ensure!(
            matches!(
                self.direction.as_str(),
                "out" | "in" | "either" | "undirected"
            ),
            "invalid path direction"
        );
        let mut names = BTreeSet::new();
        ensure!(
            self.relations.len() <= 16
                && self
                    .relations
                    .iter()
                    .all(|name| (1..=128).contains(&name.len())
                        && name.trim() == name
                        && names.insert(name)),
            "expected at most 16 distinct exact relations"
        );
        Ok(())
    }

    fn next<'a>(&self, at: &str, obj: &'a Value) -> Result<Option<&'a str>> {
        let from = text(obj, "from")?;
        let to = text(obj, "to")?;
        ensure!(at == from || at == to, "nonincident path edge");
        let relation = text(obj, "relation")?;
        if !self.relations.is_empty() && !self.relations.iter().any(|r| r == relation) {
            return Ok(None);
        }
        let shared = obj["undirected"] == true;
        Ok(match self.direction.as_str() {
            "out" if !shared && at == from => Some(to),
            "in" if !shared && at == to => Some(from),
            "either" | "undirected" if self.direction == "either" || shared => {
                Some(if at == from { to } else { from })
            }
            _ => None,
        })
    }

    /// Validate the supplied graph and index permitted links by endpoint.
    /// Returns null when no nonempty path exists within the hop bound.
    pub fn search(&self, objects: &Objects) -> Result<Value> {
        self.validate()?;
        inventory(objects)?;
        let mut index = BTreeMap::<&str, Vec<(&str, &str)>>::new();
        for (id, obj) in objects {
            if obj["kind"] != "link" {
                continue;
            }
            let from = text(obj, "from")?;
            let to = text(obj, "to")?;
            if let Some(next) = self.next(from, obj)? {
                index.entry(from).or_default().push((id, next));
            }
            if from != to
                && let Some(next) = self.next(to, obj)?
            {
                index.entry(to).or_default().push((id, next));
            }
        }
        self.walk(|at, remaining| {
            let Some(arcs) = index.get(at) else {
                return Ok(Vec::new());
            };
            *remaining = remaining
                .checked_sub(arcs.len())
                .context("path visit limit")?;
            Ok(arcs
                .iter()
                .map(|&(id, to)| (id.to_owned(), to.to_owned()))
                .collect())
        })
    }

    /// Search an authorized indexed store. The provider receives the current
    /// endpoint and remaining visit budget. It must return all matching
    /// incident links or fail on overflow, never truncate the adjacency list.
    /// It may prefilter by direction and relation. All returned links count
    /// toward the 100,000 visits and are checked before use.
    pub fn search_with(
        &self,
        incident: &mut impl FnMut(&str, usize) -> Result<Vec<(String, Value)>>,
    ) -> Result<Value> {
        self.validate()?;
        self.walk(|at, remaining| {
            let links = incident(at, *remaining)?;
            *remaining = remaining
                .checked_sub(links.len())
                .context("path visit limit")?;
            let mut arcs = Vec::new();
            for (id, obj) in links {
                ensure!(
                    obj["kind"] == "link" && validate(&obj)? == id,
                    "invalid path link descriptor or ID"
                );
                if let Some(next) = self.next(at, &obj)? {
                    arcs.push((id, next.to_owned()));
                }
            }
            Ok(arcs)
        })
    }

    fn walk(
        &self,
        mut expand: impl FnMut(&str, &mut usize) -> Result<Vec<(String, String)>>,
    ) -> Result<Value> {
        let mut remaining = MAX_VISITS;
        let mut tree = vec![Step {
            node: self.from.clone(),
            edge: String::new(),
            parent: 0,
            first: 0,
            depth: 0,
        }];
        // A shortest trail has no repeated interior vertex: removing the
        // intervening loop would make it shorter. When the target is the
        // start, returning on the first edge would reuse that edge. Keep
        // separate first-edge searches when reverse traversal is possible.
        let cycle =
            self.from == self.to && matches!(self.direction.as_str(), "either" | "undirected");
        let mut seen = BTreeSet::from([(0, self.from.clone())]);
        let mut at = 0;
        while at < tree.len() {
            let mut arcs = expand(&tree[at].node, &mut remaining)?;
            arcs.sort_unstable();
            arcs.dedup();
            let depth = tree[at].depth + 1;
            let first = tree[at].first;
            for (edge, node) in arcs {
                if first != 0 && tree[first].edge == edge {
                    continue;
                }
                if node == self.to {
                    return Ok(report(&tree, at, &edge, &node));
                }
                let branch = if cycle && at == 0 { tree.len() } else { first };
                if depth < self.max_hops && seen.insert((branch, node.clone())) {
                    tree.push(Step {
                        node,
                        edge,
                        parent: at,
                        first: branch,
                        depth,
                    });
                }
            }
            at += 1;
        }
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portable_graph::{cid, file, link, property};

    fn add(graph: &mut Objects, obj: Value) -> Result<String> {
        let id = validate(&obj)?;
        graph.insert(id.clone(), obj);
        Ok(id)
    }

    fn node(graph: &mut Objects, label: &str) -> Result<String> {
        add(
            graph,
            file(
                &cid(label.as_bytes()),
                label.len() as u64,
                label,
                &[],
                "text",
            )?,
        )
    }

    fn request(a: &str, b: &str) -> Result<PathQuery> {
        Ok(serde_json::from_value(json!({"from":a,"to":b}))?)
    }

    #[test]
    // Fixture bindings are named after the one-letter node labels they
    // create (a, b) and the edges built from them; longer names would
    // obscure the fixture's shape.
    #[allow(clippy::many_single_char_names)]
    fn test_shared_link_is_not_a_cycle() -> Result<()> {
        // Oracle: one symmetric edge is one traversal. A different edge
        // back closes the cycle, and a self-loop then beats both.
        let mut g = Objects::new();
        let a = node(&mut g, "a")?;
        let b = node(&mut g, "b")?;
        let x = add(&mut g, link(&a, "r", &b, "", true)?)?;
        let mut q = request(&a, &a)?;
        q.direction = "undirected".into();
        assert_eq!(q.search(&g)?, Value::Null);
        let y = add(&mut g, link(&a, "r", &b, "another", true)?)?;
        let mut edges = [x, y];
        edges.sort();
        assert_eq!(
            q.search(&g)?,
            json!({"nodes":[a,b,a],"edges":edges,"length":2})
        );
        let s = add(&mut g, link(&a, "s", &a, "", true)?)?;
        assert_eq!(q.search(&g)?, json!({"nodes":[a,a],"edges":[s],"length":1}));
        q.relations.push("r".into());
        q.max_hops = 1;
        assert_eq!(q.search(&g)?, Value::Null);
        Ok(())
    }

    #[test]
    // Fixture bindings are named after the one-letter node labels they
    // create (a, b, c) and the edges built from them; longer names
    // would obscure the fixture's shape.
    #[allow(clippy::many_single_char_names)]
    fn test_explicit_link_endpoints_and_provider_ties() -> Result<()> {
        // Oracle: the target is an edge ID. Its metadata and the attached
        // property give no shortcuts. Both length-two alternatives return
        // the same tie winner irrespective of the provider's row order.
        let mut g = Objects::new();
        let a = node(&mut g, "a")?;
        let b = node(&mut g, "b")?;
        let c = node(&mut g, "c")?;
        let target = add(&mut g, link(&a, "r", &b, "", false)?)?;
        let assertion = add(&mut g, property(&target, "ok", &json!(true))?)?;
        let mut q = request(&a, &target)?;
        assert_eq!(q.search(&g)?, Value::Null);
        assert_eq!(request(&assertion, &target)?.search(&g)?, Value::Null);
        let x = add(&mut g, link(&a, "r", &c, "", false)?)?;
        let y = add(&mut g, link(&c, "points", &target, "", false)?)?;
        let z = add(&mut g, link(&b, "points", &target, "", false)?)?;
        q.max_hops = 1;
        assert_eq!(q.search(&g)?, Value::Null);
        q.max_hops = 2;
        let expected = if x < target {
            json!({"nodes":[a,c,target],"edges":[x,y],"length":2})
        } else {
            json!({"nodes":[a,b,target],"edges":[target,z],"length":2})
        };
        assert_eq!(q.search(&g)?, expected);
        let mut budgets = Vec::new();
        let found = q.search_with(&mut |at, remaining| {
            budgets.push(remaining);
            Ok(g.iter()
                .rev()
                .filter(|(_, obj)| obj["from"] == at)
                .map(|(id, obj)| (id.clone(), obj.clone()))
                .collect())
        })?;
        assert_eq!(found, expected);
        assert_eq!(budgets, [MAX_VISITS, MAX_VISITS - 2]);
        Ok(())
    }

    #[test]
    fn test_fail_closed_on_bad_requests_and_incomplete_provider() -> Result<()> {
        // Oracle: limits and malformed descriptors are errors, not no-match.
        let a = cid(b"a");
        let b = cid(b"b");
        let mut q = request(&a, &b)?;
        assert_eq!((&q.direction[..], q.max_hops), ("out", 16));
        let other = link(&b, "r", &b, "", false)?;
        assert!(
            q.search_with(&mut |_, _| Ok(vec![(validate(&other)?, other.clone())]))
                .is_err()
        );
        assert!(
            q.search_with(&mut |_, _| Ok(vec![(a.clone(), link(&a, "r", &b, "", false)?)]))
                .is_err()
        );
        assert!(
            q.search_with(&mut |_, n| Ok(vec![(String::new(), Value::Null); n + 1]))
                .is_err()
        );
        q.max_hops = 0;
        assert!(q.validate().is_err());
        q.max_hops = 65;
        assert!(q.validate().is_err());
        q.max_hops = 64;
        q.validate()?;
        q.relations = vec!["r".into(), "r".into()];
        assert!(q.validate().is_err());
        q.relations = (0..17).map(|i| i.to_string()).collect();
        assert!(q.validate().is_err());
        q.relations.clear();
        q.direction = "both".into();
        assert!(q.validate().is_err());
        Ok(())
    }

    #[test]
    fn test_shortest_trails_against_exhaustive_enumeration() -> Result<()> {
        // Oracle: enumerate all edge-distinct walks of length 1..3 in
        // every subgraph of a mixed directed and symmetric triangle.
        // Compare first by length and then by the complete sequence of IDs.
        let mut base = Objects::new();
        let ids = [
            node(&mut base, "a")?,
            node(&mut base, "b")?,
            node(&mut base, "c")?,
        ];
        let links = [
            (0, 1, false),
            (0, 1, true),
            (1, 2, false),
            (2, 0, true),
            (2, 0, false),
        ];
        for mask in 0..(1 << links.len()) {
            for direction in ["out", "in", "undirected", "either"] {
                let mut g = base.clone();
                let mut arcs = Vec::new();
                for (i, &(u, v, shared)) in links.iter().enumerate() {
                    if mask & (1 << i) == 0 {
                        continue;
                    }
                    let id = add(&mut g, link(&ids[u], "r", &ids[v], "", shared)?)?;
                    match direction {
                        "out" if !shared => arcs.push((u, v, id)),
                        "in" if !shared => arcs.push((v, u, id)),
                        "either" | "undirected" if direction == "either" || shared => {
                            arcs.push((u, v, id.clone()));
                            arcs.push((v, u, id));
                        }
                        _ => {}
                    }
                }
                let mut best = BTreeMap::new();
                let mut pending = vec![(0, Vec::<String>::new())];
                while let Some((at, path)) = pending.pop() {
                    if !path.is_empty() {
                        let candidate = (path.len(), path.clone());
                        let row = best.entry(at).or_insert_with(|| candidate.clone());
                        if candidate < *row {
                            *row = candidate;
                        }
                    }
                    if path.len() == 3 {
                        continue;
                    }
                    for (from, to, edge) in &arcs {
                        if *from == at && !path.contains(edge) {
                            let mut next = path.clone();
                            next.push(edge.clone());
                            pending.push((*to, next));
                        }
                    }
                }
                for (to, id) in ids.iter().enumerate() {
                    let mut q = request(&ids[0], id)?;
                    q.direction = direction.into();
                    q.max_hops = 3;
                    let expected = best.get(&to).map(|(_, edges)| edges);
                    assert_eq!(
                        q.search(&g)?["edges"],
                        json!(expected),
                        "{direction} {mask} {to}"
                    );
                }
            }
        }
        Ok(())
    }
}
