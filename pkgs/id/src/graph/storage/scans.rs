//! Model checks for index-backed descriptor scans.

use std::time::Instant;

use id_core::portable_graph::{cid, plan::node, property};
use proptest::prelude::*;
use serde_json::json;

use super::*;

fn memory_store() -> Result<GraphStore> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(include_str!("../schema.sql"))?;
    Ok(GraphStore {
        db,
        bucket: PathBuf::new(),
        inline: 0,
    })
}

fn scan(limit: usize) -> Value {
    json!({"scan":"n","match":[],"return":["n"],"limit":limit,
        "where":[{"var":"n","key":"nodeNamespace","value":"events"}]})
}

fn constrain(req: &mut Value, key: &str, value: Value) {
    req["where"] = json!([req["where"][0], {"var":"n","key":key,"value":value}]);
}

fn compare(flags: &[u8], limit: usize) -> Result<()> {
    let mut a = memory_store()?;
    let mut b = memory_store()?;
    for (i, &bits) in flags.iter().enumerate() {
        let label = format!("event-{i}");
        let obj = match bits & 3 {
            0 => node("other", &label)?.0,
            1 => file(
                &cid(b"decoy"),
                5,
                &label,
                &["id.graph.node.v1/events".into()],
                "json",
            )?,
            _ => node("events", &label)?.0,
        };
        if bits & 4 == 0 {
            a.insert(obj.clone())?;
        }
        if bits & 12 != 0 {
            b.insert(obj)?;
        }
    }
    let mut model = a.snapshot()?;
    model.extend(b.snapshot()?);
    let stores = [&a, &b, &a];
    let mut req = scan(limit);
    for key in [None, Some("event-0"), Some("event-3")] {
        if let Some(name) = key {
            constrain(&mut req, "nodeName", json!(name));
        }
        let expected = super::super::query::query(&model, &req)?;
        ensure!(GraphStore::query_union(&stores, &req)? == expected);
    }
    Ok(())
}

proptest! {
    // Oracle: evaluate the same query on the complete deduplicated union.
    #[test]
    fn test_node_page_union(flags in prop::collection::vec(0u8..16, 0..16), k in 1usize..6) {
        let result = compare(&flags, k);
        prop_assert!(result.is_ok(), "{:?}", result);
    }
}

#[test]
fn test_page_verifies_before_counting_and_preserves_complete_views() -> Result<()> {
    // Oracle: a forged source before the first node consumes no LIMIT slot.
    // Aggregate, skip, order and a second predicate must see the later node.
    let mut a = memory_store()?;
    let mut b = memory_store()?;
    let mut nodes = Vec::new();
    for name in ["a", "b"] {
        let obj = node("events", name)?.0;
        nodes.push((a.insert(obj.clone())?, obj));
    }
    nodes.sort_by(|x, y| x.0.cmp(&y.0));
    let first = &nodes[0].0;
    let last = &nodes[1].0;
    let source = ["id.graph.node.v1/events".to_owned()];
    let mut decoy = String::new();
    for i in 0..1024 {
        let fake = file(&cid(b"x"), 1, &i.to_string(), &source, "json")?;
        if &validate(&fake)? < first {
            decoy = a.insert(fake)?;
            break;
        }
    }
    assert!(!decoy.is_empty());
    let mut req = scan(1);
    assert_eq!(a.query(&req)?, json!([{"n":first}]));
    assert_eq!(a.query_scope(&req)?.len(), 3);
    req["view"] = json!({"select":[{"agg":"count","as":"total"}]});
    assert_eq!(a.query(&req)?, json!([{"total":2}]));
    req["view"] = json!({"select":[{"var":"n","key":"id","as":"id"}],"skip":1});
    assert_eq!(a.query(&req)?, json!([{"id":last}]));
    req["view"] = json!({"select":[{"var":"n","key":"id","as":"id"}],
        "order":[{"by":"id","desc":true}]});
    assert_eq!(a.query(&req)?, json!([{"id":last}]));
    b.insert(nodes[1].1.clone())?;
    b.insert(property(last, "score", &json!(42))?)?;
    let mut req = scan(1);
    constrain(&mut req, "score", json!(42));
    assert_eq!(
        GraphStore::query_union(&[&a, &b], &req)?,
        json!([{"n":last}])
    );
    let mut req = scan(2);
    req["view"] = json!({"select":[{"var":"n","key":"score","as":"score"}]});
    let mut model = a.snapshot()?;
    model.extend(b.snapshot()?);
    assert_eq!(
        GraphStore::query_union(&[&a, &b], &req)?,
        super::super::query::query(&model, &req)?
    );
    constrain(&mut req, "id", json!(last));
    req["bind"] = json!({"n":first});
    assert_eq!(GraphStore::query_union(&[&a, &b], &req)?, json!([]));
    Ok(())
}

#[test]
fn test_namespace_page_above_snapshot_limit() -> Result<()> {
    // Oracle: sort independently computed canonical node IDs. The first
    // page and two point reads must work even though full scope is refused.
    let mut store = memory_store()?;
    let mut ids = Vec::new();
    let tx = store.db.transaction()?;
    {
        let mut stmt = tx.prepare("INSERT INTO objects VALUES(?1,?2)")?;
        for i in 0..100_001 {
            let bytes = canonical(&node("events", &i.to_string())?.0)?;
            let id = cid(&bytes);
            stmt.execute(params![id, bytes])?;
            ids.push(id);
        }
    }
    tx.commit()?;
    let exact = ids[75_000].clone();
    ids.sort_unstable();
    let sql = format!("EXPLAIN QUERY PLAN {NAMESPACE_PAGE}");
    let details = store
        .db
        .prepare(&sql)?
        .query_map(["id.graph.node.v1/events"], |r| r.get(3))?
        .collect::<rusqlite::Result<Vec<String>>>()?
        .join(" ");
    assert!(
        details.contains("graph_node_namespace") && !details.contains("TEMP B-TREE"),
        "{details}"
    );
    let mut req = scan(32);
    let start = Instant::now();
    let page = store.query(&req)?;
    let page_time = start.elapsed();
    let expected: Vec<_> = ids.iter().take(32).map(|id| json!({"n":id})).collect();
    assert_eq!(page, Value::Array(expected));
    assert_eq!(GraphStore::candidates(&[&store], &req, true)?.len(), 32);
    assert!(store.query_scope(&req).is_err());
    constrain(&mut req, "nodeName", json!("75000"));
    let start = Instant::now();
    assert_eq!(store.query(&req)?, json!([{"n":exact}]));
    let point_time = start.elapsed();
    req["where"] = json!([{"var":"n","key":"id","value":exact}]);
    assert_eq!(store.query(&req)?, json!([{"n":exact}]));
    eprintln!("100001 nodes, SQLite memory, 32 rows {page_time:?}, exact name {point_time:?}");
    Ok(())
}
