//! Replica-home discovery tests (developing-today/code#11213,
//! slice 3). A replica home is a directory of replica files kept
//! current by the sync-owning process; serve mode consumes it
//! through the `replica:<dir>` spec.
//!
//! Oracles:
//! * the same home opened through the plain `dir:` spec: the
//!   replica set must carry the identical snapshot material and
//!   the fan-out must return the identical hits;
//! * the named refusal `REPLICA_SECRET_TIER_REFUSED`: a secret-tier
//!   scan file in a replica home fails the open outright — under a
//!   personal ceiling (where `dir:` would quietly skip it) and
//!   under a secret-bearing ceiling alike — because a secret
//!   replica must never exist (design 5.5).

use std::path::{Path, PathBuf};

use atlas_core::filters::Filters;
use atlas_core::shards::scan::{FanoutQuery, fanout_scan};
use atlas_core::shards::{Tier, TierCeiling, open_from_spec, replica_home_targets};
use atlas_core::turso::REPLICA_SECRET_TIER_REFUSED;
use atlas_core::types::DEFAULT_VEC_TABLE;

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-replica-home-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A well-formed scan shard at `path` holding `chunks` (id,
/// sensitivity, vector) — the fixture shape of
/// `tests/replica_transport.rs`.
fn write_shard(path: &Path, name: &str, chunks: &[(i64, &str, [f32; 4])]) {
    let (tier, topic, part) = atlas_core::shards::parse_shard_name(name).expect("shard name");
    let _ = std::fs::remove_file(path);
    let con = rusqlite::Connection::open(path).expect("create shard");
    con.execute_batch(&format!(
        "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
           chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL, \
           sensitivity TEXT);
         CREATE TABLE {DEFAULT_VEC_TABLE} (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL);
         CREATE TABLE atlas_manifest (\"key\" TEXT PRIMARY KEY, value TEXT);"
    ))
    .expect("schema");
    for (id, sens, vec) in chunks {
        con.execute(
            "INSERT INTO chunks VALUES (?, ?, 0, ?, ?, ?)",
            rusqlite::params![
                id,
                format!("m{id}"),
                format!("text {id}"),
                format!("h{id}"),
                sens
            ],
        )
        .expect("chunk");
        con.execute(
            &format!("INSERT INTO {DEFAULT_VEC_TABLE} VALUES (?, ?)"),
            rusqlite::params![id, blob(vec)],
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
        (
            "embedding_model",
            "snowflake-arctic-embed-m-v2.0".to_string(),
        ),
        ("engine", "tursodb".to_string()),
    ] {
        con.execute(
            "INSERT INTO atlas_manifest VALUES (?, ?)",
            rusqlite::params![k, v],
        )
        .expect("manifest");
    }
}

const INTERNAL: &str = "atlas-core-internal-misc-01";
const PUBLIC: &str = "atlas-core-public-misc-01";
const SECRET: &str = "atlas-core-secret-misc-01";

fn home(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    write_shard(
        &dir.join(format!("{INTERNAL}.db")),
        INTERNAL,
        &[
            (1, "personal", [1.0, 0.0, 0.0, 0.0]),
            (2, "personal", [0.6, 0.8, 0.0, 0.0]),
            (3, "shareable", [0.0, 1.0, 0.0, 0.0]),
        ],
    );
    write_shard(
        &dir.join(format!("{PUBLIC}.db")),
        PUBLIC,
        &[
            (10, "shareable", [0.0, 0.0, 1.0, 0.0]),
            (11, "shareable", [0.8, 0.0, 0.6, 0.0]),
        ],
    );
    dir
}

fn scan(set: &atlas_core::shards::ShardSet) -> Vec<(i64, String)> {
    let filters =
        Filters::new(vec![], vec![], vec![], vec![], "personal", None, None).expect("filters");
    let hits = fanout_scan(
        set,
        &FanoutQuery {
            qvec: &[1.0, 0.0, 0.0, 0.0],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &filters,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .expect("fanout")
    .hits;
    hits.iter().map(|h| (h.chunk_id, h.shard.clone())).collect()
}

#[test]
fn replica_home_serves_the_same_set_and_hits_as_the_dir_spec() {
    let dir = home("serve");
    let ceiling = TierCeiling(Tier::Internal);
    let replica = open_from_spec(
        &format!("replica:{}", dir.display()),
        ceiling,
        DEFAULT_VEC_TABLE,
    )
    .expect("replica spec opens");
    let plain = open_from_spec(
        &format!("dir:{}", dir.display()),
        ceiling,
        DEFAULT_VEC_TABLE,
    )
    .expect("dir spec opens");

    assert_eq!(replica.shards().len(), 2);
    assert_eq!(
        replica
            .shards()
            .iter()
            .map(|s| (s.name.as_str(), s.tier, s.chunks))
            .collect::<Vec<_>>(),
        vec![(INTERNAL, Tier::Internal, 3), (PUBLIC, Tier::Public, 2)]
    );
    // The static-oracle check: identical set material, identical hits.
    assert_eq!(replica.snapshot_material(), plain.snapshot_material());
    assert_eq!(scan(&replica), scan(&plain));
    assert!(!scan(&replica).is_empty());
}

#[test]
fn replica_home_targets_name_tier_url_and_path() {
    let dir = home("targets");
    // A content store and a foreign file are not scan replicas.
    std::fs::write(dir.join("atlas-core-internal-content.db"), b"").expect("content file");
    std::fs::write(dir.join("notes.txt"), b"").expect("foreign file");

    let targets = replica_home_targets(&dir, "dezren39").expect("targets");
    assert_eq!(targets.len(), 2);
    let internal = &targets[0];
    assert_eq!(internal.database, INTERNAL);
    assert_eq!(internal.tier, Tier::Internal);
    assert_eq!(
        internal.remote_url,
        format!("libsql://{INTERNAL}-dezren39.turso.io")
    );
    assert!(internal.local_path.is_absolute());
    assert_eq!(
        internal.local_path.file_name().and_then(|n| n.to_str()),
        Some(format!("{INTERNAL}.db").as_str())
    );
    assert_eq!(targets[1].database, PUBLIC);
    assert_eq!(targets[1].tier, Tier::Public);
}

#[test]
fn a_secret_replica_file_fails_the_open_under_any_ceiling() {
    let dir = home("secret");
    write_shard(
        &dir.join(format!("{SECRET}.db")),
        SECRET,
        &[(20, "secret-bearing", [1.0, 0.0, 0.0, 0.0])],
    );

    for ceiling in [TierCeiling(Tier::Internal), TierCeiling(Tier::Secret)] {
        let err = match open_from_spec(
            &format!("replica:{}", dir.display()),
            ceiling,
            DEFAULT_VEC_TABLE,
        ) {
            Ok(_) => panic!("a secret replica must refuse the open"),
            Err(e) => e,
        };
        assert!(
            err.to_string().contains(REPLICA_SECRET_TIER_REFUSED),
            "ceiling {ceiling:?}: {err}"
        );
    }

    // The premise check: the same home under `dir:` serves the
    // internal/public shards and merely skips the secret one at a
    // personal ceiling — the replica spec is the fail-closed path.
    let plain = open_from_spec(
        &format!("dir:{}", dir.display()),
        TierCeiling(Tier::Internal),
        DEFAULT_VEC_TABLE,
    )
    .expect("dir spec opens");
    assert_eq!(plain.shards().len(), 2);
}
