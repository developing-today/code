//! Binary-level mixed-embedder wiring (#18703, follow-on of
//! #18634): the shipped `atlas-search` binary must serve a shard
//! set through its CLI `--shards` entry point with the mixed-model
//! opt-in and the mandated-model embedder registered.
//!
//! Oracles:
//! * one-space dir (only the mandated model): the search succeeds
//!   and returns the planted top hit — the single-model path is
//!   unchanged;
//! * two-space dir (a second recorded model with no registered
//!   embedder): the search fails loudly naming the unregistered
//!   model with the binary's registration refusal — not the strict
//!   discovery refusal (discovery admitted the set) and not the
//!   core "no per-model embedder attached" refusal (the binary
//!   attached its adapter).

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value as Json;

const OTHER_MODEL: &str = "other-model-v2";
const DIM: usize = 8;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-binary-mixed-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// The fixture corpus DB (the cli_parity builder): chunk details
/// for ids 1..8 seed the tier stores used for hydration.
fn build_fixture_db(dir: &Path) -> PathBuf {
    let db = dir.join("fixture.db");
    let sql = std::fs::read_to_string(fixtures_dir().join("fixture_corpus.sql"))
        .expect("read corpus sql");
    let spec: Json = serde_json::from_str(
        &std::fs::read_to_string(fixtures_dir().join("fixture_spec.json")).expect("read spec"),
    )
    .expect("parse spec");
    let con = rusqlite::Connection::open(&db).expect("open fixture db");
    con.execute_batch(&sql).expect("load corpus sql");
    for (cid, vec) in spec["vectors"].as_object().expect("spec vectors") {
        let mut blob = Vec::new();
        for x in vec.as_array().expect("vec array") {
            blob.extend_from_slice(&(x.as_f64().expect("f64") as f32).to_le_bytes());
        }
        con.execute(
            "INSERT INTO vec_snowflake_m_v2_768_f32 (chunk_id, vec) VALUES (?, ?)",
            rusqlite::params![cid.parse::<i64>().expect("cid"), blob],
        )
        .expect("insert vec");
    }
    drop(con);
    db
}

fn qvec_file(dir: &Path) -> PathBuf {
    let spec: Json = serde_json::from_str(
        &std::fs::read_to_string(fixtures_dir().join("fixture_spec.json")).expect("read spec"),
    )
    .expect("parse spec");
    let p = dir.join("qvec.json");
    std::fs::write(&p, serde_json::to_string(&spec["qvec_raw"]).unwrap()).expect("write qvec");
    p
}

fn unit_vec(comps: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; DIM];
    for (i, x) in comps {
        v[*i] = *x;
    }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter_mut().for_each(|x| *x /= n);
    v
}

fn write_shard(dir: &Path, name: &str, chunks: &[(i64, Vec<f32>)], model: &str) {
    let (tier, topic, part) = atlas_core::shards::parse_shard_name(name).expect("shard name");
    let path = dir.join(format!("{name}.db"));
    let _ = std::fs::remove_file(&path);
    let con = rusqlite::Connection::open(&path).expect("create shard");
    con.execute_batch(&format!(
        "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
           chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL, \
           sensitivity TEXT);
         CREATE TABLE {} (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL);
         CREATE TABLE atlas_manifest (\"key\" TEXT PRIMARY KEY, value TEXT);",
        atlas_core::DEFAULT_VEC_TABLE
    ))
    .expect("shard schema");
    for (id, vec) in chunks {
        con.execute(
            "INSERT INTO chunks VALUES (?, ?, 0, 't', ?, 'personal')",
            rusqlite::params![id, format!("m{id}"), format!("h{id}")],
        )
        .expect("chunk");
        let blob: Vec<u8> = vec.iter().flat_map(|x| x.to_le_bytes()).collect();
        con.execute(
            &format!(
                "INSERT INTO {} VALUES (?, ?)",
                atlas_core::DEFAULT_VEC_TABLE
            ),
            rusqlite::params![id, blob],
        )
        .expect("vec");
    }
    for (k, v) in [
        ("shard", name.to_string()),
        ("tier", tier.name().to_string()),
        ("topic", topic),
        ("part", part.to_string()),
        ("expected_chunks", chunks.len().to_string()),
        ("metric", "cosine".to_string()),
        ("embedding_model", model.to_string()),
        ("engine", "tursodb".to_string()),
    ] {
        con.execute(
            "INSERT OR REPLACE INTO atlas_manifest VALUES (?, ?)",
            rusqlite::params![k, v],
        )
        .expect("manifest");
    }
}

fn run_search(db: &Path, qvec: &Path, shards_dir: &Path) -> std::process::Output {
    let spec = format!("dir:{}", shards_dir.display());
    Command::new(env!("CARGO_BIN_EXE_atlas-search"))
        .args([
            "search",
            "fixture query",
            "--mode",
            "vector",
            "--backend",
            "local",
            "--shards",
            &spec,
        ])
        .arg("--db")
        .arg(db)
        .env("ATLAS_SEARCH_QVEC_FILE", qvec)
        .env_remove("ATLAS_VEC_DB")
        .env_remove("ATLAS_SEARCH_VIA")
        .env_remove("ATLAS_SEARCH_URL")
        .env_remove("ATLAS_SEARCH_MODEL")
        .env_remove("ATLAS_VEC_TABLE")
        .output()
        .expect("run atlas-search")
}

fn chunk_ids(v: &Json, out: &mut Vec<i64>) {
    match v {
        Json::Object(map) => {
            for (k, val) in map {
                if k == "chunk_id"
                    && let Some(n) = val.as_i64()
                {
                    out.push(n);
                }
                chunk_ids(val, out);
            }
        }
        Json::Array(items) => {
            for item in items {
                chunk_ids(item, out);
            }
        }
        _ => {}
    }
}

#[test]
fn binary_serves_one_space_dir_and_refuses_unregistered_second_model() {
    let base = temp_dir("case");
    let db = build_fixture_db(&base);
    let qvec = qvec_file(&base);

    // One space: only the mandated model. Chunk 1's vector is the
    // (normalized) query vector itself — cosine 1.0, the top hit.
    let one = base.join("one-space");
    std::fs::create_dir_all(&one).expect("one-space dir");
    let spec: Json = serde_json::from_str(
        &std::fs::read_to_string(fixtures_dir().join("fixture_spec.json")).expect("read spec"),
    )
    .expect("parse spec");
    let qraw: Vec<f32> = spec["qvec_raw"]
        .as_array()
        .expect("qvec array")
        .iter()
        .map(|x| x.as_f64().expect("f64") as f32)
        .collect();
    write_shard(
        &one,
        "atlas-core-internal-work-01",
        &[(1, qraw), (2, unit_vec(&[(3, 1.0)]))],
        atlas_core::shards::EMBEDDING_MODEL_ID,
    );
    support::write_tier(&db, &one, atlas_core::shards::Tier::Internal, &[1, 2]);
    let out = run_search(&db, &qvec, &one);
    assert!(
        out.status.success(),
        "one-space search must succeed; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let envelope: Json =
        serde_json::from_slice(&out.stdout).expect("one-space stdout is a JSON envelope");
    assert!(
        envelope["notes"]
            .to_string()
            .contains("atlas-core-internal-content"),
        "one-space search must use the fixture content store: {envelope}"
    );
    let mut ids = Vec::new();
    chunk_ids(&envelope, &mut ids);
    assert!(
        ids.contains(&1),
        "one-space search must return planted chunk 1; envelope: {envelope}"
    );

    // Two spaces: the second shard records a model the binary has
    // no embedder for. Discovery must admit the set (mixed opt-in)
    // and the per-model path must refuse loudly naming the model.
    let two = base.join("two-space");
    std::fs::create_dir_all(&two).expect("two-space dir");
    write_shard(
        &two,
        "atlas-core-internal-work-01",
        &[(1, unit_vec(&[(0, 1.0)]))],
        atlas_core::shards::EMBEDDING_MODEL_ID,
    );
    write_shard(
        &two,
        "atlas-core-internal-media-01",
        &[(2, unit_vec(&[(1, 1.0)]))],
        OTHER_MODEL,
    );
    support::write_tier(&db, &two, atlas_core::shards::Tier::Internal, &[1, 2]);
    let out = run_search(&db, &qvec, &two);
    assert!(
        !out.status.success(),
        "two-space search with an unregistered model must fail"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "no embedder registered for embedding model `{OTHER_MODEL}`"
        )),
        "failure must be the binary's registration refusal naming the model; stderr: {stderr}"
    );
}
