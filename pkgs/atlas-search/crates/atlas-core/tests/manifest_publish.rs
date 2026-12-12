//! Manifest writer tests (developing-today/code#6228 phase 5).
//!
//! Oracles: the design record
//! `doc/2026-11-05T13-03-49Z_design_atlas_manifest_filter_surface` —
//! §3 (the publish pass writes the manifest in the same transaction as
//! the labels it describes; a corpus never carries labels its manifest
//! doesn't declare), §6 (what a manifest can never do), and §8 phase 5
//! (a new `generic_list` dimension shipped by data alone).

use atlas_core::manifest::{
    Dimension, GenericLabel, Manifest, ManifestSource, Semantics, Shape, builtin_manifest,
    generic_list_filter, load_manifest, manifest_publish_stmts, publish_manifest_local,
};
use atlas_core::turso::write_batch_request;
use rusqlite::Connection;

fn source_app_manifest() -> Manifest {
    let mut dims = builtin_manifest().dimensions;
    dims.push(Dimension {
        name: "source_app".to_string(),
        shape: Shape::GenericList,
        semantics: Semantics::Exact,
        label_column: None,
    });
    Manifest::sealed(1, dims)
}

fn label(session: &str, dimension: &str, values: &[&str]) -> GenericLabel {
    GenericLabel {
        session_id: session.to_string(),
        dimension: dimension.to_string(),
        values: values.iter().map(|v| v.to_string()).collect(),
    }
}

fn corpus() -> Connection {
    let con = Connection::open_in_memory().expect("db");
    con.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY);
         CREATE TABLE session_labels (session_id TEXT PRIMARY KEY, kind TEXT);
         INSERT INTO sessions VALUES ('s1'), ('s2'), ('s3');",
    )
    .expect("corpus");
    con
}

/// The sessions a `source_app` filter selects, using the semantics the
/// *loaded* manifest declares — nothing about the dimension is code.
fn select(con: &Connection, values: &[&str]) -> Vec<String> {
    let loaded = load_manifest(con, &["main"]);
    let d = loaded
        .manifest
        .dimension("source_app")
        .expect("loaded manifest declares source_app");
    assert_eq!(d.shape, Shape::GenericList);
    let values: Vec<String> = values.iter().map(|v| v.to_string()).collect();
    let (frag, params) = generic_list_filter(&d.name, d.semantics, &values, "s.id");
    let sql = format!("SELECT s.id FROM sessions s WHERE {frag} ORDER BY s.id");
    let mut stmt = con.prepare(&sql).expect("prepare");
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |r| {
            r.get::<_, String>(0)
        })
        .expect("query");
    rows.map(|r| r.expect("row")).collect()
}

fn count(con: &Connection, sql: &str) -> i64 {
    con.query_row(sql, [], |r| r.get(0)).expect("count")
}

#[test]
fn a_new_generic_dimension_ships_by_manifest_alone() {
    // §8 phase 5's acceptance demonstration: the dimension key, its
    // values and its filter surface all arrive as data in one publish.
    let mut con = corpus();
    let manifest = source_app_manifest();
    let tx = con.transaction().expect("tx");
    tx.execute_batch(
        "INSERT INTO session_labels VALUES ('s1', 'chat'), ('s2', 'chat'), ('s3', 'chat')",
    )
    .expect("labels");
    publish_manifest_local(
        &tx,
        &manifest,
        &[
            label("s1", "source_app", &["mail"]),
            label("s2", "source_app", &["chat"]),
            label("s3", "source_app", &["mail", "chat"]),
        ],
    )
    .expect("publish");
    tx.commit().expect("commit");

    let loaded = load_manifest(&con, &["main"]);
    assert_eq!(
        loaded.source,
        ManifestSource::Table {
            schema: "main".to_string()
        }
    );
    assert!(loaded.warning.is_none());
    assert_eq!(loaded.manifest, manifest);
    assert_eq!(select(&con, &["mail"]), vec!["s1", "s3"]);
    assert_eq!(select(&con, &["chat"]), vec!["s2", "s3"]);
    assert!(
        select(&con, &["ma"]).is_empty(),
        "exact means whole elements"
    );
}

#[test]
fn a_rolled_back_publish_keeps_the_previous_manifest_and_labels_together() {
    let mut con = corpus();
    let first = source_app_manifest();
    let tx = con.transaction().expect("tx");
    publish_manifest_local(&tx, &first, &[label("s1", "source_app", &["mail"])]).expect("first");
    tx.commit().expect("commit");

    // A second publish whose label write fails after the manifest
    // write: the caller's rollback must take the manifest with it.
    let mut dims = first.dimensions.clone();
    dims.push(Dimension {
        name: "repo".to_string(),
        shape: Shape::GenericList,
        semantics: Semantics::Pattern,
        label_column: None,
    });
    let second = Manifest::sealed(1, dims);
    let tx = con.transaction().expect("tx");
    publish_manifest_local(&tx, &second, &[label("s2", "repo", &["code"])]).expect("second");
    assert!(
        tx.execute(
            "INSERT INTO session_labels VALUES ('s1', 'a'), ('s1', 'b')",
            []
        )
        .is_err(),
        "the label write fails on its primary key"
    );
    drop(tx); // rollback

    let loaded = load_manifest(&con, &["main"]);
    assert_eq!(loaded.manifest, first);
    assert_eq!(select(&con, &["mail"]), vec!["s1"]);
    assert_eq!(
        count(
            &con,
            "SELECT COUNT(*) FROM generic_labels WHERE dimension = 'repo'"
        ),
        0
    );
}

#[test]
fn a_publish_is_a_snapshot_so_old_generic_rows_go_with_it() {
    let mut con = corpus();
    let manifest = source_app_manifest();
    let tx = con.transaction().expect("tx");
    publish_manifest_local(
        &tx,
        &manifest,
        &[
            label("s1", "source_app", &["mail"]),
            label("s2", "source_app", &["mail"]),
        ],
    )
    .expect("first");
    tx.commit().expect("commit");

    let tx = con.transaction().expect("tx");
    publish_manifest_local(&tx, &manifest, &[label("s3", "source_app", &["mail"])]).expect("again");
    tx.commit().expect("commit");

    assert_eq!(select(&con, &["mail"]), vec!["s3"]);
    // One header row plus one row per dimension — never accumulated.
    assert_eq!(
        count(&con, "SELECT COUNT(*) FROM classification_manifest"),
        1 + manifest.dimensions.len() as i64
    );
}

#[test]
fn a_refused_publish_builds_no_statements() {
    let manifest = source_app_manifest();
    let refusals: Vec<(Manifest, Vec<GenericLabel>, &str)> = vec![
        // §3: labels the manifest doesn't declare.
        (
            manifest.clone(),
            vec![label("s1", "repo", &["x"])],
            "undeclared",
        ),
        // A generic row for a column-shape dimension.
        (
            manifest.clone(),
            vec![label("s1", "kind", &["x"])],
            "not generic_list",
        ),
        (
            manifest.clone(),
            vec![
                label("s1", "source_app", &["a"]),
                label("s1", "source_app", &["b"]),
            ],
            "duplicate",
        ),
        (
            manifest.clone(),
            vec![label("s1", "source_app", &[])],
            "at least one value",
        ),
        (
            manifest.clone(),
            vec![label("s1", "source_app", &[""])],
            "at least one value",
        ),
        (
            manifest.clone(),
            vec![label("", "source_app", &["a"])],
            "empty session",
        ),
        // An unsealed manifest: the loader would reject it, so the
        // writer refuses it rather than publish a corpus that falls back.
        (
            Manifest {
                content_hash: "deadbeef".to_string(),
                ..manifest.clone()
            },
            vec![],
            "content_hash",
        ),
        (
            Manifest::sealed(99, manifest.dimensions.clone()),
            vec![],
            "manifest_version 99",
        ),
        // §6.1: no sensitivity keys, ever.
        (
            Manifest::sealed(
                1,
                vec![Dimension {
                    name: "sensitivity_tier".to_string(),
                    shape: Shape::GenericList,
                    semantics: Semantics::Exact,
                    label_column: None,
                }],
            ),
            vec![],
            "sensitivity namespace",
        ),
    ];
    for (m, generic, why) in refusals {
        let err = manifest_publish_stmts(&m, &generic).expect_err(why);
        assert!(err.to_string().contains(why), "{why}: got {err}");
    }

    // And through the local writer: the corpus is untouched.
    let mut con = corpus();
    let tx = con.transaction().expect("tx");
    assert!(publish_manifest_local(&tx, &manifest, &[label("s1", "repo", &["x"])]).is_err());
    tx.commit().expect("commit");
    assert_eq!(
        count(
            &con,
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('classification_manifest', 'generic_labels')"
        ),
        0
    );
}

#[test]
fn the_turso_publish_is_one_conditioned_batch() {
    let manifest = source_app_manifest();
    let stmts =
        manifest_publish_stmts(&manifest, &[label("s1", "source_app", &["mail"])]).expect("stmts");
    let body = write_batch_request(&stmts);
    let requests = body["requests"].as_array().expect("requests");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["type"], "batch");
    assert_eq!(requests[1]["type"], "close");
    let steps = requests[0]["batch"]["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), stmts.len() + 3);
    assert_eq!(steps[0]["stmt"]["sql"], "BEGIN IMMEDIATE");
    assert!(steps[0].get("condition").is_none());
    // Every statement and the commit run only if the step before ran.
    for (i, step) in steps.iter().enumerate().take(steps.len() - 1).skip(1) {
        assert_eq!(step["condition"]["type"], "ok");
        assert_eq!(step["condition"]["step"], i - 1);
    }
    for (step, stmt) in steps[1..=stmts.len()].iter().zip(&stmts) {
        assert_eq!(step["stmt"]["sql"], stmt.sql.as_str());
        assert_eq!(
            step["stmt"]["args"].as_array().expect("args").len(),
            stmt.args.len()
        );
    }
    let commit = stmts.len() + 1;
    assert_eq!(steps[commit]["stmt"]["sql"], "COMMIT");
    let rollback = &steps[commit + 1];
    assert_eq!(rollback["stmt"]["sql"], "ROLLBACK");
    assert_eq!(rollback["condition"]["type"], "not");
    assert_eq!(rollback["condition"]["cond"]["type"], "ok");
    assert_eq!(rollback["condition"]["cond"]["step"], commit);
    // The header row's version travels as a hrana integer string.
    let header = &steps[5]["stmt"]["args"];
    assert_eq!(
        header[0],
        serde_json::json!({"type": "integer", "value": "1"})
    );
}
