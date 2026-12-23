//! Local authorization and planning. A score can order eligible routes,
//! but can never grant a permission or supply a network address.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use id_core::portable_graph::canonical;
use id_sync::federation::slices::b17_query_grants::HOP_CEILING;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{GraphStore, compile};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    #[default]
    Ids,
    Refs,
    Content,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    path: Vec<String>,
    trust: u8,
    relations: BTreeSet<String>,
    #[serde(default)]
    objects: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Policy {
    pub peers: BTreeMap<String, PathBuf>,
    routes: Vec<Route>,
    min_trust: u8,
    pub allow_direct: bool,
    pub callers: BTreeSet<String>,
    pub origins: BTreeSet<String>,
    pub relations: BTreeSet<String>,
    transit: BTreeSet<String>,
    forward: bool,
    serve: Option<bool>,
    max_return: Mode,
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        id.parse::<iroh::EndpointId>()?.to_string() == id,
        "expected a canonical Iroh ID"
    );
    Ok(())
}

pub(super) fn relations(query: &Value) -> Result<BTreeSet<String>> {
    // A whole query can compare variables on different hops. Only the
    // explicitly requested split mode needs to partition the predicates.
    compile::remote_hops(query)?
        .iter()
        .map(|hop| {
            Ok(hop["relation"]
                .as_str()
                .context("expected exact relation")?
                .to_owned())
        })
        .collect()
}

#[derive(Debug)]
pub(super) struct Candidate {
    pub path: Vec<String>,
    pub indexes: Vec<usize>,
    key: String,
    score: u64,
    pub description: Value,
}

impl Policy {
    pub fn read(file: &Path) -> Result<Self> {
        let mut policy: Self = serde_json::from_value(crate::graph::cli::request(file)?)?;
        ensure!(
            policy.routes.len() <= 32 && policy.min_trust <= 100,
            "invalid route count or minimum trust"
        );
        for peer in policy
            .peers
            .keys()
            .chain(&policy.origins)
            .chain(&policy.callers)
            .chain(&policy.transit)
        {
            check_id(peer)?;
        }
        for path in policy.peers.values_mut() {
            if path.is_relative() {
                *path = file
                    .parent()
                    .context("missing policy directory")?
                    .join(&*path);
            }
        }
        Ok(policy)
    }

    pub fn authorize(
        &self,
        origin: &str,
        caller: &str,
        me: &str,
        path: &[String],
        plan: &super::Plan,
    ) -> Result<Option<String>> {
        ensure!(
            self.callers.contains(caller) && self.origins.contains(origin),
            "unapproved caller or origin"
        );
        ensure!(
            (1..=HOP_CEILING as usize).contains(&path.len()),
            "invalid path length"
        );
        let mut seen = BTreeSet::from([origin]);
        for peer in path {
            ensure!(seen.insert(peer.as_str()), "signed path contains a cycle");
        }
        ensure!(plan.issued <= plan.expires, "invalid plan validity window");
        let i = path
            .iter()
            .position(|id| id == me)
            .context("not on the signed path")?;
        let previous = if i == 0 { origin } else { path[i - 1].as_str() };
        ensure!(previous == caller, "incorrect previous hop");
        // Every earlier relay can see the query and, in chained mode, the
        // returned material. Only the immediate predecessor gets to dial.
        ensure!(
            path[..i.saturating_sub(1)]
                .iter()
                .all(|k| self.transit.contains(k)),
            "unapproved earlier relay"
        );
        ensure!(!plan.direct || self.allow_direct, "direct return disabled");
        ensure!(plan.mode <= self.max_return, "return mode not allowed");
        ensure!((1..=6).contains(&plan.query.len()), "bad fragment count");
        ensure!(
            plan.query.len() == 1 || plan.mode == Mode::Ids,
            "only one query may request a pack"
        );
        for q in &plan.query {
            ensure!(
                plan.query.len() == 1 || q["match"].as_array().is_some_and(|h| h.len() == 1),
                "expected single-hop fragments"
            );
            ensure!(
                relations(q)?.is_subset(&self.relations),
                "relation not allowed"
            );
        }
        let next = path.get(i + 1);
        if let Some(peer) = next {
            ensure!(
                self.forward && self.peers.contains_key(peer),
                "forwarding not permitted"
            );
        } else {
            ensure!(self.serve.unwrap_or(!self.forward), "local reads disabled");
        }
        Ok(next.cloned())
    }

    pub fn rank(
        &self,
        store: &GraphStore,
        origin: &str,
        queries: &[Value],
    ) -> Result<Vec<Candidate>> {
        let mut paths = BTreeSet::new();
        for route in &self.routes {
            ensure!(
                (1..=HOP_CEILING as usize).contains(&route.path.len())
                    && (1..=100).contains(&route.trust),
                "bad route depth or trust"
            );
            ensure!(paths.insert(&route.path), "duplicate route");
            ensure!(
                self.peers.contains_key(&route.path[0]),
                "missing next-hop peer"
            );
            let mut seen = BTreeSet::from([origin]);
            for peer in &route.path {
                check_id(peer)?;
                ensure!(seen.insert(peer), "query route contains a cycle");
            }
        }
        let wanted = queries.iter().map(relations).collect::<Result<Vec<_>>>()?;
        let mut candidates = Vec::new();
        for route in &self.routes {
            if route.trust < self.min_trust {
                continue;
            }
            let indexes: Vec<usize> = wanted
                .iter()
                .enumerate()
                .filter(|(_, rs)| rs.is_subset(&route.relations))
                .map(|(i, _)| i)
                .collect();
            if indexes.is_empty() {
                continue;
            }
            let scope: BTreeSet<_> = indexes.iter().flat_map(|&i| &wanted[i]).collect();
            let key = blake3::hash(&canonical(&json!([origin, route.path, scope]))?)
                .to_hex()
                .to_string();
            let (tries, ok, hits) = history(store, &key)?;
            // Beta(1,1) priors. Prefer reliable, relevant responders over
            // untested peers. Cap the log-scaled size bonus at 30 points.
            let reliability = 100 * (ok + 1) / (tries + 2);
            let relevance = 100 * (hits + 1) / (ok + 2);
            let capacity = route.objects.checked_ilog2().unwrap_or(0).min(30);
            let score = 4 * u64::from(route.trust)
                + reliability
                + relevance
                + u64::from(capacity)
                + 20 * indexes.len() as u64;
            let score = score.saturating_sub(2 * route.path.len() as u64);
            let description = json!({"path":route.path,"trust":route.trust,"objects":route.objects,"relations":scope,
                "fragments":indexes,"attempts":tries,"successes":ok,"hits":hits,"reliability_pct":reliability,
                "hit_pct":relevance,"score":score});
            candidates.push(Candidate {
                key,
                path: route.path.clone(),
                indexes,
                score,
                description,
            });
        }
        candidates.sort_by(|a, b| b.score.cmp(&a.score).then(a.path.cmp(&b.path)));
        // Cover as many different split fragments as possible before
        // spending a limited fanout on replicas of already covered hops.
        if queries.len() > 1 {
            let mut covered = BTreeSet::<usize>::new();
            for i in 0..candidates.len() {
                let Some(best) = (i..candidates.len()).min_by_key(|&j| {
                    std::cmp::Reverse(
                        candidates[j]
                            .indexes
                            .iter()
                            .filter(|idx| !covered.contains(*idx))
                            .count(),
                    )
                }) else {
                    break;
                };
                if candidates[best]
                    .indexes
                    .iter()
                    .all(|idx| covered.contains(idx))
                {
                    break;
                }
                candidates[i..=best].rotate_right(1);
                covered.extend(candidates[i].indexes.iter().copied());
            }
        }
        Ok(candidates)
    }
}

fn history(store: &GraphStore, key: &str) -> Result<(u64, u64, u64)> {
    if !store.db.table_exists(None, "graph_route_history")? {
        return Ok((0, 0, 0));
    }
    let (tries, ok, hits): (i64, i64, i64) = store
        .db
        .query_row(
            "SELECT tries,ok,hits FROM graph_route_history WHERE key=?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or_default();
    ensure!(
        0 <= hits && hits <= ok && ok <= tries && tries < i64::MAX / 100,
        "invalid route counters"
    );
    Ok((tries.try_into()?, ok.try_into()?, hits.try_into()?))
}

impl Candidate {
    pub fn record(&self, store: &GraphStore, accepted: bool, hit: bool) -> Result<()> {
        store.db.execute_batch(
            "CREATE TABLE IF NOT EXISTS graph_route_history (
            key TEXT PRIMARY KEY, tries INTEGER NOT NULL, ok INTEGER NOT NULL, hits INTEGER NOT NULL
        ) WITHOUT ROWID;",
        )?;
        store.db.execute("INSERT INTO graph_route_history VALUES(?1,1,?2,?3)
            ON CONFLICT(key) DO UPDATE SET tries=tries+1, ok=ok+excluded.ok, hits=hits+excluded.hits",
            params![self.key,accepted,accepted && hit])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peer(n: u8) -> String {
        id_core::hex::hex_encode(
            &ed25519_dalek::SigningKey::from_bytes(&[n; 32])
                .verifying_key()
                .to_bytes(),
        )
    }
    #[test]
    fn test_network_requires_exact_relations_and_id_projection() -> Result<()> {
        // Oracle: each granted relation can constrain a path but cannot
        // authorize global enumeration or returning a property value.
        let scan = json!({"scan":"a","match":[],"return":["a"]});
        let mut view = json!({"match":[{"from":"a","to":"b","edge":"e","relation":"r"}],
            "return":["a","b","e"], "view":{"select":[{"var":"a","key":"label","as":"name"}]}});
        for local in [&scan, &view] {
            id_core::portable_graph::query::neighborhood(local)?;
            assert!(relations(local).is_err());
            assert!(compile::fragments(local).is_err());
            assert!(compile::validate_rows(local, &[]).is_err());
        }
        view.as_object_mut()
            .context("expected query object")?
            .remove("view");
        assert_eq!(relations(&view)?, BTreeSet::from(["r".to_owned()]));
        Ok(())
    }
    #[test]
    fn test_relay_scope_and_previous_hop() -> Result<()> {
        // Oracle: the signer and adjacent relay alone cannot authorize a
        // third reader on a longer chain. A forwarding host is not a leaf.
        let (origin, a, b, c) = (peer(1), peer(2), peer(3), peer(4));
        let plan = super::super::Plan {
            issued: 5,
            expires: 15,
            path: vec![a.clone(), b.clone(), c.clone()],
            query: vec![crate::graph::syntax::parse(
                "MATCH (a)-[e:likes]->(b) RETURN b",
            )?],
            direct: false,
            callback: None,
            mode: Mode::Ids,
        };
        let mut policy: Policy = serde_json::from_value(
            json!({"origins":[origin],"callers":[a,b],"relations":["likes"]}),
        )?;
        assert!(
            policy
                .authorize(&origin, &b, &c, &plan.path, &plan)
                .is_err()
        );
        policy.transit.insert(a.clone());
        assert!(
            policy
                .authorize(&origin, &b, &c, &plan.path, &plan)?
                .is_none()
        );
        assert!(
            policy
                .authorize(&origin, &a, &c, &plan.path, &plan)
                .is_err()
        );
        policy.forward = true;
        assert!(
            policy
                .authorize(&origin, &b, &c, &plan.path, &plan)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn test_first_hand_only_affects_eligible_routes() -> Result<()> {
        // Oracle: a verified hit beats an equally trusted, larger but
        // unavailable peer. Neither size nor history supersedes min_trust.
        let dir = tempfile::tempdir()?;
        let store = GraphStore::open(dir.path(), 0)?;
        let (origin, a, b, c) = (peer(1), peer(2), peer(3), peer(4));
        let policy: Policy = serde_json::from_value(json!({"min_trust":50,
            "peers":{(a.clone()):"a",(b.clone()):"b",(c.clone()):"c"},
            "routes":[{"path":[a],"trust":80,"relations":["likes"],"objects":1000000},
                      {"path":[b],"trust":80,"relations":["likes"]},
                      {"path":[c],"trust":49,"relations":["likes"],"objects":1000000000}]}))?;
        let query = [
            crate::graph::syntax::parse("MATCH (a)-[e:likes]->(b) RETURN b")?,
            crate::graph::syntax::parse("MATCH (a)-[e:owns]->(b) RETURN b")?,
        ];
        let ranking = policy.rank(&store, &origin, &query)?;
        assert_eq!(ranking.len(), 2);
        assert_eq!(ranking[0].path, [a]);
        assert_eq!(ranking[1].indexes, [0]);
        ranking[0].record(&store, false, false)?;
        ranking[1].record(&store, true, true)?;
        let again = policy.rank(&store, &origin, &query)?;
        assert_eq!(again[0].path, [b]);
        assert_eq!(again[0].description["hits"], 1);
        let mut expanded = policy;
        expanded.routes[2].trust = 50;
        expanded.routes[2].relations = BTreeSet::from(["owns".to_owned()]);
        let expanded = expanded.rank(&store, &origin, &query)?;
        assert_eq!(expanded[1].indexes, [1]);
        Ok(())
    }

    #[test]
    fn test_authorize_rejects_cycles_hop_overflow_and_inverted_validity() -> Result<()> {
        let (origin, a, b, c) = (peer(1), peer(2), peer(3), peer(4));
        let query = vec![crate::graph::syntax::parse(
            "MATCH (a)-[e:likes]->(b) RETURN b",
        )?];
        let policy: Policy = serde_json::from_value(json!({
            "origins": [origin],
            "callers": [origin, a, b],
            "transit": [a, b],
            "relations": ["likes"],
            "peers": {(a.clone()): "a", (b.clone()): "b", (c.clone()): "c"},
            "forward": true,
            "serve": true
        }))?;

        let cyclic = super::super::Plan {
            issued: 5,
            expires: 15,
            path: vec![a.clone(), b.clone(), a.clone()],
            query: query.clone(),
            direct: false,
            callback: None,
            mode: Mode::Ids,
        };
        assert!(
            policy
                .authorize(&origin, &origin, &a, &cyclic.path, &cyclic)
                .is_err()
        );

        let inverted = super::super::Plan {
            issued: 20,
            expires: 10,
            path: vec![a.clone()],
            query: query.clone(),
            direct: false,
            callback: None,
            mode: Mode::Ids,
        };
        assert!(
            policy
                .authorize(&origin, &origin, &a, &inverted.path, &inverted)
                .is_err()
        );

        let too_long: Vec<String> = (10u8..10u8 + (HOP_CEILING as u8) + 1)
            .map(peer)
            .collect();
        let over_ceiling = super::super::Plan {
            issued: 5,
            expires: 15,
            path: too_long,
            query,
            direct: false,
            callback: None,
            mode: Mode::Ids,
        };
        assert!(
            policy
                .authorize(&origin, &origin, &a, &over_ceiling.path, &over_ceiling)
                .is_err()
        );
        Ok(())
    }
}
