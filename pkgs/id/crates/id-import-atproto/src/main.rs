//! `id-import-atproto` — the CLI surface for the AT Protocol importer
//! (slice 2 of #13787).
//!
//! The binary does no network I/O, in keeping with the crate's injected
//! transport: the caller fetches the inputs (a repo CAR from the PDS's
//! `com.atproto.sync.getRepo`, and identity material) and hands them in
//! as files. Identity is established one of three ways, in decreasing
//! strength:
//!
//! - `--plc-log <file>`: a did:plc audit log (JSON), verified
//!   cryptographically by [`id_import_atproto::plc::verify_log`] — the
//!   directory is trusted only for availability;
//! - `--doc <file>`: a DID document (JSON, the did:web shape) — trust is
//!   whatever the caller's fetch had (DNS + TLS for did:web);
//! - `--did <did> --key <did:key> --pds <url>`: explicit key material,
//!   for callers that resolved the identity themselves.
//!
//! Commands:
//!
//! ```text
//! id-import-atproto apply --store <dir> --car <file.car> (--plc-log <f> | --doc <f> | --did <d> --key <k> --pds <u>)
//! id-import-atproto show  --store <dir> --did <did>
//! id-import-atproto follow --store <dir> --did <did> --format <jetstream|firehose> --frames <file> [--key <did:key>]
//! ```
//!
//! `follow` (slice 5) applies a captured live stream into the store:
//! a Jetstream frames file is newline-delimited JSON events, a
//! firehose frames file is concatenated `subscribeRepos` frames
//! (header + body DAG-CBOR pairs, the websocket message framing
//! removed). It prints the follow report — events applied, filtered
//! and skipped as repeat Jetstream deliveries, records put and deleted,
//! and the final `rev` / resume cursor — as JSON. The follow's
//! progress is checkpointed into the store after each applied event
//! and resumed by the next invocation, so a re-delivered older event
//! cannot undo a mutation an earlier invocation already applied.
//! With `--key` (the account's repo signing key, as a did:key), each
//! firehose commit for the followed DID is verified before it is
//! applied — its signature and every op against the signed MST (see
//! [`id_import_atproto::live_verify`]) — and the first commit that
//! fails stops the run. Jetstream carries no proof, so `--key` is
//! refused with `--format jetstream`.
//!
//! `apply` verifies the CAR against the identity's repo key, applies it
//! into the store (see [`id_import_atproto::apply`]), persists the new
//! provenance manifest, and prints the apply report as JSON. `show`
//! prints the stored manifest and records (values rendered as JSON) for
//! a DID. Exit codes: 0 success, 1 runtime error, 2 usage error — the
//! whole command line is declared and parsed strictly; anything
//! unaccounted for is a usage error.

use std::process::ExitCode;

use id_import_atproto::apply::{RecordStore, value_to_json};
use id_import_atproto::blobs::blob_references;
use id_import_atproto::did::{AtprotoKey, DidDocument};
use id_import_atproto::live::{LiveFollow, parse_firehose_frame, parse_jetstream_event};
use id_import_atproto::resolve::ResolvedIdentity;
use id_import_atproto::{FileRecordStore, plc};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("usage error: {message}\n\n{}", usage());
            ExitCode::from(2)
        }
        Err(Failure::Runtime(error)) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

enum Failure {
    Usage(String),
    Runtime(id_import_atproto::Error),
}

impl From<id_import_atproto::Error> for Failure {
    fn from(error: id_import_atproto::Error) -> Self {
        Self::Runtime(error)
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::Runtime(id_import_atproto::Error::from(error))
    }
}

fn usage() -> &'static str {
    "usage:\n  id-import-atproto apply --store <dir> --car <file.car> (--plc-log <file> | --doc <file> | --did <did> --key <did:key> --pds <url>)\n  id-import-atproto show --store <dir> --did <did>
  id-import-atproto follow --store <dir> --did <did> --format <jetstream|firehose> --frames <file> [--key <did:key>]"
}

/// Strict flag parser: every token must be a declared `--flag value`
/// pair; unknown flags, missing values, duplicates and stray positional
/// arguments are usage errors.
struct Flags {
    pairs: Vec<(String, String)>,
}

impl Flags {
    fn parse(tokens: &[String], declared: &[&str]) -> Result<Self, Failure> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let flag = tokens[i].as_str();
            let Some(name) = flag.strip_prefix("--") else {
                return Err(Failure::Usage(format!("unexpected argument {flag:?}")));
            };
            if !declared.contains(&name) {
                return Err(Failure::Usage(format!("unknown flag --{name}")));
            }
            if pairs.iter().any(|(n, _)| n == name) {
                return Err(Failure::Usage(format!("flag --{name} given twice")));
            }
            let Some(value) = tokens.get(i + 1) else {
                return Err(Failure::Usage(format!("flag --{name} has no value")));
            };
            pairs.push((name.to_string(), value.clone()));
            i += 2;
        }
        Ok(Self { pairs })
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn require(&self, name: &str) -> Result<&str, Failure> {
        self.get(name)
            .ok_or_else(|| Failure::Usage(format!("missing required flag --{name}")))
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Failure::Usage("no command given".to_string()));
    };
    match command.as_str() {
        "apply" => run_apply(rest),
        "show" => run_show(rest),
        "follow" => run_follow(rest),
        other => Err(Failure::Usage(format!("unknown command {other:?}"))),
    }
}

fn read_file(path: &str) -> Result<Vec<u8>, Failure> {
    std::fs::read(path).map_err(|e| {
        Failure::Runtime(id_import_atproto::Error::Store(format!(
            "cannot read {path}: {e}"
        )))
    })
}

fn identity_from_document(document: DidDocument) -> Result<ResolvedIdentity, Failure> {
    let repo_key = document.atproto_key()?;
    let pds_endpoint = document.pds_endpoint()?;
    Ok(ResolvedIdentity {
        did: document.id.clone(),
        document,
        repo_key,
        pds_endpoint,
    })
}

fn resolve_identity(flags: &Flags) -> Result<ResolvedIdentity, Failure> {
    match (flags.get("plc-log"), flags.get("doc"), flags.get("did")) {
        (Some(path), None, None) => {
            let body = read_file(path)?;
            let log_json: serde_json::Value = serde_json::from_slice(&body)?;
            let verified = plc::verify_log(&log_json)?;
            identity_from_document(verified.document)
        }
        (None, Some(path), _) => {
            let body = read_file(path)?;
            let doc_json: serde_json::Value = serde_json::from_slice(&body)?;
            let document = DidDocument::from_json(&doc_json)?;
            if let Some(did) = flags.get("did") {
                if did != document.id {
                    return Err(Failure::Runtime(id_import_atproto::Error::DidMismatch {
                        expected: did.to_string(),
                        found: document.id.clone(),
                    }));
                }
            }
            identity_from_document(document)
        }
        (None, None, Some(did)) => {
            let key_text = flags.require("key")?;
            let repo_key = AtprotoKey::parse_did_key(key_text)?;
            let pds_endpoint = flags.require("pds")?.to_string();
            Ok(ResolvedIdentity {
                did: did.to_string(),
                document: DidDocument {
                    id: did.to_string(),
                    also_known_as: Vec::new(),
                    verification_methods: Vec::new(),
                    services: Vec::new(),
                },
                repo_key,
                pds_endpoint,
            })
        }
        _ => Err(Failure::Usage(
            "give exactly one identity source: --plc-log, --doc, or --did with --key and --pds"
                .to_string(),
        )),
    }
}

fn run_apply(tokens: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        tokens,
        &["store", "car", "plc-log", "doc", "did", "key", "pds"],
    )?;
    let identity = resolve_identity(&flags)?;
    let car_bytes = read_file(flags.require("car")?)?;
    let mut store = FileRecordStore::open(flags.require("store")?)?;
    let outcome = store.apply_car(&identity, &car_bytes)?;
    let report = serde_json::json!({
        "did": outcome.manifest.did,
        "handle": outcome.manifest.handle,
        "rev": outcome.manifest.rev,
        "commit": outcome.manifest.commit_cid.to_string(),
        "records": outcome.manifest.records.len(),
        "put": outcome.report.put,
        "deleted": outcome.report.deleted,
        "unchanged": outcome.report.unchanged,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(id_import_atproto::Error::from)?
    );
    Ok(())
}

fn run_show(tokens: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(tokens, &["store", "did"])?;
    let store = FileRecordStore::open(flags.require("store")?)?;
    let did = flags.require("did")?;
    let manifest = store.load_manifest(did)?.ok_or_else(|| {
        Failure::Runtime(id_import_atproto::Error::Missing(format!(
            "no ingest applied for {did} in this store"
        )))
    })?;
    let records = store.list_records(did)?;
    let shown = serde_json::json!({
        "manifest": serde_json::to_value(&manifest).map_err(id_import_atproto::Error::from)?,
        "records": records.iter().map(|record| serde_json::json!({
            "collection": record.collection,
            "rkey": record.rkey,
            "cid": record.cid.to_string(),
            "value": value_to_json(&record.value),
            "blobs": blob_references(record).iter().map(|reference| serde_json::json!({
                "path": reference.path,
                "cid": reference.cid.to_string(),
                "mimeType": reference.mime_type,
                "size": reference.size,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&shown).map_err(id_import_atproto::Error::from)?
    );
    Ok(())
}

/// One unit of a live stream for the follow loop: a parsed event on
/// the light path, or a raw firehose frame to verify against a key.
enum FollowInput<'a> {
    Event(&'a id_import_atproto::LiveEvent),
    VerifiedFrame(&'a [u8], &'a AtprotoKey),
}

fn run_follow(tokens: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(tokens, &["store", "did", "format", "frames", "key"])?;
    let did = flags.require("did")?;
    let format = flags.require("format")?;
    let repo_key = flags
        .get("key")
        .map(AtprotoKey::parse_did_key)
        .transpose()?;
    if repo_key.is_some() && format != "firehose" {
        return Err(Failure::Usage(
            "--key verifies firehose commits; Jetstream events carry no signature".to_string(),
        ));
    }
    let frames = read_file(flags.require("frames")?)?;
    let mut store = FileRecordStore::open(flags.require("store")?)?;
    // Resume from the store's last full ingest and the progress
    // earlier follow invocations checkpointed: live events must
    // strictly follow whichever boundary is newer, so an older
    // delivery re-presented to a later invocation is recognised as a
    // duplicate or a regression instead of rolling the mirror back.
    let snapshot_rev = store.load_manifest(did)?.map(|manifest| manifest.rev);
    let progress = store.load_follow_progress(did)?;
    let mut follow = LiveFollow::resume(did, snapshot_rev, progress);
    let mut events = 0usize;
    let mut filtered = 0usize;
    let mut duplicates = 0usize;
    let mut put = 0usize;
    let mut deleted = 0usize;
    let mut apply = |store: &mut FileRecordStore, input: FollowInput<'_>| -> Result<(), Failure> {
        let report = match input {
            FollowInput::Event(event) => follow.apply_event(store, event)?,
            FollowInput::VerifiedFrame(frame, key) => {
                follow.apply_verified_frame(store, frame, key)?
            }
        };
        if !report.filtered {
            // Checkpoint after the event's mutations are in the
            // store: progress must never run ahead of applied data.
            // A failed save aborts the run, and the un-checkpointed
            // event is simply re-delivered and re-applied by the
            // next invocation (puts replace, deletes are idempotent).
            store.save_follow_progress(&follow.progress())?;
        }
        events += 1;
        if report.filtered {
            filtered += 1;
        }
        if report.duplicate {
            duplicates += 1;
        }
        put += report.put;
        deleted += report.deleted;
        Ok(())
    };
    match format {
        "jetstream" => {
            for line in frames.split(|b| *b == b'\n') {
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                if line.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                let event = parse_jetstream_event(line)?;
                apply(&mut store, FollowInput::Event(&event))?;
            }
        }
        "firehose" => {
            // Concatenated frames: each frame is two DAG-CBOR values
            // (header, body); parse_firehose_frame consumes the first
            // pair, so advance by the two values' encoded lengths.
            let mut offset = 0usize;
            while offset < frames.len() {
                let (_, header_len) = id_import_atproto::cbor::Value::decode(&frames[offset..])?;
                let (_, body_len) =
                    id_import_atproto::cbor::Value::decode(&frames[offset + header_len..])?;
                let frame = &frames[offset..offset + header_len + body_len];
                offset += header_len + body_len;
                if let Some(key) = &repo_key {
                    apply(&mut store, FollowInput::VerifiedFrame(frame, key))?;
                } else {
                    let event = parse_firehose_frame(frame)?;
                    apply(&mut store, FollowInput::Event(&event))?;
                }
            }
        }
        other => {
            return Err(Failure::Usage(format!(
                "unknown --format {other:?} (expected jetstream or firehose)"
            )));
        }
    }
    let report = serde_json::json!({
        "did": did,
        "format": format,
        "events": events,
        "filtered": filtered,
        "duplicates": duplicates,
        "put": put,
        "deleted": deleted,
        "verified": repo_key.is_some(),
        "lastRev": follow.last_rev,
        "resumeCursor": follow.resume_cursor(),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(id_import_atproto::Error::from)?
    );
    Ok(())
}
