//! Shard fan-out tests (developing-today/code#5755, slice 1) — no
//! live Turso, no secrets: shards are local SQLite files whose
//! connections carry `vector32` / `vector_distance_cos`, and the
//! statements are the very ones sent to a hosted shard.
//!
//! Oracles (the testing doctrine asks each test to name one):
//! * fan-out == one store holding the union of all shards, scanned
//!   with the identical statement (the monolith exact-scan oracle,
//!   same shape as the #5669 restore parity run);
//! * the connect log of a recording connector (physical ceiling:
//!   a tier above the ceiling is never connected);
//! * hand-computed orderings from planted vectors.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use atlas_core::backend::SearchBackend;
use atlas_core::filters::{Filters, turso_vector_scan_stmt};
use atlas_core::shards::{
    DirLister, DiscoveryOptions, FanoutQuery, LocalShardTransport, ShardConnector, ShardEndpoint,
    ShardLocation, ShardSet, ShardTransport, ShardedBackend, StaticLister, Tier, TierCeiling,
    discover, fanout_scan,
};
use atlas_core::turso::{PipelineTransport, qvec_json};
use atlas_core::types::{
    BranchHit, BranchPools, BranchQuery, ChunkDetail, DEFAULT_VEC_TABLE, MessageRow, NeighborRow,
    Row, Stmt, VectorBackend,
};
use atlas_core::{Error, Result};

const DIM: usize = 8;

// ------------------------------------------------------------ rng ------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        ((self.next() >> 11) as f64 / (1u64 << 53) as f64) as f32 * 2.0 - 1.0
    }
    fn vec(&mut self) -> Vec<f32> {
        let mut v: Vec<f32> = (0..DIM).map(|_| self.unit()).collect();
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter_mut().for_each(|x| *x /= n);
        v
    }
}

// ----------------------------------------------------------- fixtures ---

struct Chunk {
    id: i64,
    sens: &'static str,
    vec: Vec<f32>,
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-shards-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn create_store(path: &Path, chunks: &[Chunk]) -> rusqlite::Connection {
    let _ = std::fs::remove_file(path);
    let con = rusqlite::Connection::open(path).expect("create store");
    con.execute_batch(&format!(
        "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
           chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL, \
           sensitivity TEXT);
         CREATE TABLE {DEFAULT_VEC_TABLE} (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL);
         CREATE TABLE atlas_manifest (\"key\" TEXT PRIMARY KEY, value TEXT);"
    ))
    .expect("schema");
    con.execute_batch("BEGIN").expect("begin");
    for c in chunks {
        con.execute(
            "INSERT INTO chunks VALUES (?, ?, 0, ?, ?, ?)",
            rusqlite::params![
                c.id,
                format!("m{}", c.id),
                "t",
                format!("h{}", c.id),
                c.sens
            ],
        )
        .expect("chunk");
        con.execute(
            &format!("INSERT INTO {DEFAULT_VEC_TABLE} VALUES (?, ?)"),
            rusqlite::params![c.id, blob(&c.vec)],
        )
        .expect("vec");
    }
    con.execute_batch("COMMIT").expect("commit");
    con
}

fn manifest(con: &rusqlite::Connection, pairs: &[(&str, &str)]) {
    for (k, v) in pairs {
        con.execute(
            "INSERT OR REPLACE INTO atlas_manifest VALUES (?, ?)",
            rusqlite::params![k, v],
        )
        .expect("manifest");
    }
}

/// Write `<dir>/<name>.db` as a well-formed shard and return its rows.
fn write_shard(dir: &Path, name: &str, chunks: &[Chunk]) {
    let (tier, topic, part) = atlas_core::shards::parse_shard_name(name).expect("shard name");
    let con = create_store(&dir.join(format!("{name}.db")), chunks);
    manifest(
        &con,
        &[
            ("shard", name),
            ("tier", tier.name()),
            ("topic", &topic),
            ("part", &part.to_string()),
            ("expected_chunks", &chunks.len().to_string()),
            ("metric", "cosine"),
            ("embedding_model", "snowflake-arctic-embed-m-v2.0"),
            ("engine", "tursodb"),
        ],
    );
}

fn filters(ceiling: &str) -> Filters {
    Filters::new(vec![], vec![], vec![], vec![], ceiling, None, None).expect("filters")
}

/// Open connector with a connect log; `closed` tiers have no credential.
struct LogConnector {
    closed: Vec<Tier>,
    connects: Mutex<Vec<String>>,
    scan_in_flight: Arc<AtomicUsize>,
    scan_max: Arc<AtomicUsize>,
    scan_delay: Duration,
}

impl LogConnector {
    fn new(closed: Vec<Tier>) -> LogConnector {
        LogConnector {
            closed,
            connects: Mutex::new(Vec::new()),
            scan_in_flight: Arc::new(AtomicUsize::new(0)),
            scan_max: Arc::new(AtomicUsize::new(0)),
            scan_delay: Duration::ZERO,
        }
    }
    fn connected(&self) -> Vec<String> {
        let mut v = self.connects.lock().unwrap().clone();
        v.sort();
        v
    }
}

/// Counts concurrent scan statements (those using the distance fn).
struct Gauge {
    inner: LocalShardTransport,
    in_flight: Arc<AtomicUsize>,
    max: Arc<AtomicUsize>,
    delay: Duration,
}
impl PipelineTransport for Gauge {
    fn pipeline(&self, stmts: &[Stmt]) -> Result<Vec<Vec<Row>>> {
        let scan = stmts.iter().any(|s| s.sql.contains("vector_distance_cos"));
        if scan {
            let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(self.delay);
        }
        let out = self.inner.pipeline(stmts);
        if scan {
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
        }
        out
    }
}

/// Connector whose file transports are read-write: the
/// embedding-cache proof (#34352) needs shard files the cache
/// tier may write its table into — the owning-process shape.
/// The default test connector stays read-only, like the
/// production oracle/replica reads.
struct RwConnector;

impl ShardConnector for RwConnector {
    fn can_open(&self, _tier: Tier) -> bool {
        true
    }
    fn connect(&self, ep: &ShardEndpoint, _tier: Tier) -> Result<Arc<dyn ShardTransport>> {
        let ShardLocation::File(p) = &ep.location else {
            panic!("tests use files");
        };
        Ok(Arc::new(LocalShardTransport::open_read_write(p)?))
    }
}

impl ShardConnector for LogConnector {
    fn can_open(&self, tier: Tier) -> bool {
        !self.closed.contains(&tier)
    }
    fn connect(&self, ep: &ShardEndpoint, _tier: Tier) -> Result<Arc<dyn ShardTransport>> {
        self.connects.lock().unwrap().push(ep.name.clone());
        let ShardLocation::File(p) = &ep.location else {
            panic!("tests use files");
        };
        Ok(Arc::new(Gauge {
            inner: LocalShardTransport::open(p)?,
            in_flight: self.scan_in_flight.clone(),
            max: self.scan_max.clone(),
            delay: self.scan_delay,
        }))
    }
}

/// A corpus spread over shards, plus the union store (the oracle).
struct Corpus {
    dir: PathBuf,
    oracle: LocalShardTransport,
    all: Vec<(String, Vec<Chunk>)>,
}

/// Internal shards (several topics), one public, one secret, plus a
/// content store and a stray file that are not scan shards. Chunk
/// ids are globally unique, as in the restored core.
fn corpus(tag: &str, seed: u64) -> Corpus {
    let dir = temp_dir(tag);
    let mut rng = Rng(seed);
    let mut next_id = 1i64;
    let plan: &[(&str, usize)] = &[
        ("atlas-core-internal-work-01", 30),
        ("atlas-core-internal-work-02", 30),
        ("atlas-core-internal-media-01", 25),
        ("atlas-core-internal-misc-01", 10),
        ("atlas-core-public-docs-01", 12),
        ("atlas-core-secret-main-01", 9),
    ];
    let mut all = Vec::new();
    for (name, n) in plan {
        let mut chunks = Vec::new();
        for i in 0..*n {
            let sens = match (name.contains("-secret-"), name.contains("-public-"), i % 7) {
                (true, _, _) => "secret-bearing",
                (_, true, _) => "shareable",
                (_, _, 3) => "local-only",
                _ => "personal",
            };
            chunks.push(Chunk {
                id: next_id,
                sens,
                vec: rng.vec(),
            });
            next_id += 1;
        }
        write_shard(&dir, name, &chunks);
        all.push((name.to_string(), chunks));
    }
    // Not scan shards: a content store and an unrelated database.
    create_store(&dir.join("atlas-core-internal-content.db"), &[]);
    create_store(&dir.join("atlas.db"), &[]);
    let union: Vec<Chunk> = all
        .iter()
        .flat_map(|(_, cs)| {
            cs.iter().map(|c| Chunk {
                id: c.id,
                sens: c.sens,
                vec: c.vec.clone(),
            })
        })
        .collect();
    let opath = dir.join("oracle.sqlite");
    drop(create_store(&opath, &union));
    Corpus {
        dir,
        oracle: LocalShardTransport::open(&opath).expect("oracle"),
        all,
    }
}

impl Corpus {
    fn discover(&self, conn: &dyn ShardConnector, ceiling: Tier) -> Result<ShardSet> {
        discover(
            &DirLister {
                dir: self.dir.clone(),
            },
            conn,
            &DiscoveryOptions::new(TierCeiling(ceiling)),
        )
    }

    /// The oracle: the identical statement over the union store.
    fn oracle_top(&self, f: &Filters, q: &[f32], k: usize) -> Vec<(i64, f64)> {
        let stmt = turso_vector_scan_stmt(DEFAULT_VEC_TABLE, f, &qvec_json(q), k);
        self.oracle.pipeline(&[stmt]).unwrap()[0]
            .iter()
            .map(|r| (r.get_i64("cid").unwrap(), r.get_f64("dist").unwrap()))
            .collect()
    }
}

// -------------------------------------------------------------- tests ---

#[test]
fn discovery_resolves_shards_from_manifests_internal_first() {
    let c = corpus("discover", 11);
    let conn = LogConnector::new(vec![]);
    let set = c.discover(&conn, Tier::Secret).unwrap();
    let names: Vec<&str> = set.shards().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            // internal (topic, part order), then public, then secret
            "atlas-core-internal-media-01",
            "atlas-core-internal-misc-01",
            "atlas-core-internal-work-01",
            "atlas-core-internal-work-02",
            "atlas-core-public-docs-01",
            "atlas-core-secret-main-01",
        ]
    );
    let work1 = &set.shards()[2];
    assert_eq!(
        (work1.tier, work1.topic.as_str(), work1.part),
        (Tier::Internal, "work", 1)
    );
    assert_eq!((work1.chunks, work1.expected_chunks), (30, Some(30)));
    // The content store is named but not a scan shard; the stray DB is ignored.
    assert!(
        set.rejections
            .iter()
            .any(|r| r.name == "atlas-core-internal-content")
    );
    assert!(
        !conn
            .connected()
            .iter()
            .any(|n| n.contains("content") || n == "atlas")
    );
}

#[test]
fn new_shard_joins_without_code_changes_and_moves_the_snapshot_id() {
    let c = corpus("join", 12);
    let before = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    let id_before = before.snapshot_id();
    assert_eq!(before.snapshot_id(), id_before, "snapshot id is stable");

    // A brand-new topic shard appears on disk: next discovery has it.
    write_shard(
        &c.dir,
        "atlas-core-internal-recipes-01",
        &[Chunk {
            id: 9001,
            sens: "personal",
            vec: Rng(5).vec(),
        }],
    );
    let after = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    assert_eq!(after.shards().len(), before.shards().len() + 1);
    assert!(after.shards().iter().any(|s| s.topic == "recipes"));
    assert_ne!(after.snapshot_id(), id_before, "re-shard invalidates");

    // A row added to an existing shard (a promotion batch) changes counts.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-recipes-01.db")).unwrap();
    con.execute(
        "INSERT INTO chunks VALUES (9002, 'm', 0, 't', 'h9002', 'personal')",
        [],
    )
    .unwrap();
    let grown = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    assert_ne!(
        grown.snapshot_id(),
        after.snapshot_id(),
        "per-shard counts matter"
    );
}

#[test]
fn integrity_failures_abort_unless_lenient() {
    let c = corpus("integrity", 13);
    // Manifest says secret, name says internal: never trusted.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-misc-01.db")).unwrap();
    con.execute(
        "UPDATE atlas_manifest SET value = 'secret' WHERE \"key\" = 'tier'",
        [],
    )
    .unwrap();
    let err = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .err()
        .unwrap();
    assert!(err.to_string().contains("disagrees with its name"), "{err}");

    let lenient = discover(
        &DirLister { dir: c.dir.clone() },
        &LogConnector::new(vec![]),
        &DiscoveryOptions {
            lenient: true,
            ..DiscoveryOptions::new(TierCeiling(Tier::Internal))
        },
    )
    .unwrap();
    assert!(
        lenient
            .shards()
            .iter()
            .all(|s| s.name != "atlas-core-internal-misc-01")
    );
    assert!(
        lenient
            .rejections
            .iter()
            .any(|r| r.name == "atlas-core-internal-misc-01")
    );

    // A non-cosine shard must not be scanned with cosine.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-misc-01.db")).unwrap();
    con.execute(
        "UPDATE atlas_manifest SET value = 'internal' WHERE \"key\" = 'tier'",
        [],
    )
    .unwrap();
    con.execute(
        "UPDATE atlas_manifest SET value = 'l2' WHERE \"key\" = 'metric'",
        [],
    )
    .unwrap();
    let err = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .err()
        .unwrap();
    assert!(err.to_string().contains("not cosine"), "{err}");
}

#[test]
fn manifest_round_trip_carries_embedding_model() {
    // Oracle (#7646): the manifest key round-trips — a pairs map with
    // the key parses into the field, and one without it parses as
    // None (refusal is discovery's job, not the parser's).
    let mut pairs = std::collections::BTreeMap::new();
    for (k, v) in [
        ("shard", "atlas-core-internal-misc-01"),
        ("tier", "internal"),
        ("topic", "misc"),
        ("metric", "cosine"),
        ("embedding_model", "snowflake-arctic-embed-m-v2.0"),
    ] {
        pairs.insert(k.to_string(), v.to_string());
    }
    let m = atlas_core::shards::Manifest::from_pairs(&pairs).unwrap();
    assert_eq!(
        m.embedding_model.as_deref(),
        Some(atlas_core::shards::EMBEDDING_MODEL_ID)
    );
    pairs.remove("embedding_model");
    let m = atlas_core::shards::Manifest::from_pairs(&pairs).unwrap();
    assert_eq!(m.embedding_model, None);
}

#[test]
fn discovery_refuses_missing_and_mismatched_embedding_model() {
    // Oracle (#7646, M1/M2): a shard whose atlas_manifest lacks the
    // embedding_model key, or records a different model, is refused
    // at discovery with an error naming the shard and both model
    // identities; the uniform corpus (fixture-stamped with the
    // mandated id) discovers cleanly — see the other tests.
    let c = corpus("embedmodel", 31);

    // Missing key.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-misc-01.db")).unwrap();
    con.execute(
        "DELETE FROM atlas_manifest WHERE \"key\" = 'embedding_model'",
        [],
    )
    .unwrap();
    drop(con);
    let err = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .err()
        .unwrap();
    let msg = err.to_string();
    assert!(msg.contains("atlas-core-internal-misc-01"), "{msg}");
    assert!(msg.contains("embedding_model"), "{msg}");
    assert!(msg.contains("snowflake-arctic-embed-m-v2.0"), "{msg}");

    // Mismatched key.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-misc-01.db")).unwrap();
    con.execute(
        "INSERT OR REPLACE INTO atlas_manifest VALUES ('embedding_model', 'some-other-model-v9')",
        [],
    )
    .unwrap();
    drop(con);
    let err = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .err()
        .unwrap();
    let msg = err.to_string();
    assert!(msg.contains("atlas-core-internal-misc-01"), "{msg}");
    assert!(msg.contains("some-other-model-v9"), "{msg}");
    assert!(msg.contains("snowflake-arctic-embed-m-v2.0"), "{msg}");
}

#[test]
fn fanout_equals_monolith_oracle_over_random_queries() {
    let c = corpus("oracle", 21);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Secret)
        .unwrap();
    let mut rng = Rng(0x5eed);
    for round in 0..25 {
        let q = rng.vec();
        let k = 1 + (rng.next() % 40) as usize;
        for ceiling in ["shareable", "personal", "local-only", "secret-bearing"] {
            let f = filters(ceiling);
            let got = fanout_scan(
                &set,
                &FanoutQuery {
                    qvec: &q,
                    shard_top_k: 40,
                    global_top_k: k,
                    filters: &f,
                    topics: None,
                    ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
                },
            )
            .unwrap();
            let got: Vec<(i64, f64)> = got.hits.iter().map(|h| (h.chunk_id, h.dist)).collect();
            let want = c.oracle_top(&f, &q, k);
            // Same ids, same order, same distances (ties are measure-zero
            // with random vectors; the merge tie-break is unit-tested).
            assert_eq!(got.len(), want.len(), "round {round} {ceiling} k={k}");
            for (g, w) in got.iter().zip(&want) {
                assert_eq!(g.0, w.0, "round {round} {ceiling} k={k}");
                assert!((g.1 - w.1).abs() < 1e-12, "round {round} {ceiling}");
            }
        }
    }
}

#[test]
fn physical_ceiling_never_connects_to_tiers_above() {
    let c = corpus("ceiling", 31);
    // Plant the query as an exact copy of a secret chunk.
    let secret = &c.all.iter().find(|(n, _)| n.contains("secret")).unwrap().1[0];
    let (q, sid) = (secret.vec.clone(), secret.id);

    // Service opened at the internal ceiling: secret + (no-cred) tiers untouched.
    let conn = LogConnector::new(vec![Tier::Secret]);
    let set = c.discover(&conn, Tier::Internal).unwrap();
    assert!(
        conn.connected().iter().all(|n| !n.contains("secret")),
        "{:?}",
        conn.connected()
    );
    assert!(
        set.rejections
            .iter()
            .any(|r| r.name == "atlas-core-secret-main-01")
    );
    let f = filters("personal");
    let res = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 100,
            global_top_k: 100,
            filters: &f,
            topics: None,
            ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
        },
    )
    .unwrap();
    assert!(
        res.hits
            .iter()
            .all(|h| h.chunk_id != sid && h.tier != Tier::Secret)
    );
    assert!(res.scanned.iter().all(|n| !n.contains("secret")));

    // The same internal-only set refuses a secret-bearing caller outright.
    let f = filters("secret-bearing");
    let err = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 5,
            global_top_k: 5,
            filters: &f,
            topics: None,
            ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
        },
    )
    .err()
    .unwrap();
    assert!(
        err.to_string().contains("secret-capable")
            || err.to_string().contains("secret-capable credential"),
        "{err}"
    );

    // Ceiling at secret but no secret credential: discovery fails closed.
    let err = c
        .discover(&LogConnector::new(vec![Tier::Secret]), Tier::Secret)
        .err()
        .unwrap();
    assert!(err.to_string().contains("secret-tier credential"), "{err}");

    // Secret-capable consumer + explicit secret ceiling: exact match is rank 1.
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Secret)
        .unwrap();
    let res = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 3,
            global_top_k: 3,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Secret),
        },
    )
    .unwrap();
    assert_eq!(res.hits[0].chunk_id, sid);
    assert_eq!(res.hits[0].tier, Tier::Secret);
    assert!(res.hits[0].dist.abs() < 1e-6);

    // Default (personal) caller on the secret-capable set still never scans secret.
    let f = filters("personal");
    let res = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 100,
            global_top_k: 100,
            filters: &f,
            topics: None,
            ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
        },
    )
    .unwrap();
    assert!(res.scanned.iter().all(|n| !n.contains("secret")));
    assert!(res.hits.iter().all(|h| h.chunk_id != sid));

    // Public caller sees only the public tier.
    let f = filters("shareable");
    let res = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 100,
            global_top_k: 100,
            filters: &f,
            topics: None,
            ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
        },
    )
    .unwrap();
    assert_eq!(res.scanned, ["atlas-core-public-docs-01"]);
}

#[test]
fn topic_scope_touches_only_that_topics_shards() {
    let c = corpus("topic", 41);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    let f = filters("personal");
    let q = Rng(7).vec();
    let topics = vec!["work".to_string()];
    let res = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: Some(&topics),
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .unwrap();
    assert_eq!(
        res.scanned,
        ["atlas-core-internal-work-01", "atlas-core-internal-work-02"]
    );
    assert!(res.hits.iter().all(|h| h.shard.contains("-work-")));
}

#[test]
fn scans_run_in_parallel() {
    let c = corpus("parallel", 51);
    let mut conn = LogConnector::new(vec![]);
    conn.scan_delay = Duration::from_millis(120);
    let set = c.discover(&conn, Tier::Internal).unwrap();
    let f = filters("personal");
    let q = Rng(9).vec();
    let started = std::time::Instant::now();
    fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .unwrap();
    let n = set.shards().len();
    assert_eq!(n, 5);
    assert_eq!(
        conn.scan_max.load(Ordering::SeqCst),
        n,
        "all shards in flight together"
    );
    assert!(
        started.elapsed() < Duration::from_millis(120 * n as u64),
        "not serial"
    );
}

#[test]
fn unsupported_filters_fail_loudly_instead_of_dropping_them() {
    // Oracle: the fixture shards carry no session metadata, so a
    // session-filtered fan-out cannot evaluate the filter anywhere
    // it would scan — it must fail loudly (naming a shard) instead
    // of silently dropping the filter (#34290 gate; before it, all
    // filtered queries were refused outright, #6665).
    let c = corpus("filters", 61);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    let f = Filters::new(
        vec![],
        vec!["nixos".into()],
        vec![],
        vec![],
        "personal",
        None,
        None,
    )
    .unwrap();
    let err = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &Rng(1).vec(),
            shard_top_k: 5,
            global_top_k: 5,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .err()
    .unwrap();
    assert!(
        err.to_string().contains("carries no session metadata")
            && err.to_string().contains("atlas-core-"),
        "{err}"
    );
}

#[test]
fn failing_shard_fails_the_query() {
    let c = corpus("failing", 71);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    // Break one shard after discovery: drop its vec table.
    let con = rusqlite::Connection::open(c.dir.join("atlas-core-internal-work-02.db")).unwrap();
    con.execute_batch(&format!("DROP TABLE {DEFAULT_VEC_TABLE}"))
        .unwrap();
    let f = filters("personal");
    let err = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &Rng(2).vec(),
            shard_top_k: 5,
            global_top_k: 5,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .err()
    .unwrap();
    assert!(
        err.to_string().contains("atlas-core-internal-work-02"),
        "{err}"
    );
}

// ------------------------------------------------- ShardedBackend -------

/// Stands in for the monolith: serves FTS pools, records branch calls.
struct Monolith {
    seen: Mutex<Vec<(Option<String>, bool)>>,
}
impl SearchBackend for Monolith {
    fn name(&self) -> &'static str {
        "turso"
    }
    fn vec_table(&self) -> &str {
        DEFAULT_VEC_TABLE
    }
    fn notes(&self) -> Vec<String> {
        vec!["monolith note".into()]
    }
    fn branch_pools(&self, q: &BranchQuery, _f: &Filters) -> Result<BranchPools> {
        self.seen
            .lock()
            .unwrap()
            .push((q.match_expr.clone(), q.query_vector.is_some()));
        let mut p = BranchPools::default();
        if q.match_expr.is_some() {
            p.fts = vec![BranchHit {
                chunk_id: 999,
                dist: None,
            }];
        }
        if q.query_vector.is_some() {
            p.vector = vec![BranchHit {
                chunk_id: 888,
                dist: Some(0.0),
            }];
        }
        Ok(p)
    }
    fn chunk_details(&self, _ids: &[i64]) -> Result<Vec<ChunkDetail>> {
        Ok(vec![])
    }
    fn neighbors(&self, _m: &str, _c: i64, _n: i64) -> Result<Vec<NeighborRow>> {
        Ok(vec![])
    }
    fn message(&self, _m: &str) -> Result<Option<MessageRow>> {
        Ok(None)
    }
}

#[test]
fn sharded_backend_refresh_swaps_in_new_shards_and_moves_the_snapshot() {
    // #6666 slice 1 oracle: the shard files on disk. A shard file
    // that appears after the set was opened is invisible until
    // re-discovery; after refresh it is served, and the snapshot
    // id — the result-cache binding (#9943) — has moved, which is
    // what invalidates serve-mode cached results on rotation.
    let dir = temp_dir("refresh");
    let mut rng = Rng(7);
    let chunks: Vec<Chunk> = (1..=5)
        .map(|id| Chunk {
            id,
            sens: "personal",
            vec: rng.vec(),
        })
        .collect();
    write_shard(&dir, "atlas-core-internal-work-01", &chunks);
    let spec = format!("dir:{}", dir.display());
    let set =
        atlas_core::shards::open_from_spec(&spec, TierCeiling(Tier::Internal), DEFAULT_VEC_TABLE)
            .unwrap();
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set,
    )
    .with_refresh(spec, TierCeiling(Tier::Internal), Duration::ZERO);
    let before = be.snapshot_id().unwrap();
    assert_eq!(be.shard_set().shards().len(), 1);
    assert!(!be.refresh_shard_set(), "nothing changed on disk: no swap");
    let more: Vec<Chunk> = (6..=9)
        .map(|id| Chunk {
            id,
            sens: "personal",
            vec: rng.vec(),
        })
        .collect();
    write_shard(&dir, "atlas-core-internal-media-01", &more);
    assert!(be.refresh_shard_set(), "the new shard file must swap in");
    assert_eq!(be.shard_set().shards().len(), 2);
    assert_ne!(be.snapshot_id().unwrap(), before);
}

#[test]
fn sharded_backend_reports_the_shard_set_snapshot_id() {
    // #9943: the service's result cache binds entries to the
    // backend's snapshot id. A sharded backend reports its shard
    // set's id (which moves on re-shard / promotion); a backend
    // with no shard set reports None.
    let c = corpus("snapshot", 82);
    let set = Arc::new(
        c.discover(&LogConnector::new(vec![Tier::Secret]), Tier::Internal)
            .unwrap(),
    );
    let want = set.snapshot_id();
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set,
    );
    assert_eq!(be.snapshot_id(), Some(want));
    let mono = Monolith {
        seen: Mutex::new(vec![]),
    };
    assert_eq!(mono.snapshot_id(), None);
}

#[test]
fn sharded_backend_takes_vector_from_shards_and_fts_from_the_monolith() {
    let c = corpus("backend", 81);
    let set = Arc::new(
        c.discover(&LogConnector::new(vec![Tier::Secret]), Tier::Internal)
            .unwrap(),
    );
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set,
    );
    let q = Rng(3).vec();
    let f = filters("personal");
    let pools = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: Some("nix".into()),
                query_vector: Some(q.clone()),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &f,
        )
        .unwrap();
    assert_eq!(pools.fts[0].chunk_id, 999);
    let want = c.oracle_top(&f, &q, 10);
    let got: Vec<i64> = pools.vector.iter().map(|h| h.chunk_id).collect();
    assert_eq!(got, want.iter().map(|w| w.0).collect::<Vec<_>>());
    assert!(!got.contains(&888), "monolith vector pool is not consulted");
    // The monolith saw exactly one call: FTS only, no vector.
    assert_eq!(*be_inner_seen(&be), vec![(Some("nix".to_string()), false)]);
    assert!(
        be.notes()
            .iter()
            .any(|n| n.contains("shard fan-out over 5 shards"))
    );
    assert!(be.notes().contains(&"monolith note".to_string()));

    // Ceiling comes from the caller's filters: secret-bearing against an
    // internal-only consumer is refused.
    let err = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: None,
                query_vector: Some(q.clone()),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &filters("secret-bearing"),
        )
        .err()
        .unwrap();
    assert!(matches!(err, Error::Fatal(_)), "{err}");

    // Index strategies are served per shard (#32979): this set's
    // shards carry no verified index, so an index-mode request is
    // answered by the exact scan — the same pool as scan mode,
    // not a refusal.
    let idx_pools = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: None,
                query_vector: Some(q),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::IndexFill,
            },
            &f,
        )
        .unwrap();
    let idx_got: Vec<i64> = idx_pools.vector.iter().map(|h| h.chunk_id).collect();
    assert_eq!(idx_got, want.iter().map(|w| w.0).collect::<Vec<_>>());

    // FTS-only never touches the shards.
    let pools = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: Some("x".into()),
                query_vector: None,
                pool: 5,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &f,
        )
        .unwrap();
    assert!(pools.vector.is_empty() && pools.fts.len() == 1);
}

#[test]
fn sharded_backend_filtered_queries_fail_loudly_without_shard_metadata() {
    // #34290 supersedes the #6665 monolith detour: filtered queries
    // are served by the fan-out itself when the shards carry
    // session metadata, and — the case here, where the fixture
    // shards predate the metadata step — fail loudly naming a
    // shard. The wrapped monolith is never consulted for a
    // filtered query again. (The served-from-shards case is proven
    // in tests/content_stores.rs, whose fixtures carry metadata.)
    let c = corpus("backend-filtered", 97);
    let set = Arc::new(
        c.discover(&LogConnector::new(vec![Tier::Secret]), Tier::Internal)
            .unwrap(),
    );
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set,
    );
    let q = Rng(5).vec();
    let f = Filters::new(
        vec!["code".to_string()],
        vec![],
        vec![],
        vec![],
        "personal",
        None,
        None,
    )
    .unwrap();
    // fanout_scan refuses the same filters loudly, naming a shard.
    assert!(
        fanout_scan(
            &be.shard_set(),
            &FanoutQuery {
                qvec: &q,
                shard_top_k: 10,
                global_top_k: 10,
                filters: &f,
                topics: None,
                ceiling: TierCeiling(Tier::Internal),
            },
        )
        .unwrap_err()
        .to_string()
        .contains("carries no session metadata")
    );
    // branch_pools surfaces the same refusal; no branch is served
    // by the monolith.
    let err = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: Some("nix".into()),
                query_vector: Some(q.clone()),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &f,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("carries no session metadata"),
        "{err}"
    );
    // The monolith saw only the FTS-only fallback call (no content
    // stores are attached here, so the keyword branch keeps its
    // pre-#34290 home); it was never asked for the vector branch,
    // and never for both branches at once as the #6665 detour did.
    assert_eq!(
        *be.inner().seen.lock().unwrap(),
        vec![(Some("nix".to_string()), false)]
    );
    // Vector-only filtered queries fail the same way, without any
    // further monolith call.
    let err = be
        .branch_pools(
            &BranchQuery {
                query_text: None,
                match_expr: None,
                query_vector: Some(q),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &f,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("carries no session metadata"),
        "{err}"
    );
    assert_eq!(be.inner().seen.lock().unwrap().len(), 1);
}

fn be_inner_seen(
    be: &ShardedBackend<Monolith>,
) -> std::sync::MutexGuard<'_, Vec<(Option<String>, bool)>> {
    // The first (hybrid) call is the only one recorded at this point.
    be.inner().seen.lock().unwrap()
}

#[test]
fn static_lister_and_unknown_hosts_work_like_any_lister() {
    // A lister can name hosted shards without opening them: tiers with no
    // credential are filtered before any connect (nothing to dial here).
    let lister = StaticLister(vec![ShardEndpoint {
        name: "atlas-core-secret-main-01".into(),
        location: ShardLocation::Turso {
            host: "example.invalid".into(),
        },
    }]);
    let conn = LogConnector::new(vec![Tier::Secret]);
    let set = discover(
        &lister,
        &conn,
        &DiscoveryOptions::new(TierCeiling(Tier::Internal)),
    )
    .unwrap();
    assert!(set.shards().is_empty());
    assert!(conn.connected().is_empty());
}

// ------------------------------------------------------- corpus scope --

/// Stamp a shard file's manifest with a `source_unit` pair, the way
/// a promotion writes it (aggregate.rs `write_shard`).
fn stamp_source_unit(dir: &Path, shard: &str, unit: &str) {
    let con = rusqlite::Connection::open(dir.join(format!("{shard}.db"))).unwrap();
    con.execute(
        "INSERT OR REPLACE INTO atlas_manifest VALUES ('source_unit', ?1)",
        rusqlite::params![unit],
    )
    .unwrap();
}

#[test]
fn manifest_round_trip_carries_source_unit() {
    // Oracle (#16880): the manifest key round-trips — a pairs map
    // with `source_unit` parses into the field, and one without it
    // parses as None (scoping is discovery/selection's job).
    let mut pairs = std::collections::BTreeMap::new();
    for (k, v) in [
        ("shard", "atlas-core-internal-work-01"),
        ("tier", "internal"),
        ("topic", "work"),
        ("metric", "cosine"),
        ("source_unit", "agent-memory"),
    ] {
        pairs.insert(k.to_string(), v.to_string());
    }
    let m = atlas_core::shards::Manifest::from_pairs(&pairs).unwrap();
    assert_eq!(m.source_unit.as_deref(), Some("agent-memory"));
    pairs.remove("source_unit");
    let m = atlas_core::shards::Manifest::from_pairs(&pairs).unwrap();
    assert_eq!(m.source_unit, None);
}

#[test]
fn corpus_scope_limits_fanout_to_scoped_shards() {
    // Oracle (#16880): with a corpus scope, the fan-out scans only
    // shards whose manifest `source_unit` is in scope — selection
    // happens before any branch query runs — hits carry their
    // corpus, and an unattributed shard (no `source_unit`) is
    // outside every scope. Without a scope the fan-out is unchanged.
    let c = corpus("corpusscope", 41);
    stamp_source_unit(&c.dir, "atlas-core-internal-work-01", "agent-memory");
    stamp_source_unit(&c.dir, "atlas-core-internal-work-02", "agent-memory");
    stamp_source_unit(&c.dir, "atlas-core-internal-media-01", "fleet-memory");
    // misc-01 stays unstamped: unattributed.
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Secret)
        .unwrap();
    let unit_of: std::collections::HashMap<&str, Option<&str>> = set
        .shards()
        .iter()
        .map(|s| (s.name.as_str(), s.source_unit.as_deref()))
        .collect();
    assert_eq!(
        unit_of["atlas-core-internal-work-01"],
        Some("agent-memory"),
        "discovery carries the manifest's source_unit"
    );
    assert_eq!(unit_of["atlas-core-internal-misc-01"], None);

    let agent_chunks: std::collections::HashSet<i64> = c
        .all
        .iter()
        .filter(|(n, _)| n.contains("-work-"))
        .flat_map(|(_, cs)| cs.iter().map(|ch| ch.id))
        .collect();
    let q = Rng(7).vec();
    let run = |corpora: Vec<String>| {
        let mut f = filters("secret-bearing");
        f.corpora = corpora;
        fanout_scan(
            &set,
            &FanoutQuery {
                qvec: &q,
                shard_top_k: 40,
                global_top_k: 40,
                filters: &f,
                topics: None,
                ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
            },
        )
        .unwrap()
    };

    let scoped = run(vec!["agent-memory".to_string()]);
    let mut scanned = scoped.scanned.clone();
    scanned.sort();
    assert_eq!(
        scanned,
        ["atlas-core-internal-work-01", "atlas-core-internal-work-02"],
        "only in-scope shards are scanned"
    );
    assert!(!scoped.hits.is_empty());
    for h in &scoped.hits {
        assert!(
            agent_chunks.contains(&h.chunk_id),
            "hit from out-of-scope shard"
        );
        assert_eq!(h.corpus.as_deref(), Some("agent-memory"));
    }

    // A scope naming only the unattributed shard's would-be corpus
    // scans nothing: unattributed is outside every scope.
    let none = run(vec!["no-such-corpus".to_string()]);
    assert!(none.scanned.is_empty());
    assert!(none.hits.is_empty());

    // Unscoped: every shard is scanned, as before.
    let unscoped = run(vec![]);
    assert_eq!(unscoped.scanned.len(), set.shards().len());
}

// ------------------------------------------------- mixed models (#18634) --

const OTHER_MODEL: &str = "other-model-v2";

/// write_shard with a chosen recorded embedding model.
fn write_shard_model(dir: &Path, name: &str, chunks: &[Chunk], model: &str) {
    let (tier, topic, part) = atlas_core::shards::parse_shard_name(name).expect("shard name");
    let con = create_store(&dir.join(format!("{name}.db")), chunks);
    manifest(
        &con,
        &[
            ("shard", name),
            ("tier", tier.name()),
            ("topic", &topic),
            ("part", &part.to_string()),
            ("expected_chunks", &chunks.len().to_string()),
            ("metric", "cosine"),
            ("embedding_model", model),
            ("engine", "tursodb"),
        ],
    );
}

fn unit_vec(dim: usize, comps: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; dim];
    for (i, x) in comps {
        v[*i] = *x;
    }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter_mut().for_each(|x| *x /= n);
    v
}

/// Two shards in two embedding spaces, with planted vectors whose
/// raw distances would merge in a different order than the ranks:
/// space B's second hit (dist 0.005) is closer than space A's
/// second hit (dist 0.02), so a raw merge puts it ahead; rank
/// fusion must not.
fn two_space_dir(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    let a = vec![
        Chunk {
            id: 1,
            sens: "personal",
            vec: unit_vec(DIM, &[(0, 1.0)]),
        },
        Chunk {
            id: 2,
            sens: "personal",
            vec: unit_vec(DIM, &[(0, 0.98), (1, 0.199)]),
        },
        Chunk {
            id: 3,
            sens: "personal",
            vec: unit_vec(DIM, &[(2, 1.0)]),
        },
    ];
    let b = vec![
        Chunk {
            id: 4,
            sens: "personal",
            vec: unit_vec(DIM, &[(1, 1.0)]),
        },
        Chunk {
            id: 5,
            sens: "personal",
            vec: unit_vec(DIM, &[(0, 0.0999), (1, 0.995)]),
        },
    ];
    write_shard_model(
        &dir,
        "atlas-core-internal-work-01",
        &a,
        "snowflake-arctic-embed-m-v2.0",
    );
    write_shard_model(&dir, "atlas-core-internal-media-01", &b, OTHER_MODEL);
    dir
}

fn discover_mixed(dir: &Path) -> Result<ShardSet> {
    let mut opts = DiscoveryOptions::new(TierCeiling(Tier::Internal));
    opts.allow_mixed_models = true;
    discover(
        &DirLister {
            dir: dir.to_path_buf(),
        },
        &LogConnector::new(vec![]),
        &opts,
    )
}

#[test]
fn mixed_model_discovery_requires_the_opt_in() {
    // Oracle: the #7646 refusal — without the opt-in, a shard of a
    // different recorded model aborts discovery; with it, the set
    // forms and both identities are recorded.
    let dir = two_space_dir("mixed-discovery");
    let err = discover(
        &DirLister { dir: dir.clone() },
        &LogConnector::new(vec![]),
        &DiscoveryOptions::new(TierCeiling(Tier::Internal)),
    )
    .err()
    .unwrap();
    assert!(err.to_string().contains(OTHER_MODEL), "{err}");
    let set = discover_mixed(&dir).unwrap();
    let mut models: Vec<&str> = set
        .shards()
        .iter()
        .map(|s| s.embedding_model.as_str())
        .collect();
    models.sort();
    assert_eq!(
        models,
        vec!["other-model-v2", "snowflake-arctic-embed-m-v2.0"]
    );
}

#[test]
fn fanout_scan_multi_fuses_two_spaces_by_rank() {
    // Oracle: hand-computed RRF over the planted ranks. Branch A
    // ranks [1, 2, 3], branch B ranks [4, 5]; with k=10 the fused
    // order is [1, 4, 2, 5, 3] — chunk 2 (rank 2 in A) ahead of
    // chunk 5 (rank 2 in B) on the chunk-id tie-break, even though
    // chunk 5's raw distance (0.005) beats chunk 2's (0.02).
    let dir = two_space_dir("mixed-fanout");
    let set = discover_mixed(&dir).unwrap();
    let f = filters("personal");
    let qa = unit_vec(DIM, &[(0, 1.0)]);
    let qb = unit_vec(DIM, &[(1, 1.0)]);
    let vectors = vec![
        ("snowflake-arctic-embed-m-v2.0".to_string(), qa),
        (OTHER_MODEL.to_string(), qb),
    ];
    let res = atlas_core::shards::fanout_scan_multi(
        &set,
        &atlas_core::shards::MultiFanoutQuery {
            vectors: &vectors,
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
            rrf_k: 10,
        },
    )
    .unwrap();
    let ids: Vec<i64> = res.hits.iter().map(|h| h.chunk_id).collect();
    assert_eq!(ids, vec![1, 4, 2, 5, 3]);
    // The branch record names each branch's model (the trace's
    // branch-level record).
    assert_eq!(res.branches.len(), 2);
    let branch_hits = |m: &str| res.branches.iter().find(|b| b.model == m).map(|b| b.hits);
    assert_eq!(branch_hits("snowflake-arctic-embed-m-v2.0"), Some(3));
    assert_eq!(branch_hits(OTHER_MODEL), Some(2));
    assert_eq!(res.scanned.len(), 2);

    // The single-vector path still refuses the mixed set (#7646 M1).
    let err = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &unit_vec(DIM, &[(0, 1.0)]),
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .err()
    .unwrap();
    assert!(err.to_string().contains("mixes embedding models"), "{err}");

    // A missing per-model vector is a refusal, not a substitution.
    let err = atlas_core::shards::fanout_scan_multi(
        &set,
        &atlas_core::shards::MultiFanoutQuery {
            vectors: &vectors[..1],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
            rrf_k: 10,
        },
    )
    .err()
    .unwrap();
    assert!(err.to_string().contains(OTHER_MODEL), "{err}");
}

#[test]
fn fanout_scan_multi_single_model_matches_fanout_scan() {
    // Oracle: the single-model fan-out itself — the multi path on
    // a one-model set must be byte-identical (the A8 golden rule).
    let c = corpus("mixed-single", 41);
    let set = Arc::new(
        c.discover(&LogConnector::new(vec![Tier::Secret]), Tier::Internal)
            .unwrap(),
    );
    let f = filters("personal");
    let q = Rng(9).vec();
    let one = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .unwrap();
    let vectors = vec![("snowflake-arctic-embed-m-v2.0".to_string(), q.clone())];
    let multi = atlas_core::shards::fanout_scan_multi(
        &set,
        &atlas_core::shards::MultiFanoutQuery {
            vectors: &vectors,
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
            rrf_k: 10,
        },
    )
    .unwrap();
    assert_eq!(one.hits, multi.hits);
    assert_eq!(one.scanned, multi.scanned);
    assert_eq!(multi.branches.len(), 1);
}

struct TwoModelEmbedder;

impl atlas_core::embed::ModelQueryEmbedder for TwoModelEmbedder {
    fn embed_query_for_model(&self, model: &str, _text: &str, _trunc: usize) -> Result<Vec<f32>> {
        match model {
            "snowflake-arctic-embed-m-v2.0" => Ok(unit_vec(DIM, &[(0, 1.0)])),
            OTHER_MODEL => Ok(unit_vec(DIM, &[(1, 1.0)])),
            other => Err(atlas_core::Error::fatal(format!(
                "no embedder for model {other}"
            ))),
        }
    }
}

#[test]
fn sharded_backend_mixed_model_embeds_per_model_and_records_provenance() {
    // Oracle: the same hand-computed fusion as the fan-out test,
    // driven through branch_pools; the per-candidate provenance
    // (what the query trace records) names both models, and the
    // branch note lands in the backend's notes.
    let dir = two_space_dir("mixed-backend");
    let set = Arc::new(discover_mixed(&dir).unwrap());
    let f = filters("personal");
    let query = |be: &ShardedBackend<Monolith>| {
        be.branch_pools(
            &BranchQuery {
                query_text: Some("anything".to_string()),
                match_expr: None,
                query_vector: Some(unit_vec(DIM, &[(0, 1.0)])),
                pool: 10,
                shard_top_k: 10,
                global_top_k: 10,
                vector_backend: VectorBackend::Scan,
            },
            &f,
        )
    };
    // Without a per-model embedder the mixed set is refused.
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set.clone(),
    );
    let err = query(&be).err().unwrap();
    assert!(err.to_string().contains("mixes embedding models"), "{err}");

    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        set,
    )
    .with_model_embedder(Arc::new(TwoModelEmbedder));
    let pools = query(&be).unwrap();
    let ids: Vec<i64> = pools.vector.iter().map(|h| h.chunk_id).collect();
    assert_eq!(ids, vec![1, 4, 2, 5, 3]);
    assert_eq!(
        pools.candidate_models.get(&1).map(String::as_str),
        Some("snowflake-arctic-embed-m-v2.0")
    );
    assert_eq!(
        pools.candidate_models.get(&4).map(String::as_str),
        Some(OTHER_MODEL)
    );
    assert!(
        be.notes()
            .iter()
            .any(|n| n.contains("fused by rank") && n.contains(OTHER_MODEL)),
        "notes: {:?}",
        be.notes()
    );
}

// ------------------------------------------------------- #34352 --------

use atlas_core::backend::BranchStreamEvent;
use atlas_core::embed::QueryEmbedder;
use atlas_core::embed_cache::{
    CachingEmbedder, QueryEmbeddingCache, RawQueryEmbedder, SharedEmbeddingStore, cache_key,
};
use atlas_core::shards::{MergeProof, ShardEmbeddingStore, fanout_scan_streaming};
use std::sync::atomic::{AtomicBool, AtomicU32};

/// #34352 oracle: the monolith (union store, identical statement).
/// With the first pull deliberately far too shallow (2 per shard)
/// for the requested N, the threshold loop must keep pulling until
/// the merged top-N is the oracle's top-N — ids, order and scores.
#[test]
fn fanout_threshold_pull_equals_oracle_with_shallow_first_pull() {
    let c = corpus("threshold", 41);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Secret)
        .unwrap();
    let mut rng = Rng(0x7a32);
    for round in 0..12 {
        let q = rng.vec();
        let k = [5usize, 17, 40][round % 3];
        for ceiling in ["personal", "secret-bearing"] {
            let f = filters(ceiling);
            let got = fanout_scan(
                &set,
                &FanoutQuery {
                    qvec: &q,
                    shard_top_k: 2,
                    global_top_k: k,
                    filters: &f,
                    topics: None,
                    ceiling: TierCeiling::from_sensitivity(f.max_sensitivity),
                },
            )
            .unwrap();
            let want = c.oracle_top(&f, &q, k);
            let got_pairs: Vec<(i64, f64)> =
                got.hits.iter().map(|h| (h.chunk_id, h.dist)).collect();
            assert_eq!(got_pairs.len(), want.len(), "round {round} {ceiling} k={k}");
            for (g, w) in got_pairs.iter().zip(&want) {
                assert_eq!(g.0, w.0, "round {round} {ceiling} k={k}");
                assert!((g.1 - w.1).abs() < 1e-12, "round {round} {ceiling} k={k}");
            }
            // The proof: one branch, every shard settled, and the
            // cutoff is the Nth hit's distance.
            assert_eq!(got.proofs.len(), 1);
            let proof: &MergeProof = &got.proofs[0];
            assert!(proof.shards.iter().all(|s| s.settled), "{proof:?}");
            assert_eq!(proof.cutoff_dist, got.hits.last().map(|h| h.dist));
            if k > 2 * proof.shards.len() {
                assert!(
                    proof.rounds > 1,
                    "k={k} cannot settle in one shallow round: {proof:?}"
                );
            }
        }
    }
}

/// #34352 hand-computed tie oracle: two chunks at EXACTLY the
/// cutoff distance in different shards. The merge tie-break seats
/// work-01's chunk; work-02's shard sits exactly AT the cutoff
/// after round 1, which must NOT settle it (its unpulled candidate
/// could still win a tie-break in general) — the proof shows it
/// was pulled again before the answer was called final.
#[test]
fn fanout_ties_at_the_cutoff_are_resolved_by_pulling() {
    let dir = temp_dir("ties");
    let q = Rng(3).vec();
    write_shard(
        &dir,
        "atlas-core-internal-work-01",
        &[Chunk {
            id: 100,
            sens: "personal",
            vec: q.clone(),
        }],
    );
    write_shard(
        &dir,
        "atlas-core-internal-work-02",
        &[
            Chunk {
                id: 1,
                sens: "personal",
                vec: q.clone(),
            },
            Chunk {
                id: 2,
                sens: "personal",
                vec: Rng(9).vec(),
            },
        ],
    );
    let set = discover(
        &DirLister { dir: dir.clone() },
        &LogConnector::new(vec![]),
        &DiscoveryOptions::new(TierCeiling(Tier::Secret)),
    )
    .unwrap();
    let f = filters("personal");
    let got = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &q,
            shard_top_k: 1,
            global_top_k: 1,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .unwrap();
    // Hand-computed merge order: equal distance, equal tier, shard
    // name ascending — work-01's chunk 100 is the top-1.
    assert_eq!(got.hits.len(), 1);
    assert_eq!(got.hits[0].chunk_id, 100);
    let proof = &got.proofs[0];
    assert_eq!(proof.rounds, 2, "{proof:?}");
    let work02 = proof
        .shards
        .iter()
        .find(|s| s.shard == "atlas-core-internal-work-02")
        .unwrap();
    assert_eq!(work02.pulled, 2, "{proof:?}");
    assert!(work02.settled && !work02.exhausted, "{proof:?}");
}

/// #34352 streaming: the pages a streaming fan-out emits rebuild
/// the same vector pool the one-shot call returns, the final
/// proofs are all settled, and a cancel flag set before the call
/// (or mid-round) stops the fan-out with the cancellation error
/// and no new shard work.
#[test]
fn streaming_pages_match_one_shot_and_cancellation_stops_work() {
    let c = corpus("streaming", 53);
    let conn = LogConnector::new(vec![]);
    let set = Arc::new(c.discover(&conn, Tier::Internal).unwrap());
    let be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        Arc::clone(&set),
    );
    let f = filters("personal");
    let q = Rng(4).vec();
    let bq = BranchQuery {
        query_text: None,
        match_expr: None,
        query_vector: Some(q.clone()),
        pool: 10,
        shard_top_k: 2,
        global_top_k: 10,
        vector_backend: VectorBackend::Scan,
    };
    let one_shot = be.branch_pools(&bq, &f).unwrap();

    let events: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let pages: Mutex<Vec<(String, Vec<i64>)>> = Mutex::new(Vec::new());
    let cancel = AtomicBool::new(false);
    let sink = |ev: BranchStreamEvent| match ev {
        BranchStreamEvent::ShardPage { shard, hits, .. } => {
            events.lock().unwrap().push(format!("page:{shard}"));
            pages
                .lock()
                .unwrap()
                .push((shard, hits.iter().map(|h| h.chunk_id).collect()));
        }
        BranchStreamEvent::BranchDone { branch, .. } => {
            events.lock().unwrap().push(format!("done:{branch}"));
        }
    };
    let (pools, proofs) = be.branch_pools_streaming(&bq, &f, &cancel, &sink).unwrap();
    assert_eq!(pools.vector, one_shot.vector);
    assert!(!proofs.is_empty() && proofs.iter().all(|p| p.shards.iter().all(|s| s.settled)));
    let ev = events.lock().unwrap();
    assert!(ev.iter().any(|e| e.starts_with("page:")), "{ev:?}");
    assert!(ev.iter().any(|e| e == "done:vector"), "{ev:?}");
    // Every hit of the final pool arrived in some shard's page.
    let paged: std::collections::BTreeSet<i64> = pages
        .lock()
        .unwrap()
        .iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    for h in &pools.vector {
        assert!(
            paged.contains(&h.chunk_id),
            "hit {} never streamed",
            h.chunk_id
        );
    }

    // Cancel before the call: no page is emitted, the error is the
    // cancellation error.
    let events2: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let sink2 = |ev: BranchStreamEvent| {
        if let BranchStreamEvent::ShardPage { shard, .. } = ev {
            events2.lock().unwrap().push(shard);
        }
    };
    let err = be
        .branch_pools_streaming(&bq, &f, &AtomicBool::new(true), &sink2)
        .err()
        .unwrap();
    assert!(err.to_string().contains("cancelled"), "{err}");
    assert!(events2.lock().unwrap().is_empty());

    // Cancel mid-round: slow scans (300 ms) so the flag lands
    // while round 1 is in flight; the call must return the
    // cancellation error promptly, not after the scans finish.
    let mut slow = LogConnector::new(vec![]);
    slow.scan_delay = Duration::from_millis(300);
    let slow_set = Arc::new(c.discover(&slow, Tier::Internal).unwrap());
    let slow_be = ShardedBackend::new(
        Monolith {
            seen: Mutex::new(vec![]),
        },
        slow_set,
    );
    let flag = Arc::new(AtomicBool::new(false));
    let flag2 = Arc::clone(&flag);
    let started = std::time::Instant::now();
    let handle = std::thread::spawn(move || {
        let sink = |_ev: BranchStreamEvent| {};
        slow_be.branch_pools_streaming(&bq, &f, &flag2, &sink)
    });
    std::thread::sleep(Duration::from_millis(50));
    flag.store(true, Ordering::SeqCst);
    let err = handle.join().unwrap().err().unwrap();
    assert!(err.to_string().contains("cancelled"), "{err}");
    assert!(
        started.elapsed() < Duration::from_millis(290),
        "cancel must not wait out the in-flight round: {:?}",
        started.elapsed()
    );
}

/// #34352 fanout_scan_streaming smoke: pages arrive and the result
/// equals the one-shot fan-out.
#[test]
fn fanout_scan_streaming_matches_one_shot() {
    let c = corpus("stream-direct", 59);
    let set = c
        .discover(&LogConnector::new(vec![]), Tier::Internal)
        .unwrap();
    let f = filters("personal");
    let q = Rng(6).vec();
    let fq = FanoutQuery {
        qvec: &q,
        shard_top_k: 3,
        global_top_k: 8,
        filters: &f,
        topics: None,
        ceiling: TierCeiling(Tier::Internal),
    };
    let one_shot = fanout_scan(&set, &fq).unwrap();
    let pages = AtomicU32::new(0);
    let streamed = fanout_scan_streaming(&set, &fq, &AtomicBool::new(false), &mut |_page| {
        pages.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    assert_eq!(streamed.hits, one_shot.hits);
    assert!(pages.load(Ordering::SeqCst) > 0);
}

/// Counting raw embedder for the in-shard cache proof.
struct CountingEmbedder {
    calls: AtomicU32,
    raw: Vec<f32>,
}
impl RawQueryEmbedder for CountingEmbedder {
    fn embed_raw(&self, _text: &str) -> Result<Vec<f32>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.raw.clone())
    }
}

/// Shared-handle wrapper so the test can hand the embedder to
/// a [`CachingEmbedder`] and still read the counter (the
/// `CountingRef` pattern from `embed_cache`'s own tests).
struct CountingRef(Arc<CountingEmbedder>);

impl RawQueryEmbedder for CountingRef {
    fn embed_raw(&self, text: &str) -> Result<Vec<f32>> {
        self.0.embed_raw(text)
    }
}

/// #34352 tier (a) proof: an embedding computed once is served to
/// a SECOND, independent cache instance (fresh memory tier) from
/// the shard files themselves — the embedder runs exactly once —
/// and the row physically lives in a shard's
/// `query_embedding_cache` table. The corpus is opened
/// read-write (the owning-process shape): over the read-only
/// transports of the oracle/replica reads the tier degrades to
/// memory-only by design, as its contract states.
#[test]
fn in_shard_embedding_cache_skips_the_embedder_on_repeat() {
    let c = corpus("embedcache", 67);
    let set = Arc::new(c.discover(&RwConnector, Tier::Internal).unwrap());
    let raw: Vec<f32> = (0..DIM).map(|i| (i as f32) / 10.0).collect();
    let embedder = Arc::new(CountingEmbedder {
        calls: AtomicU32::new(0),
        raw: raw.clone(),
    });
    let mk = |set: &Arc<ShardSet>| {
        let cache = Arc::new(QueryEmbeddingCache::with_store(
            "snowflake-arctic-embed-m-v2.0",
            "test-rev",
            Some(Arc::new(ShardEmbeddingStore::new(Arc::clone(set)))),
            16,
        ));
        CachingEmbedder::new(CountingRef(Arc::clone(&embedder)), cache)
    };
    let first = mk(&set);
    let v1 = first.embed_query("hello   atlas", 0).unwrap();
    assert_eq!(embedder.calls.load(Ordering::SeqCst), 1);
    // The shared-tier write is asynchronous by design (§3.1:
    // puts queue to a background writer and never block the
    // caller), so wait — bounded — until the entry is visible in
    // the shard tier before testing the cold second instance.
    // (The same bounded wait `embed_cache`'s own shared-tier
    // test performs against its fake store.)
    let probe = ShardEmbeddingStore::new(Arc::clone(&set));
    let key = cache_key("snowflake-arctic-embed-m-v2.0", "test-rev", "hello atlas");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while SharedEmbeddingStore::get(&probe, &key).is_none() && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        SharedEmbeddingStore::get(&probe, &key).is_some(),
        "the asynchronous shard-tier write landed"
    );
    // A brand-new cache (cold memory) over the same shards: the
    // repeat query (same normalized text) is answered from the
    // shard tier, not the embedder.
    let second = mk(&set);
    let v2 = second.embed_query("hello atlas", 0).unwrap();
    assert_eq!(embedder.calls.load(Ordering::SeqCst), 1);
    assert_eq!(v1, v2);
    // The row physically lives in at least one shard file.
    let mut found = 0;
    for (name, _) in &c.all {
        let con = rusqlite::Connection::open(c.dir.join(format!("{name}.db"))).unwrap();
        let n: i64 = con
            .query_row("SELECT COUNT(*) FROM query_embedding_cache", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        found += n;
    }
    assert!(found >= 1, "embedding row must live in the shards");
}
