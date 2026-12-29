//! Embedder compatibility boundary fixture (IDEA-0231, #23180).
//!
//! An embedder links the root `id` crate and reaches the graph only through
//! `id::graph`. This fixture is that embedder: a writer fills a store, a
//! headless reader opens it read-only, takes a snapshot and queries it, and a
//! renderer turns the result into text while seeing only a projection.
//!
//! Every path this file names is part of the promised surface. If one of them
//! moves, this file stops compiling, and the change has to be argued as a
//! compatibility break rather than slip through as a refactor. The surface
//! and its refusal semantics are recorded in
//! `book/library/embedder-boundary.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id::graph::portable_graph::{self, MAGIC, MAGIC_V2, Objects, cid, file, link, property};
use id::graph::{GraphStore, syntax};
use serde_json::{Value, json};

/// The only thing the renderer receives: labels and a relation, no store, no
/// descriptor and no content ID.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct LinkRow {
    from: String,
    relation: String,
    to: String,
}

/// A renderer that consumes only the projection.
fn render(rows: &[LinkRow]) -> String {
    let mut out = String::new();
    for row in rows {
        out.push_str(&format!("{} --{}--> {}\n", row.from, row.relation, row.to));
    }
    out
}

/// The embedder's projection step: query rows plus the snapshot they came
/// from become `LinkRow`s, sorted so the rendering is stable.
fn project(objects: &Objects, rows: &Value) -> Vec<LinkRow> {
    let label = |id: &Value| -> String {
        let id = id.as_str().expect("query rows hold IDs");
        objects[id]["label"]
            .as_str()
            .expect("file descriptors carry a label")
            .to_owned()
    };
    let mut projected: Vec<LinkRow> = rows
        .as_array()
        .expect("a query returns a list of rows")
        .iter()
        .map(|row| {
            let edge = row["e"].as_str().expect("the edge binding is an ID");
            LinkRow {
                from: label(&row["a"]),
                relation: objects[edge]["relation"]
                    .as_str()
                    .expect("a link names its relation")
                    .to_owned(),
                to: label(&row["b"]),
            }
        })
        .collect();
    projected.sort();
    projected
}

/// IDs the writer created, so the reader's view can be checked against them.
struct Written {
    ids: BTreeMap<&'static str, String>,
}

fn write_fixture(root: &std::path::Path) -> Written {
    let mut store = GraphStore::open(root, 0).unwrap();
    let mut ids = BTreeMap::new();
    for (name, body) in [
        ("groceries", "milk, eggs"),
        ("errands", "post office"),
        ("weekend", "hike"),
    ] {
        let id = store
            .insert(file(&cid(body.as_bytes()), body.len() as u64, name, &[], "text").unwrap())
            .unwrap();
        ids.insert(name, id);
    }
    let related = store
        .insert(link(&ids["groceries"], "related", &ids["errands"], "", false).unwrap())
        .unwrap();
    store
        .insert(link(&ids["errands"], "before", &ids["weekend"], "", false).unwrap())
        .unwrap();
    store
        .insert(property(&related, "pinned", &json!(true)).unwrap())
        .unwrap();
    ids.insert("related", related);
    Written { ids }
}

#[test]
fn a_headless_reader_renders_from_the_projection_alone() {
    let dir = tempfile::tempdir().unwrap();
    let written = write_fixture(dir.path());

    // Headless and read-only: no runtime, no network, no write handle.
    let reader = GraphStore::open_read_only(dir.path()).unwrap();
    let objects = reader.snapshot().unwrap();
    assert_eq!(objects.len(), 6, "three files, two links, one property");
    for id in written.ids.values() {
        assert!(
            objects.contains_key(id),
            "the snapshot holds what was written"
        );
    }

    let request = syntax::parse("MATCH (a)-[e]->(b) RETURN a,e,b").unwrap();
    let rows = reader.query(&request).unwrap();
    // The pure evaluator over the snapshot agrees with the store, so a
    // renderer can be fed from a snapshot it was handed, with no store.
    assert_eq!(
        portable_graph::query::query(&objects, &request).unwrap(),
        rows
    );

    let projection = project(&objects, &rows);
    assert_eq!(
        render(&projection),
        "errands --before--> weekend\ngroceries --related--> errands\n"
    );
}

#[test]
fn a_filtered_read_sees_only_the_matching_relation() {
    let dir = tempfile::tempdir().unwrap();
    let written = write_fixture(dir.path());
    let reader = GraphStore::open_read_only(dir.path()).unwrap();
    let objects = reader.snapshot().unwrap();

    let request = json!({
        "match": [{"from": "a", "edge": "e", "to": "b", "relation": "related"}],
        "where": [{"var": "e", "key": "pinned", "value": true}],
        "return": ["a", "e", "b"]
    });
    let rows = reader.query(&request).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["e"], json!(written.ids["related"]));
    assert_eq!(
        render(&project(&objects, &rows)),
        "groceries --related--> errands\n"
    );
}

#[test]
fn the_snapshot_serializes_to_a_versioned_reference_pack() {
    let dir = tempfile::tempdir().unwrap();
    write_fixture(dir.path());
    let objects = GraphStore::open_read_only(dir.path())
        .unwrap()
        .snapshot()
        .unwrap();
    let pack = portable_graph::reference_pack(&objects).unwrap();
    assert!(
        pack.starts_with(MAGIC) || pack.starts_with(MAGIC_V2),
        "a pack names its format version in its first line"
    );
    // Content IDs are stable: the same descriptor always has the same ID.
    for (id, descriptor) in &objects {
        assert_eq!(&portable_graph::validate(descriptor).unwrap(), id);
    }
}

#[test]
fn the_boundary_refuses_rather_than_guessing() {
    let dir = tempfile::tempdir().unwrap();

    // A missing collection is refused, not created, by a read-only open.
    assert!(GraphStore::open_read_only(&dir.path().join("absent")).is_err());
    assert!(!dir.path().join("absent").join("graph.sqlite3").exists());

    let root = dir.path().join("store");
    write_fixture(&root);
    let mut reader = GraphStore::open_read_only(&root).unwrap();
    let before = reader.snapshot().unwrap();

    // A read-only handle cannot write, and a refused write changes nothing.
    let stray = file(&cid(b"stray"), 5, "stray", &[], "text").unwrap();
    assert!(reader.insert(stray).is_err());
    assert_eq!(reader.snapshot().unwrap(), before);

    // The query language is read-only: write-shaped text does not parse.
    assert!(syntax::parse("CREATE (n)").is_err());
    assert!(syntax::parse("MATCH (a) DELETE a").is_err());

    // Unknown IDs and malformed IDs are errors, not empty answers.
    assert!(reader.get(&cid(b"never written")).is_err());
    assert!(reader.get("not-an-id").is_err());
}
