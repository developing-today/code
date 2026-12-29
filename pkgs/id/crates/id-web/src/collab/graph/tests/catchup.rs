use std::time::Duration;

use super::super::catchup::{EndReason, Resume};
use super::*;
use anyhow::Context as _;
use tokio::time::timeout;

fn edit(f: &Fixture, version: u64) -> Result<(Batch, SignedBatch)> {
    let signer = if version % 2 == 0 { 10 } else { 11 };
    let signed = f.sign(signer, &insert(version, 1, "a")?)?;
    Ok((f.document.accept(&signed)?, signed))
}

// Oracle: only the current authenticated host, descriptor, session and
// accepted operation may select a snapshot, even across a racing write.
#[test]
fn routed_join_rechecks_the_live_position_before_releasing_a_snapshot() -> Result<()> {
    use super::super::directory::{Carrier, Target};
    let f = Fixture::create("rich", None)?;
    let mut route = Target {
        doc: f.session.doc.clone(),
        host: [4; 32],
        session: f.session.session.clone(),
        head: f.session.initial_head.clone(),
        carrier: Carrier::WebSocket,
        roster: graph(10),
    };
    let admit = |target: &Target| {
        f.document
            .catch_up_routed(VIEWER, None, target)
            .map(|cursor| cursor.start().end)
    };
    assert_eq!(admit(&route)?, 0);
    assert!(f.document.catch_up_routed([2; 32], None, &route).is_err());
    let (batch, _) = edit(&f, 0)?;
    assert!(admit(&route).is_err());
    route.head = batch.operation;
    route.carrier = Carrier::Iroh;
    assert_eq!(admit(&route)?, 1);
    assert!(
        admit(&Target {
            doc: graph(9),
            ..route.clone()
        })
        .is_err()
    );
    assert!(
        admit(&Target {
            session: "other".into(),
            ..route.clone()
        })
        .is_err()
    );
    assert!(
        admit(&Target {
            host: [9; 32],
            ..route.clone()
        })
        .is_err()
    );
    f.policy.live.store(false, SeqCst);
    assert!(admit(&route).is_err());
    Ok(())
}

#[tokio::test]
async fn lost_page_racing_writes_and_live_cutover_are_exact() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let mut committed = Vec::new();
    for version in 0..36 {
        committed.push(edit(&f, version)?);
    }
    let mut join = f.document.catch_up(VIEWER, None)?;
    let first = join.start();
    assert_eq!((first.start, first.end), (0, 36));
    assert_eq!(
        first.bytes.as_ref(),
        Some(&snapshot_bytes(&initial("rich"))?)
    );
    assert_eq!(first.through, None);
    let snapshot = first.snapshot.clone();
    let page = join.next_page()?.context("first page")?;
    assert_eq!((page.start, page.end, page.batches.len()), (0, 32, 32));
    for (item, (batch, signed)) in page.batches.iter().zip(&committed) {
        assert_eq!((&item.batch, &item.signed), (batch, signed));
    }
    assert!(join.into_live().is_err());
    // Only the first 30 operations were applied before the link failed.
    let cursor = page.batches[29].batch.through();
    let mut rejoin = f.document.catch_up(
        VIEWER,
        Some(Resume {
            snapshot: &snapshot,
            through: Some(&cursor),
        }),
    )?;
    let start = rejoin.start();
    assert!(serde_json::to_value(start)?.get("bytes").is_none());
    assert_eq!(start.through.as_ref(), Some(&cursor));
    assert_eq!((start.start, start.end), (30, 36));
    let page = rejoin.next_page()?.context("resume page")?;
    assert_eq!((page.start, page.end, page.batches.len()), (30, 36, 6));
    for (item, (batch, signed)) in page.batches.iter().zip(&committed[30..]) {
        assert_eq!((&item.batch, &item.signed), (batch, signed));
    }
    let (raced, signed) = edit(&f, 36)?;
    let extra = rejoin.next_page()?.context("racing write")?;
    assert_eq!((extra.start, extra.end, extra.batches.len()), (36, 37, 1));
    assert_eq!(extra.batches[0].batch, raced);
    assert_eq!(extra.batches[0].signed, signed);
    assert!(rejoin.next_page()?.is_none());
    // An accept before the consumer takes the Reader is still visible.
    let (live, signed) = edit(&f, 37)?;
    let mut reader = rejoin.into_live()?;
    let update = timeout(Duration::from_secs(2), reader.recv()).await??;
    assert_eq!(update.batch, live);
    assert_eq!(update.signed, signed);
    assert_eq!(update.batch.previous_batch, Some(raced.operation));
    Ok(())
}

#[test]
fn resume_verifies_signed_bounds_session_and_reader_on_each_page() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let origin = f.view()?.checkpoint;
    let (first, _) = edit(&f, 0)?;
    let (second, _) = edit(&f, 1)?;
    let view = f.view()?;
    let checkpoint = f
        .document
        .checkpoint(&origin.head, &hex(6), &snapshot_id(&view.pm)?)?;
    let (third, _) = edit(&f, 2)?;
    let mut cold = f.document.catch_up(VIEWER, None)?;
    assert_eq!((cold.start().start, cold.start().end), (2, 3));
    assert_eq!(
        cold.start().bytes.as_ref(),
        Some(&snapshot_bytes(&view.pm)?)
    );
    assert_eq!(cold.start().through, Some(second.through()));
    let missing = cold.next_page()?.context("uncheckpointed edit")?;
    assert_eq!(missing.batches.len(), 1);
    assert_eq!(missing.batches[0].batch, third);
    let denied = |snapshot: &Snapshot, through: Option<&Through>| {
        f.document
            .catch_up(VIEWER, Some(Resume { snapshot, through }))
            .is_err()
    };
    assert!(denied(&checkpoint, None));
    assert!(denied(&checkpoint, Some(&first.through())));
    let mut forged = checkpoint.clone();
    forged.snapshot = graph(60);
    assert!(denied(&forged, Some(&second.through())));
    let good = third.through();
    for bad in [
        Through {
            sequence: u64::MAX,
            ..good.clone()
        },
        Through {
            operation: hex(7),
            ..good.clone()
        },
        Through {
            version: 0,
            ..good.clone()
        },
        Through {
            session: "other".into(),
            ..good.clone()
        },
    ] {
        assert!(denied(&origin, Some(&bad)));
    }
    let raw = |session: &Session, ceiling, limit, tip: &Through| {
        f.log
            .batch_range(session, ceiling, None, Some(tip), limit, |_| true)
    };
    assert!(raw(&f.session, "public", 1, &good).is_err());
    assert!(raw(&f.session, "private", 33, &good).is_err());
    assert!(raw(&f.session, "private", 1, &first.through()).is_err());
    let mismatch = Session {
        initial_version: 1,
        ..f.session.clone()
    };
    assert!(raw(&mismatch, "private", 1, &good).is_err());
    assert_eq!(raw(&f.session, "private", 1, &good)?.len(), 1);
    assert!(f.document.catch_up([2; 32], None).is_err());
    let mut stream = f.document.catch_up(VIEWER, None)?;
    f.policy.live.store(false, SeqCst);
    assert!(stream.next_page().is_err());
    f.policy.live.store(true, SeqCst);
    assert!(stream.next_page().is_err());
    let mut stream = f.document.catch_up(
        VIEWER,
        Some(Resume {
            snapshot: &origin,
            through: None,
        }),
    )?;
    f.policy.historical.store(false, SeqCst);
    assert!(stream.next_page().is_err());
    assert!(denied(&origin, Some(&good)));
    Ok(())
}

#[tokio::test]
async fn host_loss_wakes_waiters_and_preserves_committed_fold() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let (batch, _) = edit(&f, 0)?;
    let before = f.view()?;
    let mut join = f.document.catch_up(
        VIEWER,
        Some(Resume {
            snapshot: &before.checkpoint,
            through: before.through.as_ref(),
        }),
    )?;
    assert!(join.next_page()?.is_none());
    let mut reader = join.into_live()?;
    let mut blocked = f.document.catch_up(VIEWER, None)?;
    let (result, ended) = tokio::join!(timeout(Duration::from_secs(2), reader.recv()), async {
        tokio::task::yield_now().await;
        f.document.end_session(EndReason::HostLost)
    },);
    ended?;
    assert!(result?.is_err());
    assert_eq!(f.document.end_reason(), Some(EndReason::HostLost));
    f.document.end_session(EndReason::HostLost)?;
    assert!(f.document.end_session(EndReason::Closed).is_err());
    assert!(blocked.next_page().is_err());
    assert!(f.document.subscribe(VIEWER).is_err());
    assert!(f.document.catch_up(VIEWER, None).is_err());
    assert!(edit(&f, 1).is_err());
    assert_eq!(f.log.batches(&f.session, "private")?.len(), 1);
    let replay = GraphDocument::open(
        Arc::clone(&f.log),
        f.policy.clone(),
        f.session.clone(),
        &before.checkpoint.head,
        "private",
    )?;
    let restored = replay.subscribe(VIEWER)?.0;
    assert_eq!(restored.through, Some(batch.through()));
    assert_eq!(restored.pm, before.pm);
    replay.end_session(EndReason::Closed)?;
    assert_eq!(replay.end_reason(), Some(EndReason::Closed));
    Ok(())
}

#[test]
fn older_verified_note_pin_survives_restart_but_projection_only_pin_does_not() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("owner.redb");
    let log = Arc::new(DocumentLog::open(&path)?);
    let signer = key(10);
    let owner = *signer.verifying_key().as_bytes();
    let host = Arc::new(NoteHost {
        editor: Policy::new(std::env::var_os("ID_PM_FOLD_CLI").map(PathBuf::from)),
        save_checks: AtomicUsize::new(20),
    });
    let template = Descriptor::new(
        &hex(1),
        "namespace",
        &graph(2),
        "rich",
        &graph(3),
        "private",
    )?;
    let pm = initial("rich");
    let (descriptor, create) = NoteWitness::create(&signer, &template, &pm, [7; 32])?;
    let origin =
        GraphDocument::create_witnessed(&log, host.as_ref(), &descriptor, &pm, owner, &create)?;
    let session = Session {
        doc: descriptor.id()?,
        session: "signed".into(),
        host: hex(4),
        initial_head: origin.head.clone(),
        initial_version: 0,
    };
    let document = GraphDocument::open_witnessed(
        Arc::clone(&log),
        host.clone(),
        session.clone(),
        &origin.head,
        "private",
        owner,
    )?;
    let save = |version, text| -> Result<Snapshot> {
        let signed = log.sign(&session, &signer, &graph(5), &insert(version, 1, text)?)?;
        document.accept(&signed)?;
        let view = document.subscribe(owner)?.0;
        let witness = NoteWitness::revise(
            &signer,
            &descriptor,
            vec![view.checkpoint.head.clone()],
            view.through.clone(),
            &view.pm,
        )?;
        document.checkpoint_witnessed(&view.checkpoint.head, &snapshot_id(&view.pm)?, &witness)
    };
    let first = save(0, "a")?;
    let second = save(1, "b")?;
    drop(document);
    drop(log);
    let log = Arc::new(DocumentLog::open_existing(&path)?);
    let restored = GraphDocument::open_witnessed(
        Arc::clone(&log),
        host,
        session.clone(),
        &second.head,
        "private",
        owner,
    )?;
    assert!(restored.catch_up([3; 32], None).is_err());
    let mut stream = restored.catch_up(
        owner,
        Some(Resume {
            snapshot: &first,
            through: first.through.as_ref(),
        }),
    )?;
    assert_eq!((stream.start().start, stream.start().end), (1, 2));
    assert!(stream.start().bytes.is_none());
    let page = stream.next_page()?.context("missing second edit")?;
    assert_eq!(page.batches.len(), 1);
    assert_eq!(Some(page.batches[0].batch.through()), second.through);
    assert!(stream.next_page()?.is_none());
    let unverified = log.checkpoint(
        &session.doc,
        &hex(9),
        &[origin.head],
        first.through.clone(),
        &pm,
    )?;
    assert!(
        restored
            .catch_up(
                owner,
                Some(Resume {
                    snapshot: &unverified,
                    through: first.through.as_ref(),
                })
            )
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn lag_requires_rejoin_at_last_applied_position() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let mut join = f.document.catch_up(VIEWER, None)?;
    let initial = join.start().snapshot.clone();
    assert!(join.next_page()?.is_none());
    let mut live = join.into_live()?;
    let (batch, _) = edit(&f, 0)?;
    assert_eq!(live.recv().await?.batch, batch);
    for version in 1..=17 {
        edit(&f, version)?;
    }
    assert!(live.recv().await.is_err());
    assert!(live.recv().await.is_err());
    let mut recovered = f.document.catch_up(
        VIEWER,
        Some(Resume {
            snapshot: &initial,
            through: Some(&batch.through()),
        }),
    )?;
    let page = recovered.next_page()?.context("lost messages")?;
    assert_eq!((page.start, page.end, page.batches.len()), (1, 18, 17));
    assert_eq!(page.batches[0].batch.previous_batch, Some(batch.operation));
    assert!(recovered.next_page()?.is_none());
    f.policy.live.store(false, SeqCst);
    assert!(recovered.into_live().is_err());
    Ok(())
}
