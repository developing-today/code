// atlas-replica-stage1 — read-only one-shard bootstrap/pull measurement.
//
// Exact CLI:
//   atlas-replica-stage1 --tier public|internal --database DB --remote-url URL
//     --token-file PATH --local-path ABSOLUTE_PATH [--resume] [--pull]
//
// All arguments are parsed strictly before token reads, local file writes,
// or network access. The tool never calls push(). Secret-tier replicas are
// refused before the token file is opened. A synced database is only opened
// through the Turso sync SDK; do not inspect its file with SQLite or tursodb.

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use serde_json::json;
use turso::sync::Builder as ReplicaBuilder;

use atlas_replica_stage1::{ReplicaOptions, Tier, validate_replica_options};

#[derive(Debug, Parser)]
#[command(name = "atlas-replica-stage1", version, about)]
struct Args {
    /// Physical sensitivity tier. `secret` is parsed only to fail closed.
    #[arg(long, value_enum)]
    tier: Tier,

    /// Turso scan-shard database name (not a content store or monolith).
    #[arg(long)]
    database: String,

    /// Matching `turso://` or `https://` database URL.
    #[arg(long)]
    remote_url: String,

    /// File containing a Turso read-only token, mode 0600.
    #[arg(long)]
    token_file: PathBuf,

    /// New absolute local replica path, or an existing sync-owned file with --resume.
    #[arg(long)]
    local_path: PathBuf,

    /// Resume a replica previously created by this sync SDK.
    #[arg(long, default_value_t = false)]
    resume: bool,

    /// Issue one explicit incremental pull after opening/bootstrap.
    #[arg(long, default_value_t = false)]
    pull: bool,
}

fn main() -> ExitCode {
    // Clap rejects unknown, missing and stray arguments before this program
    // reads a token, writes a file or opens a network connection.
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => {
            let code = error.exit_code() as u8;
            error.print();
            return ExitCode::from(code);
        }
    };

    let options = ReplicaOptions {
        tier: args.tier,
        database: args.database.clone(),
        remote_url: args.remote_url.clone(),
        token_file: args.token_file.clone(),
        local_path: args.local_path.clone(),
        resume: args.resume,
    };
    if let Err(error) = validate_replica_options(&options) {
        eprintln!("atlas-replica-stage1: {error}");
        return ExitCode::from(2);
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("atlas-replica-stage1: failed to start runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("atlas-replica-stage1: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let token_meta = fs::metadata(&args.token_file)?;
    if !token_meta.is_file() || token_meta.mode() & 0o077 != 0 {
        return Err("token file must be a regular file with mode 0600".into());
    }
    let mut token = String::new();
    fs::File::open(&args.token_file)?.read_to_string(&mut token)?;
    let token = token.trim();
    if token.is_empty() {
        return Err("read-only token file is empty".into());
    }

    prepare_replica_file(&args.local_path, args.resume)?;
    let started = Instant::now();
    let database = ReplicaBuilder::new_remote(&args.local_path.to_string_lossy())
        .with_remote_url(&args.remote_url)
        .with_auth_token(token.to_string())
        .with_client_name("atlas-replica-stage1")
        .build()
        .await?;
    let bootstrap = database.stats().await?;
    let pull_changed = if args.pull {
        database.pull().await?
    } else {
        false
    };
    let stats = database.stats().await?;
    let connection = database.connect().await?;
    let chunk_rows = count_rows(&connection, "SELECT COUNT(*) FROM chunks").await?;
    let manifest_rows = count_rows(&connection, "SELECT COUNT(*) FROM atlas_manifest").await?;
    let local_file_bytes = fs::metadata(&args.local_path)?.len();

    println!(
        "{}",
        json!({
            "database": args.database,
            "tier": args.tier.name(),
            "bootstrap_network_received_bytes": bootstrap.network_received_bytes,
            "bootstrap_network_sent_bytes": bootstrap.network_sent_bytes,
            "post_pull_network_received_bytes": stats.network_received_bytes,
            "post_pull_network_sent_bytes": stats.network_sent_bytes,
            "incremental_pull_requested": args.pull,
            "incremental_pull_changed": pull_changed,
            "main_wal_size_bytes": stats.main_wal_size,
            "local_file_bytes": local_file_bytes,
            "manifest_rows": manifest_rows,
            "chunk_rows": chunk_rows,
            "elapsed_ms": started.elapsed().as_millis(),
        })
    );
    Ok(())
}

async fn count_rows(
    connection: &turso::Connection,
    sql: &str,
) -> Result<i64, Box<dyn std::error::Error>> {
    let mut statement = connection.prepare(sql).await?;
    let mut rows = statement.query(()).await?;
    match rows.next().await? {
        Some(row) => Ok(row.get(0)?),
        None => Ok(0),
    }
}

fn prepare_replica_file(path: &Path, resume: bool) -> Result<(), Box<dyn std::error::Error>> {
    let parent = path
        .parent()
        .ok_or("local replica path must have a parent directory")?;
    if !parent.is_dir() {
        return Err("local replica parent directory must already exist".into());
    }
    if resume {
        let metadata = fs::metadata(path)?;
        if !metadata.is_file() || metadata.mode() & 0o077 != 0 {
            return Err("resume file must be regular and mode 0600".into());
        }
        return Ok(());
    }
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    drop(file);
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}
