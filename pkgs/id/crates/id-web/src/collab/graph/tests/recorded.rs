//! Independent expected document and signed positions (#32511).
use super::super::audit::{Availability, Class, Gap, Reader, replay};
use super::*;
use ed25519_dalek::SigningKey as ReceiptKey;
use id_store::collab_graph::SessionClose;
use id_store::collab_graph::audit::{Pins, Recording};
use id_store::talk_page::Checkpoint;

struct Auditor(Policy);

impl Auditor {
    fn new() -> Self {
        Self(Policy::new(
            std::env::var_os("ID_GRAPH_EDITOR").map(PathBuf::from),
        ))
    }
}

impl GraphHost for Auditor {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        match access {
            Access::Open(s, first, _) => s.host == author(4) && first.head == d.origin,
            Access::Replay(s, batch) => {
                (batch.author == author(10) || batch.author == author(11))
                    && self.0.authorize(d, Access::Replay(s, batch))
            }
            other => self.0.authorize(d, other),
        }
    }
    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.0.canonical(d, pm)
    }
    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.0.fold(d, pm, version, frame)
    }
}

fn opening() -> Result<(Descriptor, Session)> {
    let d = Descriptor::new(
        &hex(1),
        "namespace",
        &graph(2),
        "rich",
        &graph(3),
        "private",
    )?;
    let session = Session {
        doc: d.id()?,
        session: "recorded".into(),
        host: author(4),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    Ok((d, session))
}

fn reader() -> Reader {
    Reader {
        viewer: VIEWER,
        served_by: [8; 32],
        owner: None,
    }
}

struct Source {
    bytes: Vec<u8>,
    initial: Snapshot,
    head: Checkpoint,
    foreign: SignedBatch,
}

fn record() -> Result<Source> {
    let dir = tempfile::tempdir()?;
    let log = Arc::new(DocumentLog::open(dir.path().join("source.redb"))?);
    let host = Arc::new(Auditor::new());
    let (d, session) = opening()?;
    let initial = GraphDocument::create(Arc::clone(&log), host.clone(), d, &initial("rich"))?;
    let document = GraphDocument::open(
        Arc::clone(&log),
        host,
        session.clone(),
        &initial.head,
        "private",
    )?;
    let mut foreign = None;
    let mut through = None;
    for (i, (actor, text)) in [(10, "!"), (11, "A"), (11, "B"), (10, "?")]
        .into_iter()
        .enumerate()
    {
        let n = u64::try_from(i)?;
        let frame = insert(n, 6 + n, text)?;
        if i == 1 {
            foreign = Some(log.sign(&session, &key(12), &graph(5), &frame)?);
        }
        let signed = log.sign(&session, &key(actor), &graph(5), &frame)?;
        through = Some(document.accept(&signed)?.through());
    }
    assert!(Recording::capture(&log, &session, "private", None).is_err());
    let participants = [10, 11].map(|n| *key(n).verifying_key().as_bytes());
    let close = SessionClose {
        participants: &participants,
        expected_through: through.as_ref(),
        opened_at: 10,
        closed_at: 20,
        ceiling: "private",
        expected_head: None,
    };
    let receipt = log.close_session(
        &session,
        &ReceiptKey::from_bytes(&[4; 32]),
        close,
        |s, _, roster| *s == session && roster == participants,
    )?;
    let bytes = Recording::capture(&log, &session, "private", None)?.encode()?;
    Ok(Source {
        bytes,
        initial,
        head: receipt.entry.checkpoint()?,
        foreign: foreign.context("foreign")?,
    })
}

fn expected(text: &str) -> Result<Vec<u8>> {
    let mut doc = initial("rich");
    doc["content"][0]["content"][0]["text"] = json!(text);
    snapshot_bytes(&doc)
}

#[test]
fn closed_session_replays_offline_with_signed_custody_and_precise_gaps() -> Result<()> {
    let source = record()?; // Writer, database and directory have been dropped.
    let (_, session) = opening()?;
    let pins = Pins {
        opening: &session,
        initial: &source.initial,
        head: source.head,
        ceiling: "private",
    };
    let host = Auditor::new();
    let mut evidence = Recording::decode(&source.bytes)?;
    let run = |e: &Recording, status| replay(&host, e, pins, reader(), |_| false, |_| status);
    let exact = run(&evidence, None)?;
    assert_eq!(exact.report.class, Class::Deterministic);
    assert_eq!(exact.report.version, Some(4));
    assert_eq!(exact.bytes, Some(expected("hello!AB?")?));
    assert_eq!(exact.report.host, author(4));
    assert_eq!(exact.report.served_by, hex(8));
    assert!(exact.report.gaps.is_empty());
    assert_eq!(
        exact
            .report
            .batches
            .iter()
            .map(|b| b.author.clone())
            .collect::<Vec<_>>(),
        [author(10), author(11), author(11), author(10)]
    );
    evidence.operations[1].frame = None;
    evidence.operations[2].frame = None;
    assert!(run(&evidence, None).is_err());
    let partial = run(&evidence, Some(Availability::Elsewhere))?;
    assert_eq!(partial.report.class, Class::Approximation);
    assert_eq!(
        partial.report.gaps,
        [Gap {
            author: author(11),
            first: 0,
            last: 1,
            start: 1,
            end: 2,
            availability: Availability::Elsewhere,
        }]
    );
    assert_eq!(partial.report.version, Some(1));
    assert_eq!(partial.bytes, Some(expected("hello!")?));
    let lost = run(&evidence, Some(Availability::Lost))?;
    assert_eq!(lost.report.class, Class::Unrepeatable);
    assert!(lost.bytes.is_none() && lost.report.version.is_none());
    evidence.operations[3].frame.as_mut().context("body")?[0] ^= 1;
    let error = run(&evidence, Some(Availability::Elsewhere))
        .err()
        .context("tampered suffix")?;
    assert!(error.to_string().contains("batch 3"));
    Ok(())
}

#[test]
fn invalid_history_and_authority_cannot_become_an_approximation() -> Result<()> {
    let source = record()?;
    let (_, session) = opening()?;
    let pins = Pins {
        opening: &session,
        initial: &source.initial,
        head: source.head,
        ceiling: "private",
    };
    let host = Auditor::new();
    let evidence = Recording::decode(&source.bytes)?;
    let rejected = |bad: &Recording, at: &str| -> Result<()> {
        let error = replay(
            &host,
            bad,
            pins,
            reader(),
            |_| false,
            |_| Some(Availability::Elsewhere),
        )
        .err()
        .context("invalid replay accepted")?;
        assert!(error.to_string().contains(at), "unexpected error {error:#}");
        Ok(())
    };
    let mut bad = evidence.clone();
    bad.operations[1].frame.as_mut().context("frame")?[2] ^= 1;
    rejected(&bad, "batch 1")?;
    let mut bad = evidence.clone();
    bad.operations[1].header = source.foreign.header;
    rejected(&bad, "batch 1")?;
    let mut bad = evidence.clone();
    bad.operations.swap(1, 2);
    rejected(&bad, "batch 1")?;
    let mut bad = evidence.clone();
    bad.operations[1].header[0] ^= 1;
    rejected(&bad, "batch 1")?;
    let mut bad = evidence.clone();
    bad.operations.remove(1);
    rejected(&bad, "missing signed headers")?;
    let mut bad = evidence.clone();
    bad.bytes = expected("other")?;
    rejected(&bad, "opening snapshot mismatch")?;
    let mut bad = evidence.clone();
    bad.chain[0][0] ^= 1;
    assert!(bad.verify(pins, |_| false).is_err());
    assert!(
        evidence
            .verify(
                Pins {
                    ceiling: "public",
                    ..pins
                },
                |_| false
            )
            .is_err()
    );
    let wrong = Checkpoint {
        seq: 42,
        ..source.head
    };
    assert!(
        evidence
            .verify(
                Pins {
                    head: wrong,
                    ..pins
                },
                |_| false
            )
            .is_err()
    );
    host.0.historical.store(false, SeqCst);
    rejected(&evidence, "batch 0: historical authority missing")?;
    host.0.historical.store(true, SeqCst);
    host.0.bad_fold.store(true, SeqCst);
    rejected(&evidence, "batch 0: editor fold failed")?;
    host.0.bad_fold.store(false, SeqCst);
    host.0.expire_during_fold.store(true, SeqCst);
    assert!(replay(&host, &evidence, pins, reader(), |_| false, |_| None).is_err());
    Ok(())
}

// Fleet exchanges only this synthetic recording. The trusted checkpoint
// travels separately, just as the application retains the talk-page tip.
#[test]
fn independently_pinned_reader_checks_recorded_objects_only() -> Result<()> {
    use id_core::id_shape::{ContentId, HashProfile};
    use std::fs;
    let (d, session) = opening()?;
    let (bytes, head) = if let Some(path) = std::env::var_os("ID_GRAPH_AUDIT_READ") {
        let hash: Hash = std::env::var("ID_GRAPH_AUDIT_HEAD")?.parse()?;
        let hash = ContentId::new(HashProfile::RawBlake3_256, *hash.as_bytes());
        (fs::read(path)?, Checkpoint { seq: 0, hash })
    } else {
        let source = record()?;
        if let Some(path) = std::env::var_os("ID_GRAPH_AUDIT_WRITE") {
            fs::write(&path, &source.bytes)?;
            fs::write(
                PathBuf::from(path).with_extension("head"),
                id_core::hex::hex_encode(source.head.hash.digest()),
            )?;
        }
        (source.bytes, source.head)
    };
    let dir = tempfile::tempdir()?;
    let reader_store = DocumentLog::open(dir.path().join("reader.redb"))?;
    // Independent fixture pins. No session batches or source database.
    let start = reader_store.create(&d, &initial("rich"))?;
    let pins = Pins {
        opening: &session,
        initial: &start,
        head,
        ceiling: "private",
    };
    let recording = Recording::decode(&bytes)?;
    let report = replay(
        &Auditor::new(),
        &recording,
        pins,
        reader(),
        |_| false,
        |_| None,
    )?;
    assert_eq!(report.report.class, Class::Deterministic);
    assert_eq!(report.bytes, Some(expected("hello!AB?")?));
    assert!(reader_store.batches(&session, "private")?.is_empty());
    Ok(())
}

#[test]
fn dropped_summary_still_needs_a_later_signed_tombstone() -> Result<()> {
    use id_store::talk_page::{
        ChangeKind, ChangelogEntry, EntryDraft, Redaction, RedactionReason, RedactionTarget,
        SignedEntry,
    };
    let source = record()?;
    let (_, session) = opening()?;
    let mut recording = Recording::decode(&source.bytes)?;
    let first = ChangelogEntry::from_canonical_bytes(&recording.chain[0])?;
    let key = ReceiptKey::from_bytes(&[4; 32]);
    let note = SignedEntry::sign(
        EntryDraft::after(&first, ChangeKind::Mark, 21)?.with_summary("private review"),
        &key,
    )?
    .receive(21);
    let target = RedactionTarget::Entry(note.entry_hash()?);
    let removed = SignedEntry::sign(
        EntryDraft::after(&note, ChangeKind::Redact, 22)?.with_redaction(Redaction {
            target,
            reason: RedactionReason::Privacy,
        }),
        &key,
    )?
    .receive(22);
    let stub = note.summary_redacted(&removed)?;
    assert_eq!(stub.entry_hash()?, note.entry_hash()?);
    assert!(stub.signed().summary().is_none());
    recording.chain.push(stub.canonical_bytes()?);
    let pins = Pins {
        opening: &session,
        initial: &source.initial,
        head: note.checkpoint()?,
        ceiling: "private",
    };
    assert!(recording.verify(pins, |_| false).is_err());
    recording.chain.push(removed.canonical_bytes()?);
    let anchors = Pins {
        head: removed.checkpoint()?,
        ..pins
    };
    let result = replay(
        &Auditor::new(),
        &recording,
        anchors,
        reader(),
        |_| false,
        |_| None,
    )?;
    assert_eq!(result.report.class, Class::Deterministic);
    assert_eq!(result.bytes, Some(expected("hello!AB?")?));
    Ok(())
}
