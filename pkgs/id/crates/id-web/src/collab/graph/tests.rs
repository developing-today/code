use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use anyhow::Context as _;
use p2panda_core::{Hash, SigningKey};
use serde_json::json;

use super::*;

fn hex(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn graph(seed: u8) -> String {
    format!("content/raw-blake3-256.{}", hex(seed))
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn author(seed: u8) -> String {
    key(seed)
        .verifying_key()
        .as_bytes()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect()
}

const VIEWER: [u8; 32] = [1; 32];

fn initial(mode: &str) -> Value {
    let mut block = json!({"type":"paragraph","content":[{"type":"text","text":"hello"}]});
    if mode == "raw" {
        block["type"] = json!("code_block");
        block["attrs"] = json!({"language":"txt"});
    }
    json!({"type":"doc","content":[block]})
}

fn insert(version: u64, at: u64, text: &str) -> Result<Vec<u8>> {
    let step = json!({
        "stepType":"replace","from":at,"to":at,
        "slice":{"content":[{"type":"text","text":text}]}
    });
    Ok(rmp_serde::to_vec_named(&(
        1_u8,
        version,
        vec![step],
        7_u64,
    ))?)
}

struct Policy {
    cli: Option<PathBuf>,
    creation: Option<Value>,
    live: AtomicBool,
    historical: AtomicBool,
    expire_during_fold: AtomicBool,
    bad_fold: AtomicBool,
    folds: AtomicUsize,
}

impl Policy {
    fn new(cli: Option<PathBuf>) -> Self {
        Self {
            cli,
            creation: None,
            live: AtomicBool::new(true),
            historical: AtomicBool::new(true),
            expire_during_fold: AtomicBool::new(false),
            bad_fold: AtomicBool::new(false),
            folds: AtomicUsize::new(0),
        }
    }

    // Synthetic fixtures only. Fleet supplies the checked-in, locked TS editor.
    fn editor(
        &self,
        descriptor: &Descriptor,
        pm: &Value,
        version: u64,
        frame: Option<&[u8]>,
    ) -> Result<Value> {
        ensure!(descriptor.editor.build == graph(3));
        if let Some(path) = &self.cli {
            let mut child = Command::new("bun")
                .arg("run")
                .arg(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let request = json!({"mode":descriptor.mode,"pm":pm,"version":version,"frame":frame});
            child
                .stdin
                .take()
                .context("stdin")?
                .write_all(&serde_json::to_vec(&request)?)?;
            let output = child.wait_with_output()?;
            ensure!(output.status.success(), "editor refused graph input");
            let response: Value = serde_json::from_slice(&output.stdout)?;
            return Ok(response["pm"].clone());
        }
        // Small insertion-only oracle for the fixed #32708 vectors on a
        // Rust-only runner. No fallback to it when the pinned editor runs.
        let mut draft = pm.clone();
        if let Some(bytes) = frame {
            let (tag, base, steps, _): (u8, u64, Vec<Value>, u64) = rmp_serde::from_slice(bytes)?;
            ensure!(tag == 1 && base == version);
            for step in steps {
                ensure!(step["stepType"] == "replace" && step["from"] == step["to"]);
                let at = usize::try_from(step["from"].as_u64().context("from")?)?;
                let insert = step["slice"]["content"][0]["text"]
                    .as_str()
                    .context("text")?;
                let text = &mut draft["content"][0]["content"][0]["text"];
                let mut units: Vec<_> = text.as_str().context("text")?.encode_utf16().collect();
                ensure!(at > 0 && at <= units.len() + 1);
                units.splice(at - 1..at - 1, insert.encode_utf16());
                *text = json!(String::from_utf16(&units)?);
            }
        }
        Ok(draft)
    }
}

impl GraphHost for Policy {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        if !self.live.load(SeqCst) || d.origin != hex(1) || d.owner.id != graph(2) {
            return false;
        }
        match access {
            Access::Create(pm) => self
                .creation
                .as_ref()
                .map_or_else(|| *pm == initial(&d.mode), |expected| expected == pm),
            Access::Open(session, first, _) => session.host == hex(4) && first.head == d.origin,
            Access::Read(_, viewer) => *viewer == VIEWER,
            Access::Write(_, b) => {
                b.authority == graph(5) && (b.author == author(10) || b.author == author(11))
            }
            Access::Replay(_, b) => self.historical.load(SeqCst) && b.authority == graph(5),
            Access::Checkpoint { head, .. } => head == hex(6) || head == hex(7),
        }
    }

    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.editor(d, pm, 0, None)
    }

    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.folds.fetch_add(1, SeqCst);
        if self.expire_during_fold.load(SeqCst) {
            self.live.store(false, SeqCst);
        }
        if self.bad_fold.load(SeqCst) {
            return Ok(pm.clone());
        }
        self.editor(d, pm, version, Some(frame))
    }
}

struct Fixture {
    document: GraphDocument,
    log: Arc<DocumentLog>,
    policy: Arc<Policy>,
    session: Session,
    dir: tempfile::TempDir,
}

impl Fixture {
    fn create(mode: &str, cli: Option<PathBuf>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let log = Arc::new(DocumentLog::open(dir.path().join("graph.redb"))?);
        let policy = Arc::new(Policy::new(cli));
        let d = Descriptor::new(&hex(1), "namespace", &graph(2), mode, &graph(3), "private")?;
        let session = Session {
            doc: d.id()?,
            session: "fixture".to_owned(),
            host: hex(4),
            initial_head: d.origin.clone(),
            initial_version: 0,
        };
        let origin =
            GraphDocument::create(Arc::clone(&log), policy.clone(), d.clone(), &initial(mode))?;
        assert_eq!(origin.head, session.initial_head);
        assert_eq!(origin.doc, session.doc);
        assert_eq!(log.descriptor(&session.doc, "private")?, d);
        assert!(log.descriptor(&session.doc, "public").is_err());
        let document = GraphDocument::open(
            Arc::clone(&log),
            policy.clone(),
            session.clone(),
            &origin.head,
            "private",
        )?;
        Ok(Self {
            document,
            log,
            policy,
            session,
            dir,
        })
    }

    fn sign(&self, signer: u8, bytes: &[u8]) -> Result<SignedBatch> {
        self.log.sign(&self.session, &key(signer), &graph(5), bytes)
    }

    fn view(&self) -> Result<View> {
        Ok(self.document.subscribe(VIEWER)?.0)
    }
}

fn vectors(cli: Option<&PathBuf>) -> Result<()> {
    let corpus: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/src/test-fixtures/collab-graph-v1.json"
    )))?;
    let cases = corpus["cases"].as_array().context("cases")?;
    assert_eq!(cases.len(), 3);
    for case in cases {
        let mode = case["mode"].as_str().context("mode")?;
        let f = Fixture::create(mode, cli.cloned())?;
        let frame = case["frameHex"].as_str().context("frame")?;
        let bytes = (0..frame.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&frame[at..at + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        let signed = f.sign(10, &bytes)?;
        let result = f.document.accept(&signed);
        let expected = &case["expected"];
        let view = f.view()?;
        let history = f.log.batches(&f.session, "private")?;
        assert_eq!(json!(history.len()), expected["operations"]);
        assert_eq!(json!(view.version), expected["version"]);
        let saved_bytes = snapshot_bytes(&view.pm)?;
        assert_eq!(
            saved_bytes,
            expected["pmJson"].as_str().context("pm")?.as_bytes()
        );
        if let Some(index) = expected["refusedAt"].as_u64() {
            let refusal = result.err().context("must reject invalid step")?;
            assert!(
                refusal
                    .to_string()
                    .contains(&format!("Invalid step {index}"))
            );
            assert_eq!(f.policy.folds.load(SeqCst), 0);
            continue;
        }
        let accepted = result?;
        assert_eq!(history[0].0, accepted);
        assert_eq!(history[0].1.frame, bytes);
        assert_eq!(accepted.author, author(10));
        assert_eq!(accepted.sequence, 0);
        assert_eq!(accepted.steps, 2);
        let expected_hash = format!(
            "content/raw-blake3-256.{}",
            Hash::digest(&saved_bytes).to_hex()
        );
        assert!(f.document.checkpoint(&hex(1), &hex(6), &graph(0)).is_err());
        assert!(f.log.snapshot(&f.session.doc, &hex(6), "private").is_err());
        let save = || f.document.checkpoint(&hex(1), &hex(6), &expected_hash);
        let snapshot = save()?;
        assert_eq!(save()?, snapshot);
        assert_eq!(snapshot.snapshot, expected_hash);
        assert_eq!(snapshot.through, Some(accepted.through()));
        assert_eq!(
            f.log.snapshot(&f.session.doc, &hex(6), "private")?.1,
            saved_bytes
        );
        let second = f.sign(11, &insert(2, 8, "💡")?)?;
        let next = f.document.accept(&second)?;
        assert_eq!(next.author, author(11));
        assert_eq!(next.sequence, 1);
        let view = f.view()?;
        assert_eq!(view.version, 3);
        assert_eq!(view.pm["content"][0]["content"][0]["text"], "hello!?💡");
        assert!(
            f.document
                .checkpoint(&hex(1), &hex(7), &snapshot_id(&view.pm)?)
                .is_err()
        );

        // Reopen the database itself with an unsaved operation after the save.
        let Fixture {
            document,
            log,
            policy,
            session,
            dir,
        } = f;
        drop(document);
        drop(log);
        let log = Arc::new(DocumentLog::open(dir.path().join("graph.redb"))?);
        let restore = || {
            GraphDocument::open(
                Arc::clone(&log),
                policy.clone(),
                session.clone(),
                &hex(6),
                "private",
            )
        };
        policy.historical.store(false, SeqCst);
        assert!(restore().is_err());
        policy.historical.store(true, SeqCst);
        let restored = restore()?;
        let current = restored.subscribe(VIEWER)?.0;
        assert_eq!(snapshot_bytes(&current.pm)?, snapshot_bytes(&view.pm)?);
        assert_eq!(current.checkpoint, snapshot);
        assert_eq!(current.through, Some(next.through()));
        let last = restored.checkpoint(&hex(6), &hex(7), &snapshot_id(&view.pm)?)?;
        assert_eq!(last.through, current.through);
    }
    Ok(())
}

#[test]
fn accepted_frames_and_restarts_match_editor_vectors() -> Result<()> {
    vectors(None)
}

#[test]
#[ignore = "Fleet requires ID_PM_FOLD_CLI and the locked web editor dependencies"]
fn pinned_editor_folds_graph_frames() -> Result<()> {
    let path = PathBuf::from(std::env::var_os("ID_PM_FOLD_CLI").context("ID_PM_FOLD_CLI")?);
    ensure!(path.is_absolute());
    vectors(Some(&path))
}

#[test]
fn invalid_author_tamper_or_retirement_cannot_commit_a_frame() -> Result<()> {
    let f = Fixture::create("plain", None)?;
    let bytes = insert(0, 6, "!")?;
    let signed = f.sign(10, &bytes)?;
    let mut damaged = signed.clone();
    damaged.frame = insert(0, 6, "?")?;
    assert!(f.document.accept(&damaged).is_err());
    let mut damaged = signed.clone();
    damaged.header[0] ^= 1;
    assert!(f.document.accept(&damaged).is_err());
    // Same visible client ID and PM change, different signing identity.
    assert!(f.document.accept(&f.sign(12, &bytes)?).is_err());
    let denied = f.log.sign(&f.session, &key(10), &graph(15), &bytes)?;
    assert!(f.document.accept(&denied).is_err());
    assert_eq!(f.policy.folds.load(SeqCst), 0);
    f.policy.bad_fold.store(true, SeqCst);
    assert!(f.document.accept(&signed).is_err());
    f.policy.bad_fold.store(false, SeqCst);
    f.policy.expire_during_fold.store(true, SeqCst);
    assert!(f.document.accept(&signed).is_err());
    assert!(f.view().is_err());
    assert!(f.log.batches(&f.session, "private")?.is_empty());
    f.policy.live.store(true, SeqCst);
    let state = f.view()?;
    assert_eq!(state.version, 0);
    assert_eq!(state.pm, initial("plain"));
    Ok(())
}

#[tokio::test]
async fn concurrent_writers_one_update_retry_and_revoked_reader() -> Result<()> {
    let f = Fixture::create("markdown", None)?;
    let (initial, mut reader) = f.document.subscribe(VIEWER)?;
    assert_eq!(initial.version, 0);
    assert!(f.document.subscribe([0; 32]).is_err());
    let a = f.sign(10, &insert(0, 6, "x")?)?;
    let b = f.sign(11, &insert(0, 6, "y")?)?;
    let (a_ok, b_ok) = std::thread::scope(|scope| {
        let one = scope.spawn(|| f.document.accept(&a).is_ok());
        let two = f.document.accept(&b).is_ok();
        (one.join().unwrap_or(false), two)
    });
    assert_ne!(a_ok, b_ok);
    let winner = if a_ok { &a } else { &b };
    let update = tokio::time::timeout(std::time::Duration::from_secs(1), reader.recv()).await??;
    assert_eq!(update.signed.frame, winner.frame);
    assert_eq!(update.signed.header, winner.header);
    assert_eq!(f.log.batches(&f.session, "private")?.len(), 1);
    assert_eq!(f.document.accept(winner)?, update.batch);
    assert_eq!(f.policy.folds.load(SeqCst), 1);
    assert_eq!(f.view()?.version, 1);
    assert!(matches!(
        reader.updates.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    let later = f.sign(10, &insert(1, 7, "!")?)?;
    f.document.accept(&later)?;
    assert_eq!(f.document.accept(winner)?, update.batch);
    assert_eq!(f.view()?.version, 2);
    f.policy.live.store(false, SeqCst);
    assert!(reader.recv().await.is_err());
    assert!(f.document.accept(winner).is_err());
    assert_eq!(f.log.batches(&f.session, "private")?.len(), 2);
    Ok(())
}

#[test]
fn mismatched_stored_checkpoint_or_session_is_not_served() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let signed = f.sign(10, &insert(0, 6, "!")?)?;
    let batch = f.document.accept(&signed)?;
    // Simulate an external writer referencing a real batch but wrong PM bytes.
    f.log.checkpoint(
        &f.session.doc,
        &hex(6),
        &[hex(1)],
        Some(batch.through()),
        &initial("rich"),
    )?;
    let restore = |session| {
        GraphDocument::open(
            Arc::clone(&f.log),
            f.policy.clone(),
            session,
            &hex(6),
            "private",
        )
    };
    assert!(restore(f.session.clone()).is_err());
    let mut swapped = f.session.clone();
    swapped.host = hex(11);
    assert!(restore(swapped).is_err());
    Ok(())
}

/// A real editor generates the initial PM node and the outbound wire frame.
/// After Rust admission the same editor checks the signed bytes, its own view,
/// the graph file identity and the returned checkpoint/hash agreement.
#[tokio::test]
#[ignore = "Fleet runs between the graph editor producer and consumer"]
async fn editor_roundtrip() -> Result<()> {
    use std::fs;

    let paths = |name: &str| -> Result<PathBuf> {
        let path = PathBuf::from(std::env::var_os(name).context("editor fixture path")?);
        ensure!(path.is_absolute());
        Ok(path)
    };
    let seed: Value = serde_json::from_slice(&fs::read(paths("ID_GRAPH_EDITOR_WRITE")?)?)?;
    let frame: Vec<u8> = serde_json::from_value(seed["frame"].clone())?;
    let template: Descriptor = serde_json::from_value(json!({
        "schema": "id.collab.descriptor/v1",
        "origin": hex(1),
        "owner": seed["owner"],
        "mode": seed["mode"],
        "editor": seed["editor"],
        "classification": seed["classification"]
    }))?;
    assert_eq!(
        template,
        Descriptor::new(
            &hex(1),
            "namespace",
            &graph(2),
            "rich",
            &graph(3),
            "private"
        )?
    );
    let signer = key(10);
    let owner = *signer.verifying_key().as_bytes();
    let mut nonce = [0_u8; 32];
    rand::fill(&mut nonce);
    let (d, create) = NoteWitness::create(&signer, &template, &seed["pm"], nonce)?;
    let opening = Session {
        doc: d.id()?,
        session: "fixture".to_owned(),
        host: hex(4),
        initial_head: d.origin.clone(),
        initial_version: seed["initialVersion"].as_u64().context("editor version")?,
    };
    assert_eq!(opening.initial_version, 0);
    let mut policy = Policy::new(Some(paths("ID_PM_FOLD_CLI")?));
    policy.creation = Some(seed["pm"].clone());
    let host: Arc<dyn GraphHost> = Arc::new(NoteHost {
        editor: policy,
        save_checks: AtomicUsize::new(100),
    });
    // Never open an existing collection for write. Fleet supplies a fresh
    // private scratch directory and consumes its log in a separate process.
    let temporary = if std::env::var_os("ID_GRAPH_COLLECTION").is_none() {
        Some(tempfile::tempdir()?)
    } else {
        None
    };
    let receipt = paths("ID_GRAPH_EDITOR_READ")?;
    let root = if let Some(dir) = &temporary {
        dir.path().to_owned()
    } else {
        let dir = paths("ID_GRAPH_COLLECTION")?;
        ensure!(
            dir.canonicalize()? == dir && fs::read_dir(&dir)?.next().is_none(),
            "expected a fresh empty collection"
        );
        let scratch = dir.parent().context("collection needs a scratch parent")?;
        ensure!(
            receipt.parent() == Some(scratch) && !receipt.try_exists()?,
            "expected a new scratch receipt"
        );
        dir
    };
    let staging = tempfile::tempdir_in(&root)?;
    let path = staging.path().join("collab.redb");
    let log = Arc::new(DocumentLog::open(&path)?);
    let origin =
        GraphDocument::create_witnessed(&log, host.as_ref(), &d, &seed["pm"], owner, &create)?;
    assert_eq!(origin.head, create.head());
    let doc = GraphDocument::open_witnessed(
        Arc::clone(&log),
        Arc::clone(&host),
        opening.clone(),
        &origin.head,
        "private",
        owner,
    )?;
    let (start, mut reader) = doc.subscribe(owner)?;
    assert_eq!(start.pm, seed["pm"]);
    let signed = log.sign(&opening, &signer, &graph(5), &frame)?;
    let batch = doc.accept(&signed)?;
    assert_eq!(batch.author, author(10));
    let sent = tokio::time::timeout(std::time::Duration::from_secs(1), reader.recv()).await??;
    assert_eq!(sent.signed, signed);
    assert_eq!(sent.batch, batch);
    let (view, _) = doc.subscribe(owner)?;
    assert_ne!(view.pm, start.pm);
    let revision = NoteWitness::revise(
        &signer,
        &d,
        vec![origin.head.clone()],
        view.through.clone(),
        &view.pm,
    )?;
    let saved = doc.checkpoint_witnessed(&origin.head, &snapshot_id(&view.pm)?, &revision)?;
    assert_eq!(saved.head, revision.head());
    drop(reader);
    drop(doc);
    drop(log);

    // Export only after a fresh durable signature, authorization and hash read.
    let log = Arc::new(DocumentLog::open_existing(&path)?);
    let doc = GraphDocument::open_witnessed(
        Arc::clone(&log),
        host,
        opening.clone(),
        &saved.head,
        "private",
        owner,
    )?;
    let (replayed, _) = doc.subscribe(owner)?;
    assert_eq!(replayed.pm, view.pm);
    assert_eq!(replayed.checkpoint, saved);
    let history = log.batches(&opening, "private")?;
    assert_eq!(history.len(), 1);
    let (record, stored) = &history[0];
    ensure!(doc.host.authorize(&d, Access::Replay(&opening, record)));
    assert_eq!(*record, batch);
    assert_eq!(*stored, signed);
    assert_eq!(saved.through, Some(record.through()));
    let (checkpoint, bytes) = log.verified_snapshot(&opening.doc, None, owner, "private")?;
    assert_eq!(checkpoint, saved);
    assert_eq!(bytes, snapshot_bytes(&view.pm)?);
    let result = json!({
        "descriptor":log.descriptor(&opening.doc, "private")?,
        "initial":origin,
        "opening":{
            "session":opening.session, "host":opening.host,
            "initialHead":opening.initial_head, "initialVersion":opening.initial_version
        },
        "batch":record,
        "header":stored.header,
        "frame":stored.frame,
        "checkpoint":checkpoint,
        "pm":view.pm
    });
    drop(doc);
    drop(log);
    // A link on the same filesystem publishes the closed, verified file
    // without replacing a destination created during the editor round trip.
    fs::hard_link(&path, root.join("collab.redb"))?;
    let out = fs::File::create_new(receipt)?;
    serde_json::to_writer(out, &result)?;
    Ok(())
}

// The session permits both test editors. The private note profile must
// still admit only its authenticated collection owner.
struct NoteHost {
    editor: Policy,
    save_checks: AtomicUsize,
}

impl GraphHost for NoteHost {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        if !self.editor.live.load(SeqCst) || d.owner.id != graph(2) {
            return false;
        }
        match access {
            Access::Create(pm) => self
                .editor
                .creation
                .as_ref()
                .map_or_else(|| *pm == initial("rich"), |expected| expected == pm),
            Access::Read(_, _) => true,
            Access::Open(session, first, _) => session.host == hex(4) && first.head == d.origin,
            Access::Write(_, b) | Access::Replay(_, b) => b.authority == graph(5),
            Access::Checkpoint { .. } => self
                .save_checks
                .fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                .is_ok(),
        }
    }

    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.editor.canonical(d, pm)
    }

    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.editor.fold(d, pm, version, frame)
    }
}

#[test]
fn owner_witness_commits_only_the_authorized_editor_frontier() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.redb");
    let log = Arc::new(DocumentLog::open(&path)?);
    let owner_key = key(10);
    let owner = *owner_key.verifying_key().as_bytes();
    let other = *key(11).verifying_key().as_bytes();
    let host = Arc::new(NoteHost {
        editor: Policy::new(std::env::var_os("ID_PM_FOLD_CLI").map(PathBuf::from)),
        save_checks: AtomicUsize::new(100),
    });
    let before = initial("rich");
    let template = Descriptor::new(
        &hex(1),
        "namespace",
        &graph(2),
        "rich",
        &graph(3),
        "private",
    )?;
    let (d, create) = NoteWitness::create(&owner_key, &template, &before, [8; 32])?;
    let doc = d.id()?;
    assert!(
        GraphDocument::create_witnessed(&log, host.as_ref(), &d, &before, other, &create).is_err()
    );
    assert!(log.descriptor(&doc, "private").is_err());
    let origin = GraphDocument::create_witnessed(&log, host.as_ref(), &d, &before, owner, &create)?;
    assert_eq!(origin.head, d.origin);
    let session = Session {
        doc: doc.clone(),
        session: "signed-note".into(),
        host: hex(4),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    let open = |owner| {
        GraphDocument::open_witnessed(
            Arc::clone(&log),
            host.clone(),
            session.clone(),
            &origin.head,
            "private",
            owner,
        )
    };
    assert!(open(other).is_err());
    let editor = open(owner)?;
    assert!(editor.subscribe(other).is_err());
    let frame = insert(0, 6, "🌿")?;
    assert!(
        editor
            .accept(&log.sign(&session, &key(11), &graph(5), &frame)?)
            .is_err()
    );
    assert!(log.batches(&session, "private")?.is_empty());
    let accepted = editor.accept(&log.sign(&session, &owner_key, &graph(5), &frame)?)?;
    let view = editor.subscribe(owner)?.0;
    assert_eq!(view.pm["content"][0]["content"][0]["text"], "hello🌿");
    let pin = snapshot_id(&view.pm)?;
    let parents = vec![origin.head.clone()];
    let frontier = Some(accepted.through());
    let revise =
        |pm: &Value, through| NoteWitness::revise(&owner_key, &d, parents.clone(), through, pm);
    // A legitimate owner signature on the wrong PM document or a different
    // watermark must not attest the draft and must not displace the origin.
    let wrong_body = revise(&before, frontier.clone())?;
    let save = |witness: &NoteWitness| editor.checkpoint_witnessed(&origin.head, &pin, witness);
    assert!(save(&wrong_body).is_err());
    assert!(
        editor
            .checkpoint_witnessed(&origin.head, &snapshot_id(&before)?, &wrong_body)
            .is_err()
    );
    let no_frontier = revise(&view.pm, None)?;
    assert!(save(&no_frontier).is_err());
    assert!(editor.checkpoint(&origin.head, &hex(9), &pin).is_err());
    assert_eq!(log.latest(&doc, "private")?.0, origin);
    let revision = revise(&view.pm, frontier.clone())?;
    // Withdraw only in the commit callback, after the preflight succeeded.
    host.save_checks.store(1, SeqCst);
    assert!(save(&revision).is_err());
    assert_eq!(host.save_checks.load(SeqCst), 0);
    assert!(log.snapshot(&doc, &revision.head(), "private").is_err());
    assert_eq!(
        log.verified_snapshot(&doc, None, owner, "private")?.0,
        origin
    );
    host.save_checks.store(100, SeqCst);
    let saved = save(&revision)?;
    assert_eq!(save(&revision)?, saved);
    assert_eq!(saved.through, frontier);
    assert_eq!(saved.snapshot, pin);
    assert_eq!(saved.head, revision.head());
    drop(editor);
    drop(log);

    let log = Arc::new(DocumentLog::open_existing(&path)?);
    let (verified, bytes) = log.verified_snapshot(&doc, None, owner, "private")?;
    assert_eq!(verified, saved);
    assert_eq!(bytes, snapshot_bytes(&view.pm)?);
    assert!(log.verified_snapshot(&doc, None, other, "private").is_err());
    let open = |head: &str| {
        GraphDocument::open_witnessed(
            Arc::clone(&log),
            host.clone(),
            session.clone(),
            head,
            "private",
            owner,
        )
    };
    let restored = open(&saved.head)?;
    assert_eq!(restored.subscribe(owner)?.0.pm, view.pm);
    host.editor.live.store(false, SeqCst);
    assert!(restored.subscribe(owner).is_err());
    host.editor.live.store(true, SeqCst);

    // A separate writer can store a self-consistent graph projection with
    // the right through operation but no matching editor witness (#32950).
    log.checkpoint(&doc, &wrong_body.head(), &parents, frontier, &before)?;
    assert!(log.snapshot(&doc, &wrong_body.head(), "private").is_ok());
    assert!(
        log.verified_snapshot(&doc, Some(&wrong_body.head()), owner, "private")
            .is_err()
    );
    assert!(open(&wrong_body.head()).is_err());
    assert_eq!(
        log.verified_snapshot(&doc, Some(&saved.head), owner, "private")?
            .0,
        saved
    );
    Ok(())
}

mod catchup;

mod recorded;
mod session;

mod presence;
