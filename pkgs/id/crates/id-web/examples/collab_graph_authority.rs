//! Private Fleet oracle for #32507. Optional --serve binds loopback only. The local
//! test harness may drive these two deterministic editor identities over
//! JSON lines. Browser proposals go through the real signed document log,
//! live subscription and locked editor. Replay reopens the database from disk.

use std::io::{self, BufRead as _, Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use id_core::hex::hex_encode;
use id_store::collab_graph::{
    Batch, Descriptor, DocumentLog, Session, SignedBatch, Snapshot, Through,
};
use id_web::graph::catchup::{EndReason, Resume, Start};
use id_web::graph::directory::{Access as Membership, Carrier, Directory, Lookup, SignedHint};
use id_web::graph::{Access, GraphDocument, GraphHost, Reader, Update};
use p2panda_core::{Hash, SigningKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::timeout;

#[path = "collab_graph_authority/serve.rs"]
mod serve;

const MAX_EDITS: u64 = 64;
const MAX_REQUEST: u64 = 256 * 1024;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn graph(label: &[u8]) -> String {
    format!("content/raw-blake3-256.{}", Hash::digest(label).to_hex())
}

struct Policy {
    editor: PathBuf,
    descriptor: Descriptor,
    initial: Value,
    session: Session,
    members: [[u8; 32]; 2],
    authority: String,
}

impl Policy {
    fn member(&self, sender: usize) -> Result<[u8; 32]> {
        self.members.get(sender).copied().context("unknown editor")
    }

    fn apply(
        &self,
        d: &Descriptor,
        pm: &Value,
        version: u64,
        frame: Option<&[u8]>,
    ) -> Result<Value> {
        ensure!(d == &self.descriptor, "unrecognized editor");
        let mut child = Command::new("bun")
            .arg("run")
            .arg(&self.editor)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let request = json!({"mode":d.mode, "pm":pm, "version":version, "frame":frame});
        serde_json::to_writer(child.stdin.take().context("editor stdin")?, &request)?;
        let output = child.wait_with_output()?;
        ensure!(output.status.success(), "editor rejected frame");
        let result: Value = serde_json::from_slice(&output.stdout)?;
        result.get("pm").cloned().context("missing editor result")
    }
}

impl GraphHost for Policy {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        if d != &self.descriptor {
            return false;
        }
        match access {
            Access::Create(pm) => pm == &self.initial,
            Access::Open(s, first, current) => {
                s == &self.session && first.head == d.origin && first == current
            }
            Access::Read(s, viewer) => s == &self.session && self.members.contains(viewer),
            Access::Write(s, b) | Access::Replay(s, b) => {
                s == &self.session
                    && b.doc == s.doc
                    && b.session == s.session
                    && b.host == s.host
                    && b.classification == d.classification
                    && b.sequence < MAX_EDITS
                    && b.authority == self.authority
                    && self.members.iter().any(|id| hex_encode(id) == b.author)
            }
            Access::Checkpoint { .. } => false,
        }
    }

    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.apply(d, pm, 0, None)
    }

    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.apply(d, pm, version, Some(frame))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Saved {
    descriptor: Descriptor,
    snapshot: Snapshot,
    new_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Initial {
    action: String,
    saved: Saved,
    opening: Value,
    pm: Value,
    authority: String,
    peer: Option<bool>,
    origin: Option<String>,
    distinct: Option<serve::distinct::Keys>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    snapshot: Snapshot,
    through: Option<Through>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Connect {
        sender: usize,
        #[serde(default)]
        stale: bool,
    },
    Sign {
        sender: usize,
        frame: Vec<u8>,
    },
    Accept {
        sender: usize,
        frame: Vec<u8>,
        header: Vec<u8>,
    },
    Join {
        sender: usize,
        resume: Box<Cursor>,
        peer: bool,
    },
    Verify {
        sender: usize,
        batch: Box<Batch>,
        frame: Vec<u8>,
        header: Vec<u8>,
    },
    Restart,
}

#[derive(Serialize)]
struct Joined<'a> {
    head: &'a str,
    start: &'a Start,
    updates: Vec<Update>,
}

fn request<T: serde::de::DeserializeOwned>(input: &mut impl io::BufRead) -> Result<Option<T>> {
    let mut line = Vec::new();
    if input.take(MAX_REQUEST).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    ensure!(
        line.last() == Some(&b'\n'),
        "incomplete or oversized fixture request"
    );
    Ok(Some(serde_json::from_slice(&line)?))
}

fn reply(value: &impl Serialize) -> Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}

fn open(log: &Arc<DocumentLog>, policy: &Arc<Policy>) -> Result<GraphDocument> {
    let host: Arc<dyn GraphHost> = policy.clone();
    GraphDocument::open(
        Arc::clone(log),
        host,
        policy.session.clone(),
        &policy.descriptor.origin,
        "private",
    )
}

// Check both the supplied proof and its exact position in the committed,
// independently verified author and session chains. Sender is the reader.
fn verify(
    log: &DocumentLog,
    policy: &Policy,
    sender: usize,
    batch: &Batch,
    signed: &SignedBatch,
) -> Result<bool> {
    let session = &policy.session;
    let viewer = policy.member(sender)?;
    if !policy.authorize(&policy.descriptor, Access::Read(session, &viewer))
        || !policy.authorize(&policy.descriptor, Access::Replay(session, batch))
        || !signed
            .decode()
            .is_ok_and(|(decoded, _, _)| &decoded == batch)
    {
        return Ok(false);
    }
    let rows = log.batches(session, "private")?;
    Ok(rows
        .get(usize::try_from(batch.sequence)?)
        .is_some_and(|(record, bytes)| record == batch && bytes == signed))
}

#[tokio::main(flavor = "multi_thread", worker_threads = 3)]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let socket_mode = args.len() == 1 && args[0] == "--serve";
    let relay = args.len() == 1 && args[0] == "--relay-proof";
    ensure!(
        args.is_empty() || socket_mode || relay,
        "usage: collab_graph_authority [--serve | --relay-proof]"
    );
    let mut input = io::stdin().lock();
    let Initial {
        action,
        saved,
        mut opening,
        pm,
        authority,
        peer,
        origin,
        distinct,
    } = request(&mut input)?.context("missing init")?;
    ensure!(
        relay == distinct.is_some(),
        "separate fixture identities required"
    );
    ensure!(
        action == "init" && authority == graph(b"fixture access"),
        "wrong fixture"
    );
    let editor = PathBuf::from(std::env::var_os("ID_GRAPH_EDITOR").context("ID_GRAPH_EDITOR")?);
    ensure!(
        editor.is_absolute()
            && std::fs::read(&editor)?.as_slice()
                == include_bytes!("../../../web/src/test-fixtures/fold-graph-editor.ts"),
        "expected the pinned Bun editor"
    );
    let descriptor = Descriptor::new(
        &Hash::digest(b"origin").to_hex(),
        "namespace",
        &graph(b"namespace"),
        "rich",
        &graph(b"editor"),
        "private",
    )?;
    ensure!(descriptor == saved.descriptor, "wrong document descriptor");
    let members = if let Some(keys) = &distinct {
        keys.members(&opening)?
    } else {
        opening["host"] = json!(hex_encode(key(91).verifying_key().as_bytes()));
        [key(92), key(93)].map(|k| *k.verifying_key().as_bytes())
    };
    let mut scoped = opening.clone();
    scoped["doc"] = json!(descriptor.id()?);
    let session: Session = serde_json::from_value(scoped)?;
    ensure!(session.initial_head == descriptor.origin && session.initial_version == 0);
    let policy = Arc::new(Policy {
        editor,
        descriptor,
        initial: pm,
        session,
        members,
        authority,
    });
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("document.redb");
    let log = Arc::new(DocumentLog::open(&path)?);
    let created = GraphDocument::create(
        Arc::clone(&log),
        policy.clone(),
        policy.descriptor.clone(),
        &policy.initial,
    )?;
    ensure!(
        created == saved.snapshot
            && created.snapshot == format!("content/raw-blake3-256.{}", saved.new_version),
        "browser and host disagree on the opening checkpoint"
    );
    let doc = open(&log, &policy)?;
    let authors = members.map(|id| hex_encode(&id));
    reply(&json!({"opening":opening, "authors":authors}))?;
    if let Some(keys) = distinct {
        ensure!(peer == Some(true), "peer transport required");
        return serve::distinct::run(
            input,
            dir.path(),
            policy,
            doc,
            log,
            origin.context("origin")?,
            keys,
        )
        .await;
    }
    if socket_mode {
        return serve::run(
            input,
            dir.path(),
            policy,
            doc,
            log,
            origin.context("origin")?,
            peer.context("transport")?,
        )
        .await;
    }
    ensure!(peer.is_none() && origin.is_none(), "unexpected transport");
    let signers = [key(92), key(93)];
    let host = ed25519_dalek::SigningKey::from_bytes(&[91; 32]);
    let pin = host.verifying_key().to_bytes();
    let mut directory = Directory::default();
    let mut serial = 0_u64;
    let mut last = policy.session.initial_head.clone();
    let mut readers: [Option<Reader<'_>>; 2] = [None, None];
    let deadline = Duration::from_secs(2);
    while let Some(command) = request::<Request>(&mut input)? {
        match command {
            Request::Connect { .. } => bail!("--serve required"),
            Request::Join {
                sender,
                resume,
                peer,
            } => {
                let viewer = policy.member(sender)?;
                // Publish from the commit stream. Observe independently from
                // the authorized document view and recheck under its lock.
                serial += 1;
                let session = &policy.session;
                let hint = SignedHint::issue(
                    &host,
                    session,
                    &last,
                    &graph(b"roster"),
                    serial,
                    100,
                    1_000,
                )?;
                directory.ingest(&session.doc, pin, &hint.wire()?, 110)?;
                let view = doc.subscribe(viewer)?.0;
                let observed = view
                    .through
                    .as_ref()
                    .map_or(session.initial_head.as_str(), |tip| tip.operation.as_str());
                let carrier = if peer {
                    Carrier::Iroh
                } else {
                    Carrier::WebSocket
                };
                let Lookup::Found(target) = directory.lookup(
                    &session.doc,
                    pin,
                    Some((&session.session, observed)),
                    110,
                    Membership::Member,
                    carrier,
                ) else {
                    bail!("verified session not found");
                };
                let mut cursor = doc.catch_up_routed(
                    viewer,
                    Some(Resume {
                        snapshot: &resume.snapshot,
                        through: resume.through.as_ref(),
                    }),
                    &target,
                )?;
                let mut updates = Vec::new();
                while let Some(page) = cursor.next_page()? {
                    ensure!(
                        page.end <= MAX_EDITS
                            && page.start == cursor.start().start + u64::try_from(updates.len())?,
                        "unexpected range"
                    );
                    updates.extend(page.batches);
                }
                ensure!(cursor.start().end == cursor.start().start + u64::try_from(updates.len())?);
                reply(&Joined {
                    head: &target.head,
                    start: cursor.start(),
                    updates,
                })?;
                readers[sender] = Some(cursor.into_live()?);
            }
            Request::Sign { sender, frame } => {
                let signer = signers.get(sender).context("unknown signer")?;
                ensure!(readers[sender].is_some(), "signer has not joined");
                let signed = log.sign(&policy.session, signer, &policy.authority, &frame)?;
                reply(&json!({"header":signed.header}))?;
            }
            Request::Accept {
                sender,
                frame,
                header,
            } => {
                let author = hex_encode(&policy.member(sender)?);
                let signed = SignedBatch { frame, header };
                let (batch, _, _) = signed.decode()?;
                ensure!(
                    batch.author == author && readers[sender].is_some(),
                    "sender mismatch"
                );
                let before = doc.subscribe(members[sender])?.0.through;
                ensure!(doc.accept(&signed)? == batch, "wrong accepted operation");
                let update = Update { batch, signed };
                if before.is_none_or(|tip| tip.sequence < update.batch.sequence) {
                    last.clone_from(&update.batch.operation);
                    for reader in readers.iter_mut().flatten() {
                        let sent = timeout(deadline, reader.recv()).await??;
                        ensure!(
                            sent.batch == update.batch && sent.signed == update.signed,
                            "live subscriber divergence"
                        );
                    }
                }
                reply(&update)?;
            }
            Request::Verify {
                sender,
                batch,
                frame,
                header,
            } => {
                let signed = SignedBatch { frame, header };
                let valid = verify(&log, &policy, sender, &batch, &signed)?;
                reply(&json!({"valid":valid}))?;
            }
            Request::Restart => {
                let before = doc.subscribe(members[0])?.0;
                doc.end_session(EndReason::HostLost)?;
                for reader in readers.iter_mut().flatten() {
                    ensure!(
                        timeout(deadline, reader.recv()).await?.is_err(),
                        "live after host loss"
                    );
                }
                drop(readers);
                drop(doc);
                drop(log);
                let recovered = Arc::new(DocumentLog::open_existing(&path)?);
                let restored = open(&recovered, &policy)?;
                let view = restored.subscribe(members[1])?.0;
                ensure!(
                    before.pm == view.pm
                        && before.through == view.through
                        && before.version == view.version,
                    "durable replay diverged"
                );
                return reply(
                    &json!({"pm":view.pm, "version":view.version, "through":view.through}),
                );
            }
        }
    }
    bail!("missing host-loss replay")
}
