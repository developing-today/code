//! Oracle: only current, authenticated peers see the canonical cursor.
//! Gossip-only tests start neither a browser nor an edit stream.
use super::*;
use crate::collab::CollabMessage;
use crate::graph::presence::{GossipGrant, GossipPeer, cursor, publish};
use crate::graph::catchup::EndReason;
use iroh::{Endpoint, address_lookup::MemoryLookup, endpoint::{presets, RelayMode}, protocol::Router};
use iroh_gossip::net::{GOSSIP_ALPN, Gossip};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::time::timeout;

struct Roster {
    policy: Policy,
    denied: AtomicBool,
}

fn editor(seed: u8) -> [u8;32] {
    *key(seed).verifying_key().as_bytes()
}

impl GraphHost for Roster {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        match access {
            Access::Read(_, peer) => *peer == editor(10)
                || (*peer == editor(11) && !self.denied.load(SeqCst)),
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
    let policy = Arc::new(Roster { policy: Policy::new(None), denied: AtomicBool::new(false) });
    let document = GraphDocument::open(
        Arc::clone(&f.log), policy.clone(), f.session.clone(), &f.session.initial_head, "private",
    )?;
    Ok((Arc::new(document), policy))
}

fn spoof() -> CollabMessage {
    CollabMessage::Cursor {
        client_id: 0, head: 2, anchor: 1, name: Some("forged".to_owned()), idle_secs: Some(300),
    }
}

#[tokio::test]
async fn queued_cursors_recheck_source_and_recipient_without_writing() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let (doc, policy) = room(&f)?;
    let (a,b,c) = (editor(10), editor(11), editor(12));
    let mut events = doc.presence.sockets.subscribe();
    assert!(doc.admit_editor(c).is_err());
    assert!(publish(&doc, c, spoof(), || true).is_err());
    assert!(GossipGrant::rotate(&doc, &[a,c], [7;32]).is_err());
    assert!(GossipGrant::rotate(&doc, &[a;33], [8;32]).is_err());
    doc.admit_editor(a)?;
    doc.admit_editor(b)?;
    assert!(doc.closed_participants().is_err());
    publish(&doc, a, spoof(), || true)?;
    let notice = events.recv().await?;
    assert!(notice.visible(&doc, a).is_none());
    assert!(notice.visible(&doc, c).is_none());
    assert!(matches!(notice.visible(&doc, b).and_then(cursor),
        Some(CollabMessage::Cursor { head: 2, anchor: 1, name: None, idle_secs: None, .. })));
    publish(&doc, b, spoof(), || true)?;
    policy.denied.store(true, SeqCst);
    assert!(notice.visible(&doc, b).is_none());
    assert!(events.recv().await?.visible(&doc, a).is_none());
    assert!(publish(&doc, b, spoof(), || true).is_err());
    assert!(cursor(&[0x94,4,1,2,1]).is_some());
    assert!(cursor(&[0x94,4,1,2,1,0]).is_none());
    assert!(cursor(&[0;513]).is_none());
    for _ in 0..34 {
        publish(&doc, a, spoof(), || true)?;
    }
    assert!(matches!(events.recv().await, Err(tokio::sync::broadcast::error::RecvError::Lagged(2))));
    doc.end_session(EndReason::Closed)?;
    let mut expected = vec![a,b];
    expected.sort();
    assert_eq!(doc.closed_participants()?, expected);
    assert!(f.log.batches(&f.session, "private")?.is_empty());
    assert_eq!(f.view()?.version, 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn gossip_only_cursor_remove_and_revocation() -> Result<()> {
    timeout(Duration::from_secs(28), async {
        let f = Fixture::create("rich", None)?;
        let (doc, policy) = room(&f)?;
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
        let (alice, bob) = tokio::try_join!(
            GossipPeer::join(grant.clone(), &ga, &a),
            GossipPeer::join(grant, &gb, &b),
        )?;
        let mut events = bob.subscribe();
        let mut from_bob = alice.subscribe();
        assert!(alice.send(&insert(0,1,"!")?).await.is_err());
        alice.send(&spoof().encode()).await?;
        let Some(CollabMessage::Cursor { client_id, head: 2, anchor: 1, name: None, idle_secs: None }) =
            cursor(&events.recv().await?) else { anyhow::bail!("invalid cursor") };
        assert_ne!(client_id, 0);
        alice.send(&[0x92, 6, 0]).await?;
        assert_eq!(events.recv().await?, CollabMessage::CursorRemove { client_id }.encode());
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
        assert!(f.log.batches(&f.session, "private")?.is_empty());
        assert_eq!(f.view()?.version, 0);
        drop((alice,bob,replacement));
        ra.shutdown().await?;
        rb.shutdown().await?;
        Ok::<_,anyhow::Error>(())
    }).await?
}
