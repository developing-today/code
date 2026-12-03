//! Embedded-replica transport tests (developing-today/code#11213,
//! slice 2; decision #12868). No live Turso and no secrets: the sync
//! engine is a fake connector that "bootstraps" by copying a fixture
//! shard to the replica path and counts every token read, replica
//! open and network call it is asked for.
//!
//! Oracles:
//! * the static [`LocalShardTransport`] over the same fixture shard:
//!   the replica transport must return the identical rows for the
//!   identical statements, for an internal and a public shard;
//! * the fake connector's operation counters: a secret-tier request
//!   must leave all of them at zero.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use atlas_core::filters::{Filters, turso_vector_scan_stmt};
use atlas_core::shards::{LocalShardTransport, Manifest, ShardTransport, Tier, TierCredentials};
use atlas_core::turso::{
    PipelineTransport, REPLICA_SECRET_TIER_REFUSED, ReplicaConnector, ReplicaHandle, ReplicaTarget,
    ReplicaTransport, qvec_json,
};
use atlas_core::types::{DEFAULT_VEC_TABLE, Row, Stmt, Value};
use atlas_core::{Error, Result};

// ----------------------------------------------------------- fixtures ---

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-replica-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A well-formed scan shard at `path` holding `chunks` (id, sensitivity,
/// vector).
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

fn filters(ceiling: &str) -> Filters {
    Filters::new(vec![], vec![], vec![], vec![], ceiling, None, None).expect("filters")
}

/// The statements a consumer sends a scan shard: the manifest read,
/// a parametrized chunk read, and the vector scan.
fn workload(ceiling: &str) -> Vec<Stmt> {
    vec![
        Stmt::new(
            "SELECT \"key\" AS k, value AS v FROM atlas_manifest ORDER BY k",
            vec![],
        ),
        Stmt::new(
            "SELECT id, message_id, text, sensitivity FROM chunks WHERE id >= ? ORDER BY id",
            vec![Value::Integer(2)],
        ),
        turso_vector_scan_stmt(
            DEFAULT_VEC_TABLE,
            &filters(ceiling),
            &qvec_json(&[1.0, 0.0, 0.0, 0.0]),
            10,
        ),
    ]
}

fn render(sets: &[Vec<Row>]) -> String {
    format!("{sets:?}")
}

// ------------------------------------------------------ fake connector ---

#[derive(Default)]
struct Ops {
    token_reads: AtomicUsize,
    opens: AtomicUsize,
    network_calls: AtomicUsize,
}

impl Ops {
    fn counts(&self) -> (usize, usize, usize) {
        (
            self.token_reads.load(Ordering::SeqCst),
            self.opens.load(Ordering::SeqCst),
            self.network_calls.load(Ordering::SeqCst),
        )
    }
}

/// "Remote" shards live in `remote_dir` as `<database>.db`. Opening
/// copies one to the replica path (the bootstrap, one network call);
/// a pull copies it again and reports whether the bytes changed.
struct FakeConnector {
    remote_dir: PathBuf,
    ops: Arc<Ops>,
    expected_token: String,
}

struct FakeReplica {
    remote: PathBuf,
    local: PathBuf,
    ops: Arc<Ops>,
    reader: Option<LocalShardTransport>,
}

impl FakeReplica {
    fn reader(&mut self) -> Result<&LocalShardTransport> {
        if self.reader.is_none() {
            self.reader = Some(LocalShardTransport::open(&self.local)?);
        }
        Ok(self.reader.as_ref().expect("reader"))
    }
}

impl ReplicaConnector for FakeConnector {
    type Replica = FakeReplica;

    fn open(&self, target: &ReplicaTarget, token: &str) -> Result<FakeReplica> {
        self.ops.opens.fetch_add(1, Ordering::SeqCst);
        if token != self.expected_token {
            return Err(Error::fatal("fake: wrong token"));
        }
        let remote = self.remote_dir.join(format!("{}.db", target.database));
        self.ops.network_calls.fetch_add(1, Ordering::SeqCst);
        std::fs::copy(&remote, &target.local_path)
            .map_err(|e| Error::backend(format!("fake bootstrap: {e}")))?;
        Ok(FakeReplica {
            remote,
            local: target.local_path.clone(),
            ops: self.ops.clone(),
            reader: None,
        })
    }
}

impl ReplicaHandle for FakeReplica {
    fn pull(&mut self) -> Result<bool> {
        self.ops.network_calls.fetch_add(1, Ordering::SeqCst);
        let before = std::fs::read(&self.local).map_err(|e| Error::backend(e.to_string()))?;
        let after = std::fs::read(&self.remote).map_err(|e| Error::backend(e.to_string()))?;
        if before == after {
            return Ok(false);
        }
        self.reader = None;
        std::fs::write(&self.local, after).map_err(|e| Error::backend(e.to_string()))?;
        Ok(true)
    }

    fn query(&mut self, stmt: &Stmt) -> Result<Vec<Row>> {
        Ok(self
            .reader()?
            .pipeline(std::slice::from_ref(stmt))?
            .into_iter()
            .next()
            .unwrap_or_default())
    }
}

struct Fixture {
    dir: PathBuf,
    connector: FakeConnector,
    ops: Arc<Ops>,
}

const INTERNAL: &str = "atlas-core-internal-misc-01";
const PUBLIC: &str = "atlas-core-public-misc-01";
const SECRET: &str = "atlas-core-secret-misc-01";

fn fixture(tag: &str) -> Fixture {
    let dir = temp_dir(tag);
    let remote_dir = dir.join("remote");
    std::fs::create_dir_all(&remote_dir).expect("remote dir");
    write_shard(
        &remote_dir.join(format!("{INTERNAL}.db")),
        INTERNAL,
        &[
            (1, "personal", [1.0, 0.0, 0.0, 0.0]),
            (2, "personal", [0.6, 0.8, 0.0, 0.0]),
            (3, "shareable", [0.0, 1.0, 0.0, 0.0]),
        ],
    );
    write_shard(
        &remote_dir.join(format!("{PUBLIC}.db")),
        PUBLIC,
        &[
            (10, "shareable", [0.0, 0.0, 1.0, 0.0]),
            (11, "shareable", [0.8, 0.0, 0.6, 0.0]),
        ],
    );
    write_shard(
        &remote_dir.join(format!("{SECRET}.db")),
        SECRET,
        &[(20, "secret-bearing", [1.0, 0.0, 0.0, 0.0])],
    );
    let ops = Arc::new(Ops::default());
    Fixture {
        connector: FakeConnector {
            remote_dir,
            ops: ops.clone(),
            expected_token: "ro-token".to_string(),
        },
        dir,
        ops,
    }
}

fn target(fx: &Fixture, tier: Tier, database: &str) -> ReplicaTarget {
    ReplicaTarget {
        tier,
        database: database.to_string(),
        remote_url: format!("libsql://{database}-dezren39.aws-us-east-1.turso.io"),
        local_path: fx.dir.join(format!("{database}.replica.db")),
    }
}

/// The token source a test hands the transport: counts reads.
fn token_source(ops: &Arc<Ops>) -> impl FnOnce(Tier) -> Result<String> + use<> {
    let ops = ops.clone();
    move |_tier| {
        ops.token_reads.fetch_add(1, Ordering::SeqCst);
        Ok("ro-token".to_string())
    }
}

// --------------------------------------------------------------- tests ---

#[test]
fn replica_reads_match_the_static_oracle_for_internal_and_public_shards() {
    let fx = fixture("oracle");
    for (tier, database, ceiling) in [
        (Tier::Internal, INTERNAL, "personal"),
        (Tier::Public, PUBLIC, "shareable"),
    ] {
        let replica = ReplicaTransport::open(
            &fx.connector,
            target(&fx, tier, database),
            token_source(&fx.ops),
        )
        .expect("open replica");
        let oracle =
            LocalShardTransport::open(&fx.connector.remote_dir.join(format!("{database}.db")))
                .expect("oracle");
        let stmts = workload(ceiling);
        let got = replica.pipeline(&stmts).expect("replica pipeline");
        let want = oracle.pipeline(&stmts).expect("oracle pipeline");
        assert_eq!(got.len(), stmts.len());
        assert!(
            !got[1].is_empty() && !got[2].is_empty(),
            "{database}: empty fixture read"
        );
        assert_eq!(render(&got), render(&want), "{database}: replica != oracle");

        // It serves the fan-out as a shard transport: the manifest reads.
        let shard: Arc<dyn ShardTransport> = Arc::new(replica);
        let manifest = Manifest::read(shard.as_ref()).expect("manifest");
        assert_eq!((manifest.shard.as_str(), manifest.tier), (database, tier));
    }
    // Two opens, two tokens, two bootstraps; reads are local.
    assert_eq!(fx.ops.counts(), (2, 2, 2));
    let _ = std::fs::remove_dir_all(&fx.dir);
}

#[test]
fn secret_tier_is_refused_before_token_open_or_network() {
    let fx = fixture("secret");
    let mut cases = vec![target(&fx, Tier::Secret, SECRET)];
    // Later fields that are also wrong must not mask the refusal.
    let mut sloppy = target(&fx, Tier::Secret, SECRET);
    sloppy.remote_url = "not-a-url".to_string();
    sloppy.local_path = PathBuf::from("relative.db");
    cases.push(sloppy);
    // A secret shard asked for under a lower tier is still secret.
    cases.push(target(&fx, Tier::Internal, SECRET));
    for t in cases {
        let err = ReplicaTransport::open(&fx.connector, t.clone(), token_source(&fx.ops))
            .err()
            .unwrap_or_else(|| panic!("{t:?} opened"));
        assert_eq!(err.to_string(), REPLICA_SECRET_TIER_REFUSED, "{t:?}");
    }
    assert_eq!(
        fx.ops.counts(),
        (0, 0, 0),
        "secret tier touched token, file or network"
    );
    assert!(!fx.dir.join(format!("{SECRET}.replica.db")).exists());

    // The credential source refuses it too, even holding a secret token.
    let creds = TierCredentials::new()
        .with(Tier::Secret, "secret-token")
        .with(Tier::Internal, "ro-token");
    assert_eq!(
        creds.replica_token(Tier::Secret).unwrap_err().to_string(),
        REPLICA_SECRET_TIER_REFUSED
    );
    assert_eq!(
        creds.replica_token(Tier::Internal).expect("internal"),
        "ro-token"
    );
    assert!(creds.replica_token(Tier::Public).is_err());
    let _ = std::fs::remove_dir_all(&fx.dir);
}

#[test]
fn mismatched_targets_are_refused_before_any_io() {
    let fx = fixture("mismatch");
    let mut wrong_tier = target(&fx, Tier::Public, INTERNAL);
    wrong_tier.remote_url = format!("libsql://{INTERNAL}-x.turso.io");
    let mut content_store = target(&fx, Tier::Internal, "atlas-core-internal-content");
    content_store.remote_url = "libsql://atlas-core-internal-content-x.turso.io".to_string();
    let mut wrong_url = target(&fx, Tier::Internal, INTERNAL);
    wrong_url.remote_url = format!("libsql://{PUBLIC}-x.turso.io");
    let mut monolith = target(&fx, Tier::Internal, "atlas");
    monolith.remote_url = "libsql://atlas-dezren39.aws-us-east-1.turso.io".to_string();
    let mut relative = target(&fx, Tier::Internal, INTERNAL);
    relative.local_path = PathBuf::from("replica.db");
    for t in [wrong_tier, content_store, wrong_url, monolith, relative] {
        let err = ReplicaTransport::open(&fx.connector, t.clone(), token_source(&fx.ops))
            .err()
            .unwrap_or_else(|| panic!("{t:?} opened"));
        assert_ne!(err.to_string(), REPLICA_SECRET_TIER_REFUSED, "{t:?}");
    }
    assert_eq!(fx.ops.counts(), (0, 0, 0));
    let _ = std::fs::remove_dir_all(&fx.dir);
}

#[test]
fn pull_brings_remote_rows_into_the_same_transport() {
    let fx = fixture("pull");
    let replica = ReplicaTransport::open(
        &fx.connector,
        target(&fx, Tier::Internal, INTERNAL),
        token_source(&fx.ops),
    )
    .expect("open");
    let count = Stmt::new("SELECT COUNT(*) AS n FROM chunks", vec![]);
    let read = |t: &dyn PipelineTransport| {
        t.pipeline(std::slice::from_ref(&count)).expect("count")[0][0].get_i64("n")
    };
    assert_eq!(read(&replica), Some(3));
    assert!(!replica.pull().expect("pull"), "nothing changed yet");

    // The remote shard gains a row; reads stay on the local copy until
    // the owner pulls.
    let remote = fx.connector.remote_dir.join(format!("{INTERNAL}.db"));
    rusqlite::Connection::open(&remote)
        .expect("remote")
        .execute(
            "INSERT INTO chunks VALUES (4, 'm4', 0, 'text 4', 'h4', 'personal')",
            [],
        )
        .expect("insert");
    assert_eq!(read(&replica), Some(3));
    assert!(replica.pull().expect("pull"));
    assert_eq!(read(&replica), Some(4));
    // One token, one open; bootstrap plus two pulls.
    assert_eq!(fx.ops.counts(), (1, 1, 3));
    let _ = std::fs::remove_dir_all(&fx.dir);
}
