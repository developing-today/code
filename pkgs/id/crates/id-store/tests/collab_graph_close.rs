//! #32508. Independent oracles are the ordered #32506 JSON fields, raw
//! p2panda operation digests and the existing talk-page signature verifier.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Barrier;

use anyhow::{Context as _, Result, bail};
use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::collab_graph::{Descriptor, DocumentLog, Session, SessionClose, Through};
use id_store::talk_page::{
    ChangeKind, EntryDraft, EntryRef, OpLogRange, SignedEntry, verify_chain, verify_chain_to_head,
};
use redb::{Database, ReadableDatabase as _, ReadableTable as _, TableDefinition};
use serde_json::Value;

const ROWS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_records_v1");

fn graph(digit: &str) -> String {
    format!("content/raw-blake3-256.{}", digit.repeat(64))
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn id(seed: u8) -> [u8; 32] {
    key(seed).verifying_key().to_bytes()
}

fn setup(path: &Path) -> Result<(DocumentLog, Session, Vec<u8>)> {
    let log = DocumentLog::open(path)?;
    let d = Descriptor::new(
        &"a".repeat(64),
        "namespace",
        &graph("b"),
        "rich",
        &graph("e"),
        "private",
    )?;
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../web/src/test-fixtures/prosemirror-step-corpus.json"
    ))?;
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../web/src/test-fixtures/collab-graph-v1.json"
    ))?;
    let frame = vectors["cases"][0]["frameHex"]
        .as_str()
        .context("fixture")?;
    log.create(&d, &corpus["cases"][0]["base"])?;
    let opening = Session {
        doc: d.id()?,
        session: "alpha".into(),
        host: hex::encode(id(1)),
        initial_head: d.origin,
        initial_version: 0,
    };
    Ok((log, opening, hex::decode(frame)?))
}

fn close<'a>(participants: &'a [[u8; 32]], through: Option<&'a Through>) -> SessionClose<'a> {
    SessionClose {
        participants,
        expected_through: through,
        opened_at: 100,
        closed_at: 200,
        ceiling: "private",
        expected_head: None,
    }
}

fn admitted(s: &Session, classification: &str, participants: &[[u8; 32]]) -> bool {
    s.host == hex::encode(id(1))
        && classification == "private"
        && participants
            .iter()
            .all(|p| [id(2), id(3), id(4)].contains(p))
}

fn author(seed: u8) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn session_closes_over_batches_and_retains_the_observer_but_no_cursor_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.redb");
    let (log, session, mut frame) = setup(&path)?;
    let mut ids = Vec::new();
    for (base, seed) in [(0, 2), (2, 3), (4, 2)] {
        frame[2] = base;
        let signed = log.sign(&session, &author(seed), &graph("d"), &frame)?;
        ids.push(*blake3::hash(&signed.header).as_bytes());
        let batch = log.accept(&session, &signed, |_| true, |_| Ok(()))?;
        assert_eq!(batch.steps, 2);
    }
    let stream = log.batches(&session, "private")?;
    let through = stream[2].0.through();
    assert_eq!(through.version, 6);
    let participants = [id(4), id(3), id(2)]; // 4 read without proposing.
    let info = close(&participants, Some(&through));
    frame[2] = 6;
    let pending = log.sign(&session, &author(3), &graph("d"), &frame)?;
    let closed = log.close_session(&session, &key(1), info, admitted)?;
    let span = OpLogRange {
        first: ids[0],
        last: ids[2],
        count: 3,
    };
    assert_eq!(closed.record.op_log, Some(span));
    let mut roster = participants.map(hex::encode);
    roster.sort();
    let expected = format!(
        concat!(
            r#"{{"schema":"id.collab.session/v1","doc":"{}","classification":"private","#,
            r#""session":"alpha","host":"{}","participants":{},"openedAt":100,"closedAt":200,"#,
            r#""initialHead":"{}","initialVersion":0,"opLog":{{"first":"{}","last":"{}","count":3}}}}"#
        ),
        session.doc,
        session.host,
        serde_json::to_string(&roster)?,
        session.initial_head,
        hex::encode(ids[0]),
        hex::encode(ids[2])
    );
    assert_eq!(serde_json::to_string(&closed.record)?, expected);
    let digest = ContentId::new(
        HashProfile::RawBlake3_256,
        *blake3::hash(expected.as_bytes()).as_bytes(),
    );
    let signed = closed.entry.signed();
    assert_eq!(signed.kind(), ChangeKind::Session);
    assert_eq!(signed.actor(), &id(1));
    assert_eq!(signed.on_behalf_of(), None);
    assert_eq!(
        signed.refs(),
        &[EntryRef::Content(digest), EntryRef::OpLog(span)]
    );
    assert!(signed.summary().is_none());
    let object = hex::decode(session.doc.split_once('.').context("descriptor")?.1)?;
    let chain = log.session_changelog(&session.doc, "private")?;
    assert_eq!(chain.len(), 1);
    assert_eq!(
        verify_chain(&object, None, &chain)?,
        Some(closed.entry.checkpoint()?)
    );
    assert!(log.sign(&session, &author(3), &graph("d"), &frame).is_err());
    assert!(
        log.accept(&session, &pending, |_| true, |_| Ok(()))
            .is_err()
    );
    assert_eq!(
        log.accept(&session, &stream[0].1, |_| true, |_| bail!("duplicate"))?,
        stream[0].0
    );
    assert!(
        log.accept(&session, &stream[0].1, |_| false, |_| Ok(()))
            .is_err()
    );
    assert!(log.session_close(&session, "internal").is_err());
    assert!(log.session_changelog(&session.doc, "public").is_err());
    drop(log);
    let cold = DocumentLog::open_existing(path)?;
    assert!(cold.session_close(&session, "private")?.as_ref() == Some(&closed));
    assert_eq!(cold.batches(&session, "private")?, stream);
    assert!(
        cold.close_session(&session, &key(1), info, |_, _, _| false)
            .is_err()
    );
    assert!(
        cold.close_session(
            &session,
            &key(1),
            close(&[id(2), id(3)], Some(&through)),
            admitted
        )
        .is_err()
    );
    Ok(())
}

fn records(path: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let db = Database::open(path)?;
    let tx = db.begin_read()?;
    let rows = tx.open_table(ROWS)?;
    let mut result = BTreeMap::new();
    for item in rows.iter()? {
        let (key, value) = item?;
        result.insert(key.value().to_owned(), value.value().to_vec());
    }
    Ok(result)
}

#[test]
fn empty_close_changes_only_the_scoped_record_entry_and_retained_tip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.redb");
    let (log, session, _) = setup(&path)?;
    drop(log);
    let before = records(&path)?;
    let log = DocumentLog::open_existing(&path)?;
    let close = log.close_session(&session, &key(1), close(&[id(4)], None), admitted)?;
    drop(log);
    let mut diff = records(&path)?;
    for (key, value) in before {
        assert_eq!(diff.remove(&key), Some(value));
    }
    assert_eq!(diff.len(), 3);
    let suffix = blake3::hash(session.session.as_bytes()).to_hex();
    assert_eq!(
        diff[&format!("{}/session/{suffix}/close", session.doc)],
        serde_json::to_vec(&close.record)?
    );
    assert_eq!(
        diff[&format!("{}/changelog/0000000000000000/{suffix}", session.doc)],
        close.entry.canonical_bytes()?
    );
    assert!(diff.contains_key(&format!("{}/changelog-head", session.doc)));
    Ok(())
}

#[test]
fn empty_close_and_second_session_share_one_chain_and_retry_preserves_original_time() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let (log, first, frame) = setup(&dir.path().join("private.redb"))?;
    let initial = close(&[], None);
    let prior = log.close_session(&first, &key(1), initial, admitted)?;
    assert!(serde_json::to_value(&prior.record)?["opLog"].is_null());
    assert!(matches!(
        prior.entry.signed().refs(),
        [EntryRef::Content(_)]
    ));
    let mut second = first.clone();
    second.session = "beta".into();
    let signed = log.sign(&second, &author(2), &graph("d"), &frame)?;
    let batch = log.accept(&second, &signed, |_| true, |_| Ok(()))?;
    let through = batch.through();
    let participants = [id(2)];
    let mut info = close(&participants, Some(&through));
    assert!(log.close_session(&second, &key(1), info, admitted).is_err());
    assert!(log.session_close(&second, "private")?.is_none());
    info.expected_head = Some(prior.entry.checkpoint()?);
    let last = log.close_session(&second, &key(1), info, admitted)?;
    let operation = *blake3::hash(&signed.header).as_bytes();
    assert_eq!(last.record.op_log, Some(OpLogRange::single(operation)));
    let retry = SessionClose {
        closed_at: 300,
        ..initial
    };
    assert!(log.close_session(&first, &key(1), retry, admitted)? == prior);
    let mut forged = prior.entry.checkpoint()?;
    forged.hash = last.entry.entry_hash()?;
    assert!(
        log.close_session(
            &first,
            &key(1),
            SessionClose {
                expected_head: Some(forged),
                ..retry
            },
            admitted
        )
        .is_err()
    );
    let entries = log.session_changelog(&first.doc, "private")?;
    assert_eq!(entries, [prior.entry, last.entry.clone()]);
    let object = hex::decode(first.doc.split_once('.').context("descriptor")?.1)?;
    verify_chain_to_head(&object, None, &entries, Some(last.entry.checkpoint()?))?;
    Ok(())
}

#[test]
fn wrong_signer_roster_ceiling_times_and_cursor_leave_no_summary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (log, session, frame) = setup(&dir.path().join("private.redb"))?;
    let signed = log.sign(&session, &author(2), &graph("d"), &frame)?;
    let through = log
        .accept(&session, &signed, |_| true, |_| Ok(()))?
        .through();
    let roster = [id(2)];
    let info = close(&roster, Some(&through));
    assert!(
        log.close_session(&session, &key(9), info, |_, _, _| true)
            .is_err()
    );
    for bad in [
        SessionClose {
            opened_at: 201,
            ..info
        },
        SessionClose {
            closed_at: 1 << 53,
            ..info
        },
        SessionClose {
            ceiling: "public",
            ..info
        },
        SessionClose {
            expected_through: None,
            ..info
        },
        close(&[], Some(&through)),
        close(&[id(2), id(2)], Some(&through)),
        close(&[id(2), [0; 32]], Some(&through)),
    ] {
        assert!(
            log.close_session(&session, &key(1), bad, |_, _, _| true)
                .is_err()
        );
    }
    assert!(
        log.close_session(
            &session,
            &key(1),
            close(&[id(2), id(9)], Some(&through)),
            admitted
        )
        .is_err()
    );
    assert!(log.session_close(&session, "private")?.is_none());
    assert!(log.session_changelog(&session.doc, "private")?.is_empty());
    log.close_session(&session, &key(1), info, admitted)?;
    Ok(())
}

#[test]
fn closing_and_accepting_the_next_batch_cannot_both_win() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (log, session, frame) = setup(&dir.path().join("private.redb"))?;
    let proposal = log.sign(&session, &author(2), &graph("d"), &frame)?;
    let start = Barrier::new(2);
    let participants = [id(2)];
    let (sealed, accepted) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            start.wait();
            log.accept(&session, &proposal, |_| true, |_| Ok(()))
        });
        start.wait();
        let sealed = log.close_session(&session, &key(1), close(&participants, None), admitted);
        (sealed, writer.join())
    });
    let accepted = accepted.map_err(|_| anyhow::anyhow!("writer panicked"))?;
    assert_ne!(sealed.is_ok(), accepted.is_ok());
    if let Ok(batch) = accepted {
        log.close_session(
            &session,
            &key(1),
            close(&participants, Some(&batch.through())),
            admitted,
        )?;
    }
    let recorded = log
        .session_close(&session, "private")?
        .context("missing close")?;
    let count = log.batches(&session, "private")?.len();
    assert_eq!(
        recorded.record.op_log.map_or(0, |r| r.count),
        u64::try_from(count)?
    );
    assert_eq!(log.session_changelog(&session.doc, "private")?.len(), 1);
    Ok(())
}

#[test]
fn corruption_and_valid_proxy_signatures_do_not_pass_as_host_closes() -> Result<()> {
    for damage in ["record", "signature", "proxy", "truncate", "earlier-batch"] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("private.redb");
        let (log, session, mut frame) = setup(&path)?;
        let mut through = None;
        for base in [0, 2, 4] {
            frame[2] = base;
            let signed = log.sign(&session, &author(2), &graph("d"), &frame)?;
            through = Some(
                log.accept(&session, &signed, |_| true, |_| Ok(()))?
                    .through(),
            );
        }
        let closed = log.close_session(
            &session,
            &key(1),
            close(&[id(2)], through.as_ref()),
            admitted,
        )?;
        drop(log);
        let db = Database::open(&path)?;
        let tx = db.begin_write()?;
        let mut rows = tx.open_table(ROWS)?;
        let suffix = blake3::hash(session.session.as_bytes()).to_hex();
        let slot = format!("{}/session/{suffix}", session.doc);
        let entry = format!("{}/changelog/0000000000000000/{suffix}", session.doc);
        match damage {
            "proxy" => {
                let original = closed.entry.signed();
                let mut refs = original.refs().to_vec();
                refs.push(EntryRef::OnBehalfOf(id(1)));
                let proxy = SignedEntry::sign(
                    EntryDraft::genesis(original.object_id().to_vec(), ChangeKind::Session, 200)
                        .with_refs(refs),
                    &key(9),
                )?
                .receive(200);
                // Even a valid chain and matching retained tip cannot confer
                // the separately pinned host role on a proxy.
                let head = proxy.checkpoint()?;
                verify_chain_to_head(
                    original.object_id(),
                    None,
                    std::slice::from_ref(&proxy),
                    Some(head),
                )?;
                rows.insert(entry.as_str(), proxy.canonical_bytes()?.as_slice())?;
                let replacement = format!(
                    r#"{{"seq":0,"digest":{}}}"#,
                    serde_json::to_string(head.hash.digest())?
                );
                rows.insert(
                    format!("{}/changelog-head", session.doc).as_str(),
                    replacement.as_bytes(),
                )?;
            }
            "truncate" => {
                rows.remove(entry.as_str())?;
            }
            "record" => {
                let mut changed = closed.record;
                changed.opened_at += 1;
                rows.insert(
                    format!("{slot}/close").as_str(),
                    serde_json::to_vec(&changed)?.as_slice(),
                )?;
            }
            _ => {
                let name = if damage == "signature" {
                    entry
                } else {
                    format!("{slot}/0")
                };
                let mut bytes = rows
                    .get(name.as_str())?
                    .context("fixture")?
                    .value()
                    .to_vec();
                *bytes.last_mut().context("empty fixture")? ^= 1;
                rows.insert(name.as_str(), bytes.as_slice())?;
            }
        }
        drop(rows);
        tx.commit()?;
        drop(db);
        let cold = DocumentLog::open_existing(path)?;
        assert!(cold.session_close(&session, "private").is_err(), "{damage}");
    }
    Ok(())
}
