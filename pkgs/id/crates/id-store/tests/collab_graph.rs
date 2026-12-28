//! Storage and transport contract for the #32708 document interop vectors.
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use id_store::collab_graph::{
    Batch, Descriptor, DocumentConflict, DocumentLog, Session, snapshot_bytes, snapshot_id,
};
use p2panda_core::SigningKey;
use redb::{Database, ReadableTable as _, TableDefinition};
use serde::Deserialize;
use serde_json::{Value, json};

const VECTORS: &str = include_str!("../../../web/src/test-fixtures/collab-graph-v1.json");
const CORPUS: &str = include_str!("../../../web/src/test-fixtures/prosemirror-step-corpus.json");
const RECORDS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_records_v1");

#[derive(Deserialize)]
struct Vectors {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    mode: String,
    base_case: usize,
    step_indices: Vec<[usize; 2]>,
    frame_hex: String,
    step_bytes: u64,
    frame_bytes: u64,
    expected: Expected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    refused_at: Option<usize>,
    operations: usize,
    version: u64,
    pm_json: String,
    size: u64,
}

fn graph(hex_digit: &str) -> String {
    format!("content/raw-blake3-256.{}", hex_digit.repeat(64))
}

fn descriptor(mode: &str) -> Result<Descriptor> {
    Descriptor::new(
        &"a".repeat(64),
        "namespace",
        &graph("b"),
        mode,
        &graph("e"),
        "private",
    )
}

fn session(d: &Descriptor) -> Result<Session> {
    Ok(Session {
        doc: d.id()?,
        session: "alpha".into(),
        host: "c".repeat(64),
        initial_head: d.origin.clone(),
        initial_version: 0,
    })
}

fn setup(path: &Path) -> Result<(DocumentLog, Session, Vec<u8>)> {
    let log = DocumentLog::open(path)?;
    let d = descriptor("rich")?;
    let corpus: Value = serde_json::from_str(CORPUS)?;
    log.create(&d, &corpus["cases"][0]["base"])?;
    let vectors: Vectors = serde_json::from_str(VECTORS)?;
    Ok((log, session(&d)?, hex::decode(&vectors.cases[0].frame_hex)?))
}

#[test]
fn accepted_batches_reopen_at_the_exact_frontier_and_refusals_commit_nothing() -> Result<()> {
    let corpus: Value = serde_json::from_str(CORPUS)?;
    let vectors: Vectors = serde_json::from_str(VECTORS)?;
    let author = SigningKey::from_bytes(&[3; 32]);
    let authorize = |b: &Batch| {
        b.author == hex::encode(author.verifying_key().as_bytes()) && b.authority == graph("d")
    };
    for case in vectors.cases {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("notes.redb");
        let log = DocumentLog::open(&path)?;
        let d = descriptor(&case.mode)?;
        let opening = session(&d)?;
        let doc = &opening.doc;
        let base = &corpus["cases"][case.base_case]["base"];
        let root = log.create(&d, base)?;
        let frame = hex::decode(&case.frame_hex)?;
        let signed = log.sign(&opening, &author, &graph("d"), &frame)?;
        let (batch, steps, client) = signed.decode()?;
        assert_eq!(client, 7);
        assert!(authorize(&batch));
        assert_eq!(batch.classification, "private");
        assert_eq!(batch.frame_bytes, case.frame_bytes);
        assert_eq!(batch.step_bytes, case.step_bytes);
        assert_eq!(batch.body_hash, blake3::hash(&frame).to_hex().as_str());
        assert_eq!(
            batch.operation,
            blake3::hash(&signed.header).to_hex().as_str()
        );
        assert_eq!(batch.steps, u64::try_from(case.step_indices.len())?);
        for (step, &[i, j]) in steps.iter().zip(&case.step_indices) {
            assert_eq!(step, &corpus["cases"][i]["steps"][j]);
        }
        // The store exercises the validator boundary using the checked
        // corpus. id-web runs the actual check_steps_in_doc on these frames.
        let mut refusal = None;
        let result = log.accept(&opening, &signed, authorize, |seen| {
            ensure!(seen == steps.as_slice(), "modified steps");
            for (index, &[i, _]) in case.step_indices.iter().enumerate() {
                if corpus["cases"][i]["accepted"] == false {
                    refusal = Some(index);
                    bail!("corpus step refused");
                }
            }
            Ok(())
        });
        assert_eq!(refusal, case.expected.refused_at);
        let saved = if refusal.is_some() {
            assert!(result.is_err());
            assert_eq!(
                log.sign(&opening, &author, &graph("d"), &frame)?
                    .decode()?
                    .0
                    .sequence,
                0
            );
            root
        } else {
            assert_eq!(result?, batch);
            assert_eq!(
                log.accept(&opening, &signed, authorize, |_| bail!("duplicate"))?,
                batch
            );
            assert!(
                log.accept(&opening, &signed, |_| false, |_| Ok(()))
                    .is_err()
            );
            let mut wrong = batch.through();
            wrong.version += 1;
            let head = "f".repeat(64);
            let parents = std::slice::from_ref(&d.origin);
            assert!(
                log.checkpoint(doc, &head, parents, Some(wrong), base)
                    .is_err()
            );
            let after = &corpus["cases"][case.base_case]["final"];
            log.checkpoint(doc, &head, parents, Some(batch.through()), after)?
        };
        drop(log);
        let cold = DocumentLog::open_existing(&path)?;
        assert!(cold.batches(&opening, "public").is_err());
        assert!(cold.latest(doc, "internal").is_err());
        assert!(cold.descriptor(doc, "unknown").is_err());
        assert_eq!(cold.descriptor(doc, "private")?, d);
        let stream = cold.batches(&opening, "private")?;
        assert_eq!(stream.len(), case.expected.operations);
        if let Some((accepted, original)) = stream.first() {
            assert_eq!((accepted, original), (&batch, &signed));
            assert_eq!(
                cold.accept(&opening, original, authorize, |_| bail!("replay"))?,
                batch
            );
        }
        let (snapshot, bytes) = cold.latest(doc, "private")?;
        assert_eq!(snapshot, saved);
        assert_eq!(snapshot.bytes, case.expected.size);
        assert_eq!(
            snapshot.through.map_or(0, |t| t.version),
            case.expected.version
        );
        assert_eq!(bytes, case.expected.pm_json.as_bytes());
        assert_eq!(
            snapshot.snapshot,
            format!("content/raw-blake3-256.{}", blake3::hash(&bytes))
        );
        assert_eq!(
            cold.snapshot(doc, &d.origin, "private")?.1,
            snapshot_bytes(base)?
        );
    }
    Ok(())
}

#[test]
fn rebase_only_a_concurrent_author_on_the_same_frontier() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("race.redb");
    let (log, session, mut frame) = setup(&path)?;
    let alice = SigningKey::from_bytes(&[1; 32]);
    let bob = SigningKey::from_bytes(&[2; 32]);
    let first = log.sign(&session, &alice, &graph("a"), &frame)?;
    let fork = log.sign(&session, &alice, &graph("c"), &frame)?;
    let rival = log.sign(&session, &bob, &graph("b"), &frame)?;
    let winner = log.accept(&session, &first, |_| true, |_| Ok(()))?;
    let folded = std::cell::Cell::new(false);
    let check = |signed, allowed| {
        log.accept(
            &session,
            signed,
            |_| allowed,
            |_| {
                folded.set(true);
                bail!("must not fold a conflict")
            },
        )
    };
    assert_eq!(check(&first, true)?, winner);
    let Err(error) = check(&rival, false) else {
        bail!("expected unauthorized rival to be rejected");
    };
    assert!(!error.is::<DocumentConflict>());
    for (request, expected) in [(&rival, Some(0)), (&fork, None)] {
        let Err(error) = check(request, true) else {
            bail!("expected conflict error for signed document operation");
        };
        assert_eq!(error.to_string(), "conflicting signed document operation");
        let conflict = error
            .downcast_ref::<DocumentConflict>()
            .context("expected DocumentConflict")?;
        assert_eq!(conflict.rebase_at, expected);
    }
    assert_eq!(
        log.batches(&session, "private")?,
        vec![(winner, first.clone())]
    );
    frame[2] = 2;
    let next = log.sign(&session, &bob, &graph("b"), &frame)?;
    let accepted = log.accept(&session, &next, |_| true, |_| Ok(()))?;
    assert_eq!((accepted.sequence, accepted.author_sequence), (1, 0));
    // A stale competing header is now an author fork.
    let Err(error) = check(&rival, true) else {
        bail!("expected stale competing header to conflict");
    };
    let conflict = error
        .downcast_ref::<DocumentConflict>()
        .context("expected DocumentConflict")?;
    assert_eq!(conflict.rebase_at, None);
    assert!(!folded.get(), "must not fold a conflict");
    Ok(())
}

#[test]
fn distinct_author_and_host_chains_survive_interleaving_and_session_reset() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notes.redb");
    let (log, opening, mut frame) = setup(&path)?;
    let alice = SigningKey::from_bytes(&[1; 32]);
    let bob = SigningKey::from_bytes(&[2; 32]);
    let signed = log.sign(&opening, &alice, &graph("a"), &frame)?;
    let rival = log.sign(&opening, &bob, &graph("b"), &frame)?;
    let mut broken = signed.clone();
    broken.header[5] ^= 1;
    assert!(broken.decode().is_err());
    let mut changed = signed.clone();
    *changed.frame.last_mut().context("frame")? ^= 1;
    assert!(changed.decode().is_err());
    let mut foreign = opening.clone();
    foreign.host = "d".repeat(64);
    assert!(log.accept(&foreign, &signed, |_| true, |_| Ok(())).is_err());
    assert!(
        log.accept(&opening, &signed, |b| b.authority == graph("b"), |_| Ok(()))
            .is_err()
    );
    assert!(log.batches(&opening, "private")?.is_empty());
    let a = log.accept(&opening, &signed, |_| true, |_| Ok(()))?;
    assert!(log.accept(&opening, &rival, |_| true, |_| Ok(())).is_err());
    assert!(log.sign(&opening, &bob, &graph("b"), &frame).is_err());
    assert!(log.batches(&foreign, "private").is_err());
    frame[2] = 2;
    let second = log.sign(&opening, &bob, &graph("b"), &frame)?;
    let b = log.accept(&opening, &second, |_| true, |_| Ok(()))?;
    frame[2] = 4;
    let third = log.sign(&opening, &alice, &graph("a"), &frame)?;
    let c = log.accept(&opening, &third, |_| true, |_| Ok(()))?;
    assert_eq!((a.sequence, b.sequence, c.sequence), (0, 1, 2));
    assert_eq!(
        (a.author_sequence, b.author_sequence, c.author_sequence),
        (0, 0, 1)
    );
    assert_eq!(b.previous_batch.as_ref(), Some(&a.operation));
    assert_eq!(b.backlink, None);
    assert_eq!(c.previous_batch.as_ref(), Some(&b.operation));
    assert_eq!(c.backlink.as_ref(), Some(&a.operation));
    drop(log);
    let cold = DocumentLog::open_existing(&path)?;
    let mut next = opening.clone();
    next.session = "beta".into();
    frame[2] = 0;
    let fourth = cold.sign(&next, &alice, &graph("a"), &frame)?;
    let d = cold.accept(&next, &fourth, |_| true, |_| Ok(()))?;
    assert_eq!((d.sequence, d.author_sequence), (0, 2));
    assert_eq!(d.previous_batch, None);
    assert_eq!(d.backlink.as_ref(), Some(&c.operation));
    assert_eq!(
        cold.batches(&opening, "private")?,
        vec![(a, signed), (b, second), (c, third)]
    );
    Ok(())
}

#[test]
fn reject_ambiguous_or_non_step_frames_and_enforce_original_byte_budget() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (log, opening, mut trailing) = setup(&dir.path().join("notes.redb"))?;
    let author = SigningKey::from_bytes(&[1; 32]);
    let sign = |frame: &[u8]| log.sign(&opening, &author, &graph("a"), frame);
    trailing.push(0);
    for frame in [
        trailing,
        vec![0x94, 4, 0, 0x91, 0x80, 7],
        vec![0x94, 1, 0, 0x90, 7],
        vec![0x94, 1, 0, 0xdd, 255, 255, 255, 255, 7],
        vec![0x94, 1, 0, 0x91, 0x82, 0xa1, b'x', 1, 0xa1, b'x', 2, 7],
        vec![0x94, 1, 0, 0x91, 0x81, 0xa1, b'x', 0xca, 0, 0, 0, 0, 7],
        vec![0x94, 1, 0, 0x91, 0x81, 0xa1, b'x', 0xc4, 1, 9, 7],
        vec![0x94, 1, 0, 0x91, 0x80, 0xff],
        rmp_serde::to_vec(&(1, 0, vec![json!({}); 1001], 7))?,
        rmp_serde::to_vec(&(1, 0, [json!({"nested":{"__proto__":4}})], 7))?,
        rmp_serde::to_vec(&(1, 0, [json!({"from":1_u64 << 53})], 7))?,
        rmp_serde::to_vec(&(1, 0, [json!({})], 1_u64 << 53))?,
        vec![0; 1_048_577],
    ] {
        assert!(sign(&frame).is_err());
    }
    // Eleven bytes of step metadata: map, key "text", str32. The
    // frame's own array markers and client token are outside the budget.
    let sized = |n: usize| rmp_serde::to_vec(&(1, 0, [json!({"text":"x".repeat(n)})], 7));
    assert_eq!(
        sign(&sized(1_044_480 - 11)?)?.decode()?.0.step_bytes,
        1_044_480
    );
    assert!(sign(&sized(1_044_481 - 11)?).is_err());
    assert_eq!(
        sign(&rmp_serde::to_vec(&(1, 0, vec![json!({}); 1000], 7))?)?
            .decode()?
            .0
            .steps,
        1000
    );
    assert!(log.batches(&opening, "private")?.is_empty());
    Ok(())
}

#[test]
fn immutable_fork_heads_require_an_explicit_join_and_large_snapshots_round_trip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notes.redb");
    let (log, opening, _) = setup(&path)?;
    let doc = &opening.doc;
    let d = descriptor("rich")?;
    let mut other = d.clone();
    other.origin = "1".repeat(64);
    assert_ne!(d.id()?, other.id()?);
    other.editor.schema = "rawSchema".into();
    assert!(other.id().is_err());
    let mut group = d.clone();
    group.owner.kind = "group".into();
    let empty = json!({"type":"doc","content":[{"type":"paragraph"}]});
    assert!(log.create(&group, &empty).is_err());
    assert!(log.create(&d, &empty).is_err());
    let a = "1".repeat(64);
    let b = "2".repeat(64);
    let merge = "3".repeat(64);
    let root = std::slice::from_ref(&d.origin);
    let large = json!({"type":"doc","content":[{
        "type":"paragraph","content":[{"type":"text","text":"abc💡".repeat(300_000)}]
    }]});
    assert!(
        log.checkpoint(doc, &a, std::slice::from_ref(&b), None, &empty)
            .is_err()
    );
    let first = log.checkpoint(doc, &a, root, None, &empty)?;
    assert_eq!(log.checkpoint(doc, &a, root, None, &empty)?, first);
    assert!(first.manifest.is_none());
    assert!(log.checkpoint(doc, &a, root, None, &large).is_err());
    let second = log.checkpoint(doc, &b, root, None, &large)?;
    assert!(second.manifest.is_some());
    assert!(log.latest(doc, "private").is_err());
    assert!(log.snapshot(doc, &b, "public").is_err());
    assert_eq!(log.snapshot(doc, &a, "private")?.1, snapshot_bytes(&empty)?);
    assert!(
        log.checkpoint(doc, &merge, &[a.clone(), a.clone()], None, &empty)
            .is_err()
    );
    let joined = log.checkpoint(doc, &merge, &[a, b], None, &large)?;
    assert_eq!(joined.snapshot, snapshot_id(&large)?);
    assert_eq!(joined.manifest, second.manifest);
    drop(log);
    let cold = DocumentLog::open_existing(path)?;
    assert_eq!(
        cold.latest(doc, "private")?,
        (joined, snapshot_bytes(&large)?)
    );
    Ok(())
}

#[test]
fn a_corrupt_earlier_frame_never_replays_as_a_valid_suffix() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("notes.redb");
    let (log, opening, mut frame) = setup(&path)?;
    let author = SigningKey::from_bytes(&[1; 32]);
    for base in [0, 2] {
        frame[2] = base;
        let signed = log.sign(&opening, &author, &graph("a"), &frame)?;
        log.accept(&opening, &signed, |_| true, |_| Ok(()))?;
    }
    drop(log);
    let db = Database::open(&path)?;
    let tx = db.begin_write()?;
    {
        let position = format!(
            "{}/session/{}/0",
            opening.doc,
            blake3::hash(opening.session.as_bytes())
        );
        let mut rows = tx.open_table(RECORDS)?;
        let mut bytes = rows
            .get(position.as_str())?
            .context("first operation")?
            .value()
            .to_vec();
        *bytes.last_mut().context("body bytes")? ^= 1;
        rows.insert(position.as_str(), bytes.as_slice())?;
    }
    tx.commit()?;
    drop(db);
    let cold = DocumentLog::open_existing(path)?;
    assert!(cold.batches(&opening, "private").is_err());
    Ok(())
}

#[test]
fn cli_open_requires_a_regular_existing_document_database() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("missing.redb");
    assert!(DocumentLog::open_existing(&path).is_err());
    assert!(!path.exists());
    assert!(DocumentLog::open_existing(dir.path()).is_err());
    drop(Database::create(&path)?);
    for _ in 0..2 {
        assert!(DocumentLog::open_existing(&path).is_err());
    }
    drop(DocumentLog::open(&path)?);
    drop(DocumentLog::open_existing(&path)?);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = dir.path().join("linked.redb");
        symlink(&path, &link)?;
        assert!(DocumentLog::open_existing(&link).is_err());
        let parent = dir.path().join("linked-dir");
        symlink(dir.path(), &parent)?;
        assert!(DocumentLog::open_existing(parent.join("missing.redb")).is_err());
    }
    Ok(())
}
