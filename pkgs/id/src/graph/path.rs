//! Indexed adjacency for local shortest paths. No votes, names, properties
//! or file aliases create implicit steps. Only explicit links are traversed.
use super::{GraphStore, PathQuery};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

impl GraphStore {
    /// Find a shortest path or non-empty cycle in one authorized collection.
    pub fn path(&self, query: &PathQuery) -> Result<Value> {
        Self::path_union(&[self], query)
    }

    /// Search up to eight local stores without materializing the entire graph.
    /// Return null if no path exists within the chosen hop bound. Exhausting
    /// the shared visit or byte budget is an error, not a negative result.
    pub fn path_union(stores: &[&Self], query: &PathQuery) -> Result<Value> {
        ensure!(
            (1..=8).contains(&stores.len()),
            "expected one to eight collections"
        );
        query.validate()?;
        let relation = if query.relations.is_empty() {
            String::new()
        } else {
            let marks = std::iter::repeat_n("?", query.relations.len())
                .collect::<Vec<_>>()
                .join(",");
            format!(" AND json_extract(CAST(descriptor AS TEXT), '$.relation') IN ({marks})")
        };
        let endpoints: &[&str] = match query.direction.as_str() {
            "out" => &["from"],
            "in" => &["to"],
            _ => &["from", "to"],
        };
        // Only fixed field names and placeholder counts enter SQL. Keep one
        // indexed statement per direction and per store across BFS steps.
        let mut statements = Vec::new();
        for store in stores {
            for endpoint in endpoints {
                let sql = format!(
                    "SELECT id,descriptor FROM objects
                    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link'
                    AND json_extract(CAST(descriptor AS TEXT), '$.{endpoint}')=?{relation}"
                );
                statements.push(store.db.prepare(&sql)?);
            }
        }
        let mut bytes = 64usize << 20;
        query.search_with(&mut |current, remaining| {
            let mut edges = BTreeMap::new();
            for stmt in &mut statements {
                let bindings =
                    std::iter::once(current).chain(query.relations.iter().map(String::as_str));
                let mut rows = stmt.query(rusqlite::params_from_iter(bindings))?;
                while let Some(row) = rows.next()? {
                    let id: String = row.get(0)?;
                    if edges.contains_key(&id) {
                        continue;
                    }
                    ensure!(edges.len() < remaining, "path work limit exceeded");
                    let raw = row.get_ref(1)?.as_blob()?;
                    bytes = bytes
                        .checked_sub(raw.len())
                        .context("path read exceeds 64 MiB")?;
                    let obj = id_core::json_unique::parse_json_without_duplicate_keys(
                        std::str::from_utf8(raw)?,
                    )?;
                    // search_with verifies the descriptor ID and direction.
                    edges.insert(id, obj);
                }
            }
            Ok(edges.into_iter().collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::{link, plan};
    use serde_json::json;

    #[test]
    fn test_union_matches_pure_cycle() -> Result<()> {
        // Oracle: two directed arcs live in different collections. The
        // only cycle visits both and has the same IDs as the pure union.
        let dir = tempfile::tempdir()?;
        let mut a = GraphStore::open(&dir.path().join("a"), 0)?;
        let mut b = GraphStore::open(&dir.path().join("b"), 0)?;
        let nodes = plan::Plan {
            operations: ["A", "B"]
                .map(|name| plan::Operation::Node {
                    namespace: "map".into(),
                    name: name.into(),
                })
                .to_vec(),
        };
        let ids = a.apply(&nodes)?;
        assert_eq!(b.apply(&nodes)?, ids);
        let first = a.insert(link(&ids[0], "r", &ids[1], "", false)?)?;
        let second = b.insert(link(&ids[1], "s", &ids[0], "", false)?)?;
        let mut q: PathQuery =
            serde_json::from_value(json!({"from":ids[0],"to":ids[0],"relations":["r","s"]}))?;
        assert!(a.path(&q)?.is_null());
        let mut snapshot = a.snapshot()?;
        snapshot.extend(b.snapshot()?);
        let actual = GraphStore::path_union(&[&a, &b], &q)?;
        assert_eq!(actual["edges"], json!([first, second]));
        assert_eq!(actual, q.search(&snapshot)?);
        q.direction = "in".into();
        let backwards = GraphStore::path_union(&[&b, &a], &q)?;
        assert_eq!(backwards["edges"], json!([second, first]));
        assert_eq!(backwards, q.search(&snapshot)?);
        q.relations.pop();
        assert!(GraphStore::path_union(&[&a, &b], &q)?.is_null());
        Ok(())
    }
}
