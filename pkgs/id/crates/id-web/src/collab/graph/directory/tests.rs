use std::net::Ipv4Addr;

use anyhow::Context as _;
use futures::{SinkExt as _, StreamExt as _};
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh::protocol::Router;
use iroh_blobs::{BlobsProtocol, store::mem::MemStore};
use iroh_docs::api::protocol::{AddrInfoOptions, ShareMode};
use iroh_docs::protocol::Docs;
use iroh_gossip::net::Gossip;
use tokio::net::TcpListener;
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message};

use super::*;

fn graph_id(n: u8) -> String {
    format!("content/raw-blake3-256.{}", key_hex([n; 32]))
}

fn opening(key: &SigningKey) -> Session {
    Session {
        doc: graph_id(1),
        session: "controlled-test".to_owned(),
        host: key_hex(key.verifying_key().to_bytes()),
        initial_head: key_hex([2; 32]),
        initial_version: 0,
    }
}

fn live(key: &SigningKey, serial: u64, head: &str) -> Result<Vec<u8>> {
    SignedHint::issue(key, &opening(key), head, &graph_id(3), serial, 100, 1_000)?.wire()
}

#[test]
fn authentication_precedes_order_and_eligibility_is_independent() -> Result<()> {
    let key = SigningKey::from_bytes(&[5; 32]);
    let pin = key.verifying_key().to_bytes();
    let thief = SigningKey::from_bytes(&[7; 32]);
    let session = opening(&key);
    let doc = &session.doc;
    let head = &session.initial_head;
    let wire = live(&key, 12, head)?;
    let mut cache = Directory::default();
    let lookup = |cache: &Directory, who, observation, at| {
        cache.lookup(doc, pin, observation, at, who, Carrier::WebSocket)
    };
    let observed = Some((session.session.as_str(), head.as_str()));
    assert_eq!(
        lookup(&cache, Access::Member, observed, 150),
        Lookup::NotHeld
    );
    assert!(
        cache
            .ingest(doc, pin, &live(&thief, 13, head)?, 150)
            .is_err()
    );
    assert!(cache.ingest(&graph_id(9), pin, &wire, 150).is_err());
    assert!(cache.ingest(doc, pin, &wire, 99).is_err());
    assert!(cache.ingest(doc, pin, &wire, 1_000).is_err());
    assert!(
        cache
            .ingest(doc, pin, &vec![0; MAX_HINT_BYTES + 1], 150)
            .is_err()
    );
    let mut tampered: SignedHint = serde_json::from_slice(&wire)?;
    tampered.hint.serial = 14;
    assert!(cache.ingest(doc, pin, &tampered.wire()?, 150).is_err());
    let mut trailing = wire.clone();
    trailing.push(b' ');
    assert!(cache.ingest(doc, pin, &trailing, 150).is_err());
    assert!(cache.ingest(doc, pin, &wire, 150)?);
    assert!(!cache.ingest(doc, pin, &wire, 151)?);
    assert_eq!(
        lookup(&cache, Access::NotMember, observed, 150),
        Lookup::NotMember
    );
    assert_eq!(
        lookup(&cache, Access::Revoked, observed, 150),
        Lookup::Revoked
    );
    assert_eq!(
        lookup(&cache, Access::Member, None, 150),
        Lookup::HostUnreachable
    );
    assert_eq!(
        lookup(&cache, Access::Member, observed, 1_000),
        Lookup::Stale
    );
    assert_eq!(
        lookup(&cache, Access::Member, Some(("other", head.as_str())), 150),
        Lookup::Stale
    );
    let changed = key_hex([4; 32]);
    assert_eq!(
        lookup(
            &cache,
            Access::Member,
            Some(("controlled-test", changed.as_str())),
            150
        ),
        Lookup::Stale
    );
    assert!(cache.ingest(doc, pin, &live(&key, 11, head)?, 150).is_err());
    assert!(
        cache
            .ingest(doc, pin, &live(&key, 12, &changed)?, 150)
            .is_err()
    );
    assert_eq!(
        lookup(&cache, Access::Member, observed, 150),
        Lookup::Conflict
    );
    let close = SignedHint::close(&key, doc, 13, 151, 200)?.wire()?;
    assert!(cache.ingest(doc, pin, &close, 151)?);
    assert_eq!(lookup(&cache, Access::Member, None, 151), Lookup::NoSession);
    assert_eq!(lookup(&cache, Access::Member, observed, 151), Lookup::Stale);
    assert!(cache.ingest(doc, pin, &wire, 201).is_err());
    assert_eq!(lookup(&cache, Access::Member, None, 201), Lookup::Stale);
    Ok(())
}

#[test]
fn publisher_limits_and_retention_across_expiry() -> Result<()> {
    let key = SigningKey::from_bytes(&[1; 32]);
    let pin = key.verifying_key().to_bytes();
    let mut session = opening(&key);
    let head = &session.initial_head;
    assert!(SignedHint::issue(&key, &session, head, "https://remote", 1, 1, 2).is_err());
    assert!(SignedHint::issue(&key, &session, head, &graph_id(9), 1, 1, MAX_LEASE_MS + 2).is_err());
    session.session = "x".repeat(513);
    assert!(SignedHint::issue(&key, &session, head, &graph_id(9), 1, 1, 2).is_err());
    assert!(SignedHint::close(&key, &session.doc, SAFE_INTEGER + 1, 1, 2).is_err());
    let mut cache = Directory::default();
    for n in 0..MAX_ENTRIES {
        let doc = graph_id(u8::try_from(n)?);
        let hint = SignedHint::close(&key, &doc, 1, 1, 2)?.wire()?;
        assert!(cache.ingest(&doc, pin, &hint, 1)?);
    }
    let extra = format!("content/raw-blake3-256.{}", key_hex(pin));
    let fresh = SignedHint::close(&key, &extra, 2, 2, 2 + MAX_LEASE_MS)?.wire()?;
    assert!(cache.ingest(&extra, pin, &fresh, 2).is_err());
    assert!(cache.ingest(&extra, pin, &fresh, 1 + MAX_LEASE_MS)?);
    Ok(())
}

// A real binary WebSocket frame sent by a loopback-only fixture. Knowing
// the socket address conveys no signing or admission authority.
async fn websocket(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let addr = listener.local_addr()?;
    let send = async {
        let mut socket = accept_async(listener.accept().await?.0).await?;
        socket.send(Message::Binary(bytes.into())).await?;
        Ok::<_, anyhow::Error>(())
    };
    let receive = async {
        let (mut socket, _) = connect_async(format!("ws://{addr}/")).await?;
        let message = socket.next().await.context("missing WebSocket frame")??;
        let Message::Binary(frame) = message else {
            bail!("expected binary hint")
        };
        Ok::<_, anyhow::Error>(frame.to_vec())
    };
    let (_, wire) = tokio::try_join!(send, receive)?;
    Ok(wire)
}

struct Node {
    endpoint: Endpoint,
    docs: Docs,
    store: Store,
    router: Router,
}

async fn node(seed: u8) -> Result<Node> {
    let endpoint = Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?;
    let store: Store = MemStore::new().into();
    let gossip = Gossip::builder().spawn(endpoint.clone());
    let docs = Docs::memory()
        .spawn(endpoint.clone(), store.clone(), gossip.clone())
        .await?;
    let router = Router::builder(endpoint.clone())
        .accept(iroh_blobs::ALPN, BlobsProtocol::new(&store, None))
        .accept(iroh_gossip::net::GOSSIP_ALPN, gossip)
        .accept(iroh_docs::net::ALPN, docs.clone())
        .spawn();
    Ok(Node {
        endpoint,
        docs,
        store,
        router,
    })
}

async fn wait_replica(replica: &Replica<'_>, doc: &str, pin: [u8; 32], wire: &[u8]) -> Result<()> {
    timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(Some(received)) = replica.read(doc, pin).await
                && received == wire
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .context("timed out waiting for signed replica content")?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn websocket_and_read_only_iroh_replica_match_the_live_host() -> Result<()> {
    let publisher = node(6).await?;
    let peer = node(8).await?;
    let key = SigningKey::from_bytes(&[6; 32]);
    let pin = key.verifying_key().to_bytes();
    assert_eq!(publisher.endpoint.id().as_bytes(), &pin);
    let opening = opening(&key);
    let doc = &opening.doc;
    let head = &opening.initial_head;
    let wire = live(&key, 1, head)?;
    let author = publisher.docs.author_default().await?;
    let local = publisher.docs.create().await?;
    let writer = Replica::new(&local, &publisher.store, author);
    assert_eq!(writer.read(doc, pin).await?, None);
    assert!(writer.publish(doc, pin, &wire, 120).await?);
    assert!(!writer.publish(doc, pin, &wire, 120).await?);
    let ws = timeout(IO_BOUND, websocket(wire.clone())).await??;
    assert_eq!(ws, wire);
    let ticket = local
        .share(ShareMode::Read, AddrInfoOptions::RelayAndAddresses)
        .await?;
    let remote = peer.docs.import(ticket).await?;
    let reader = Replica::new(&remote, &peer.store, author);
    wait_replica(&reader, doc, pin, &ws).await?;
    let raw = reader
        .read(doc, pin)
        .await?
        .context("missing remote hint")?;
    let mut directory = Directory::default();
    for (carrier, bytes) in [(Carrier::WebSocket, ws), (Carrier::Iroh, raw)] {
        directory.ingest(doc, pin, &bytes, 120)?;
        let seen = Some((opening.session.as_str(), head.as_str()));
        assert_eq!(
            directory.lookup(doc, pin, seen, 120, Access::Member, carrier),
            Lookup::Found(Target {
                doc: doc.clone(),
                host: pin,
                carrier,
                session: opening.session.clone(),
                head: head.clone(),
                roster: graph_id(3),
            })
        );
        assert_eq!(
            directory.lookup(doc, pin, seen, 120, Access::NotMember, carrier),
            Lookup::NotMember
        );
        let stale = Some((opening.session.as_str(), opening.host.as_str()));
        assert_eq!(
            directory.lookup(doc, pin, stale, 120, Access::Member, carrier),
            Lookup::Stale
        );
    }
    let closure = SignedHint::close(&key, doc, 2, 130, 1_000)?.wire()?;
    assert!(writer.publish(doc, pin, &closure, 150).await?);
    assert!(writer.publish(doc, pin, &wire, 150).await.is_err());
    remote.start_sync(vec![publisher.endpoint.addr()]).await?;
    wait_replica(&reader, doc, pin, &closure).await?;
    let updated = reader.read(doc, pin).await?.context("missing close")?;
    directory.ingest(doc, pin, &updated, 150)?;
    assert_eq!(
        directory.lookup(doc, pin, None, 150, Access::Member, Carrier::Iroh),
        Lookup::NoSession
    );
    peer.router.shutdown().await?;
    publisher.router.shutdown().await?;
    Ok(())
}
