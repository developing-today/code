//! Oracle: only current, authenticated peers see the canonical cursor.
//! Gossip-only tests start neither a browser nor an edit stream.
use super::*;
use crate::collab::CollabMessage;
use crate::graph::catchup::EndReason;
use crate::graph::presence::{GossipGrant, GossipPeer, cursor, publish};
use iroh::{
    Endpoint,
    address_lookup::MemoryLookup,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_gossip::net::{GOSSIP_ALPN, Gossip};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::time::timeout;

struct Roster {
    policy: Arc<dyn GraphHost>,
    denied: AtomicBool,
}

fn editor(seed: u8) -> [u8; 32] {
    *key(seed).verifying_key().as_bytes()
}

impl GraphHost for Roster {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        match access {
            Access::Open(s, first, _) if s.host == author(4) => first.head == d.origin,
            Access::Read(_, peer) => {
                *peer == editor(10) || (*peer == editor(11) && !self.denied.load(SeqCst))
            }
            other => self.policy.authorize(d, other),
        }
    }

    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.policy.canonical(d, pm)
    }

    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.policy.fold(d, pm, version, frame)
    }
}

fn room(f: &Fixture) -> Result<(Arc<GraphDocument>, Arc<Roster>)> {
    let policy = Arc::new(Roster {
        policy: Arc::new(Policy::new(None)),
        denied: AtomicBool::new(false),
    });
    let document = GraphDocument::open(
        Arc::clone(&f.log),
        policy.clone(),
        f.session.clone(),
        &f.session.initial_head,
        "private",
    )?;
    Ok((Arc::new(document), policy))
}

fn spoof() -> CollabMessage {
    CollabMessage::Cursor {
        client_id: 0,
        head: 2,
        anchor: 1,
        name: Some("forged".to_owned()),
        idle_secs: Some(300),
    }
}

#[tokio::test]
async fn queued_cursors_recheck_source_and_recipient_without_writing() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let (doc, policy) = room(&f)?;
    let path = f.dir.path().join("graph.redb");
    let before = std::fs::read(&path)?;
    let (a, b, c) = (editor(10), editor(11), editor(12));
    let mut events = doc.presence.sockets.subscribe();
    assert!(doc.admit_editor(c).is_err());
    assert!(publish(&doc, c, spoof(), || true).is_err());
    assert!(GossipGrant::rotate(&doc, &[a, c], [7; 32]).is_err());
    assert!(GossipGrant::rotate(&doc, &[a; 33], [8; 32]).is_err());
    doc.admit_editor(a)?;
    doc.admit_editor(b)?;
    assert!(doc.closed_participants().is_err());
    publish(&doc, a, spoof(), || true)?;
    let notice = events.recv().await?;
    assert!(notice.visible(&doc, a).is_none());
    assert!(notice.visible(&doc, c).is_none());
    assert!(matches!(
        notice.visible(&doc, b).and_then(cursor),
        Some(CollabMessage::Cursor {
            head: 2,
            anchor: 1,
            name: None,
            idle_secs: None,
            ..
        })
    ));
    publish(&doc, b, spoof(), || true)?;
    policy.denied.store(true, SeqCst);
    assert!(notice.visible(&doc, b).is_none());
    assert!(events.recv().await?.visible(&doc, a).is_none());
    assert!(publish(&doc, b, spoof(), || true).is_err());
    assert!(cursor(&[0x94, 4, 1, 2, 1]).is_some());
    assert!(cursor(&[0x94, 4, 1, 2, 1, 0]).is_none());
    assert!(cursor(&[0; 513]).is_none());
    for _ in 0..34 {
        publish(&doc, a, spoof(), || true)?;
    }
    assert!(matches!(
        events.recv().await,
        Err(tokio::sync::broadcast::error::RecvError::Lagged(2))
    ));
    doc.end_session(EndReason::Closed)?;
    let mut expected = vec![a, b];
    expected.sort();
    assert_eq!(doc.closed_participants()?, expected);
    assert!(
        std::fs::read(&path)? == before,
        "cursor traffic changed the redb file"
    );
    assert!(f.log.batches(&f.session, "private")?.is_empty());
    assert_eq!(f.view()?.version, 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn gossip_only_cursor_remove_and_revocation() -> Result<()> {
    timeout(Duration::from_secs(28), async {
        let f = Fixture::create("rich", None)?;
        let (doc, policy) = room(&f)?;
        let path = f.dir.path().join("graph.redb");
        let before = std::fs::read(&path)?;
        let lookup = MemoryLookup::new();
        let endpoint = |seed: u8| {
            Ok::<_, anyhow::Error>(Endpoint::builder(presets::Minimal)
                .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
                .clear_ip_transports()
                .bind_addr((Ipv4Addr::LOCALHOST, 0))?
                .address_lookup(lookup.clone())
                .relay_mode(RelayMode::Disabled))
        };
        let a = endpoint(10)?.bind().await?;
        let b = endpoint(11)?.bind().await?;
        lookup.add_endpoint_info(a.addr());
        lookup.add_endpoint_info(b.addr());
        let route = |node: &Endpoint| {
            let gossip = Gossip::builder().spawn(node.clone());
            let router = Router::builder(node.clone()).accept(GOSSIP_ALPN, gossip.clone()).spawn();
            (gossip, router)
        };
        let (ga, ra) = route(&a);
        let (gb, rb) = route(&b);
        let grant = GossipGrant::rotate(&doc, &[editor(10), editor(11)], [2;32])?;
        // Even an outsider given the same session hint cannot subscribe
        // to the private topic or read the classified document.
        let outsider = endpoint(12)?.bind().await?;
        let (gc, rc) = route(&outsider);
        assert!(GossipPeer::join(grant.clone(), &gc, &outsider).await.is_err());
        assert!(doc.subscribe(editor(12)).is_err());
        rc.shutdown().await?;
        let (alice, bob) = tokio::try_join!(
            GossipPeer::join(grant.clone(), &ga, &a),
            GossipPeer::join(grant, &gb, &b),
        )?;
        let mut events = bob.subscribe();
        let mut from_bob = alice.subscribe();
        assert!(alice.send(&insert(0,1,"!")?).await.is_err());
        alice.send(&spoof().encode()).await?;
        let position = events.recv().await?;
        let Some(CollabMessage::Cursor { client_id, head: 2, anchor: 1, name: None, idle_secs: None }) =
            cursor(&position) else { anyhow::bail!("invalid cursor") };
        assert_ne!(client_id, 0);
        alice.send(&[0x92, 6, 0]).await?;
        let removal = events.recv().await?;
        assert_eq!(removal, CollabMessage::CursorRemove { client_id }.encode());
        bob.send(&[0x94, 4, 1, 2, 1]).await?;
        assert!(matches!(cursor(&from_bob.recv().await?), Some(CollabMessage::Cursor { client_id: id, .. }) if id != client_id));
        alice.send(&spoof().encode()).await?;
        policy.denied.store(true, SeqCst);
        assert!(events.recv().await.is_err());
        assert!(alice.send(&spoof().encode()).await.is_err());
        let epoch = GossipGrant::rotate(&doc, &[editor(10)], [3;32])?;
        assert!(GossipPeer::join(epoch.clone(), &gb, &b).await.is_err());
        let replacement = GossipPeer::join(epoch, &ga, &a).await?;
        policy.denied.store(false, SeqCst);
        assert!(bob.send(&spoof().encode()).await.is_err());
        replacement.send(&spoof().encode()).await?;
        doc.end_session(EndReason::HostLost)?;
        assert!(replacement.send(&spoof().encode()).await.is_err());
        assert!(std::fs::read(&path)? == before, "cursor traffic changed the redb file");
        assert!(f.log.batches(&f.session, "private")?.is_empty());
        assert_eq!(f.view()?.version, 0);
        drop((alice,bob,replacement));
        ra.shutdown().await?;
        rb.shutdown().await?;
        // Only the two synthetic, post-verification frames cross the test
        // boundary. Never export a topic, identity, key or editor state.
        if let Some(path) = std::env::var_os("ID_GRAPH_GOSSIP_FRAMES") {
            let out = std::fs::File::create_new(path)?;
            serde_json::to_writer(out, &(position, removal))?;
        }
        Ok::<_,anyhow::Error>(())
    }).await?
}

#[test]
fn live_close_preserves_the_departed_reader_and_allows_only_read_only_replay() -> Result<()> {
    use id_store::collab_graph::SessionClose;
    use id_store::talk_page::verify_chain;

    let f = Fixture::create("rich", None)?;
    let (_, policy) = room(&f)?;
    let session = Session {
        session: "closing".to_owned(),
        host: author(4),
        ..f.session.clone()
    };
    let signer = ed25519_dalek::SigningKey::from_bytes(&[4; 32]);
    let open = || {
        GraphDocument::open(
            Arc::clone(&f.log),
            policy.clone(),
            session.clone(),
            &session.initial_head,
            "private",
        )
    };
    let replay = |viewer| {
        GraphDocument::replay_closed(
            Arc::clone(&f.log),
            policy.clone(),
            session.clone(),
            &session.initial_head,
            "private",
            viewer,
        )
    };
    let doc = open()?;
    // Pause another replay immediately after folding the old, empty range.
    let stale = GraphDocument::restore(
        Arc::clone(&f.log),
        policy.clone(),
        session.clone(),
        &session.initial_head,
        "private",
        None,
    )?;
    let (writer, observer) = (editor(10), editor(11));
    doc.admit_editor(writer)?;
    doc.admit_editor(observer)?;
    publish(&doc, observer, spoof(), || true)?;
    let signed = f
        .log
        .sign(&session, &key(10), &graph(5), &insert(0, 6, "!")?)?;
    let through = doc.accept(&signed)?.through();
    let participants = [writer, observer];
    let close = SessionClose {
        participants: &participants,
        opened_at: 5,
        closed_at: 15,
        ceiling: "private",
        expected_through: Some(&through),
        expected_head: None,
    };
    let authorize = |s: &Session, class: &str, members: &[[u8; 32]]| {
        s == &session && s.host == author(4) && class == "private" && members == participants
    };
    assert!(replay(writer).is_err());
    assert!(doc.record_session_close(&signer, close, authorize).is_err());
    policy.denied.store(true, SeqCst);
    doc.end_session(EndReason::Closed)?;
    let other = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
    assert!(doc.record_session_close(&other, close, authorize).is_err());
    assert!(
        doc.record_session_close(&signer, close, |_, _, _| false)
            .is_err()
    );
    assert!(
        doc.record_session_close(
            &signer,
            SessionClose {
                participants: &[writer],
                ..close
            },
            |_, _, _| true
        )
        .is_err()
    );
    assert!(
        doc.record_session_close(
            &signer,
            SessionClose {
                expected_through: None,
                ..close
            },
            authorize
        )
        .is_err()
    );
    assert!(f.log.session_changelog(&session.doc, "private")?.is_empty());
    let summary = doc.record_session_close(&signer, close, authorize)?;
    assert!(summary == doc.record_session_close(&signer, close, authorize)?);
    assert_eq!(summary.record.op_log.as_ref().map(|r| r.count), Some(1));
    assert_eq!(summary.record.participants.len(), 2);
    assert!(summary.record.participants.contains(&author(11)));
    let entries = f.log.session_changelog(&session.doc, "private")?;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        verify_chain(summary.entry.signed().object_id(), None, &entries)?,
        Some(summary.entry.checkpoint()?)
    );
    assert!(
        stale
            .closed_view(&session.initial_head, "private", writer)
            .is_err()
    );
    assert!(open().is_err());
    assert!(replay(observer).is_err());
    let view = replay(writer)?;
    assert_eq!(view.through.as_ref(), Some(&through));
    assert_eq!(view.pm["content"][0]["content"][0]["text"], "hello!");
    Ok(())
}

#[test]
fn closed_note_replay_requires_the_real_owner_and_an_attested_checkpoint() -> Result<()> {
    use id_store::collab_graph::SessionClose;
    let dir = tempfile::tempdir()?;
    let log = Arc::new(DocumentLog::open(dir.path().join("witnessed.redb"))?);
    let policy = Arc::new(Roster {
        policy: Arc::new(NoteHost {
            editor: Policy::new(None),
            save_checks: AtomicUsize::new(8),
        }),
        denied: AtomicBool::new(false),
    });
    let (owner, other) = (editor(10), editor(11));
    let before = initial("rich");
    let template = Descriptor::new(
        &hex(1),
        "namespace",
        &graph(2),
        "rich",
        &graph(3),
        "private",
    )?;
    let (d, opening) = NoteWitness::create(&key(10), &template, &before, [9; 32])?;
    let origin =
        GraphDocument::create_witnessed(&log, policy.as_ref(), &d, &before, owner, &opening)?;
    let session = Session {
        doc: d.id()?,
        session: "witnessed-close".into(),
        host: author(4),
        initial_head: origin.head.clone(),
        initial_version: 0,
    };
    let open = || {
        GraphDocument::open_witnessed(
            log.clone(),
            policy.clone(),
            session.clone(),
            &origin.head,
            "private",
            owner,
        )
    };
    assert!(
        GraphDocument::open(
            log.clone(),
            policy.clone(),
            session.clone(),
            &origin.head,
            "private",
        )
        .is_err()
    );
    let doc = open()?;
    doc.admit_editor(owner)?;
    let signed = log.sign(&session, &key(10), &graph(5), &insert(0, 6, "!")?)?;
    let through = doc.accept(&signed)?.through();
    let pm = doc.subscribe(owner)?.0.pm;
    let parents = [origin.head.clone()];
    let revision = NoteWitness::revise(&key(10), &d, parents.to_vec(), Some(through.clone()), &pm)?;
    let saved = doc.checkpoint_witnessed(&origin.head, &snapshot_id(&pm)?, &revision)?;
    doc.end_session(EndReason::Closed)?;
    let signer = ed25519_dalek::SigningKey::from_bytes(&[4; 32]);
    doc.record_session_close(
        &signer,
        SessionClose {
            participants: &[owner],
            opened_at: 10,
            closed_at: 20,
            ceiling: "private",
            expected_through: Some(&through),
            expected_head: None,
        },
        |s, class, roster| s == &session && class == "private" && roster == [owner],
    )?;
    assert!(open().is_err());
    let replay = |pin: &str, principal, reader| {
        GraphDocument::replay_closed_witnessed(
            log.clone(),
            policy.clone(),
            session.clone(),
            pin,
            "private",
            principal,
            reader,
        )
    };
    assert!(
        GraphDocument::replay_closed(
            log.clone(),
            policy.clone(),
            session.clone(),
            &saved.head,
            "private",
            owner,
        )
        .is_err()
    );
    assert!(replay(&saved.head, other, other).is_err());
    assert!(replay(&saved.head, owner, other).is_err());
    let verified = replay(&saved.head, owner, owner)?;
    assert_eq!(verified.checkpoint, saved);
    assert_eq!(verified.pm, pm);
    assert_eq!(verified.through, Some(through.clone()));
    let unsigned = hex(7);
    // The unsigned projection is a sibling of the witnessed revision,
    // sharing its operation frontier and the original signed parent.
    log.checkpoint(&session.doc, &unsigned, &parents, Some(through), &pm)?;
    assert!(log.snapshot(&session.doc, &unsigned, "private").is_ok());
    assert!(replay(&unsigned, owner, owner).is_err());
    Ok(())
}
