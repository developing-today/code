//! Real socket pairs scoped to loopback; no external network or relay.
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::{Router, routing::get};
use iroh::endpoint::{RelayMode, presets};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Frame,
};

use super::*;

const LIMIT: Duration = Duration::from_secs(20);

fn target(carrier: Carrier, host: [u8; 32]) -> Target {
    Target {
        carrier,
        host,
        doc: format!("content/raw-blake3-256.{}", "d".repeat(64)),
        session: "oracle".to_owned(),
        head: "a".repeat(64),
        roster: format!("content/raw-blake3-256.{}", "b".repeat(64)),
    }
}

fn corpus() -> Vec<Vec<u8>> {
    let step = json!({"stepType":"replace","from":1,"to":1});
    let mut frames: Vec<_> = [
        CollabMessage::Init {
            version: 0,
            doc: json!({"type":"doc"}),
            mode: "rich".into(),
        },
        CollabMessage::Steps {
            version: 0,
            steps: vec![step.clone()],
            client_id: 7,
        },
        CollabMessage::Update {
            steps: vec![step],
            client_ids: vec![7],
        },
        CollabMessage::Ack { version: 1 },
        CollabMessage::Cursor {
            client_id: 7,
            head: 1,
            anchor: 1,
            name: None,
            idle_secs: None,
        },
        CollabMessage::Error {
            error: "refused".into(),
        },
        CollabMessage::CursorRemove { client_id: 7 },
        CollabMessage::NewVersion {
            hash: "a".repeat(64),
            name: "document".into(),
        },
        CollabMessage::Auth {
            token: "wire-test-only".into(),
        },
        CollabMessage::AuthOk {
            client_id: "test".into(),
            name: None,
            token: None,
        },
        CollabMessage::Checkpoint {
            text: "x".repeat(MAX_FRAME_BYTES - 7),
        },
        CollabMessage::Checkpointed {
            head: "e".repeat(64),
        },
    ]
    .iter()
    .map(CollabMessage::encode)
    .collect();
    // A legal non-minimal version encoding is part of the author's signed
    // bytes. A decode/encode round trip would silently change this payload.
    frames[1].splice(2..3, [0xcc, 0]);
    assert_eq!(frames[10].len(), MAX_FRAME_BYTES);
    frames
}

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn browser(valid: bool, member: Arc<AtomicBool>) -> Result<(Client, Result<LiveCarrier>)> {
    let identities = IdentityStore::new_ephemeral();
    let (token, client) = identities.register(None).await?;
    let pin = IdentityStore::client_author_key(&client.client_id).context("identity")?;
    let target = target(Carrier::WebSocket, identities.author_key());
    let (send, mut receive) = mpsc::channel(1);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let router = Router::new().route(
        "/",
        get(move |upgrade: WebSocketUpgrade| {
            let ids = identities.clone();
            let slot = target.clone();
            let tx = send.clone();
            let allow = Arc::clone(&member);
            async move {
                websocket_upgrade(upgrade).on_upgrade(move |socket| async move {
                    let live =
                        LiveCarrier::authenticate_websocket(socket, &slot, &ids, move |peer| {
                            peer == pin && allow.load(Ordering::SeqCst)
                        })
                        .await;
                    let _ = tx.send(live).await;
                })
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let (mut socket, _) = connect_async(format!("ws://{address}/")).await?;
    let token = if valid { token } else { "forged".to_owned() };
    socket
        .send(Frame::Binary(CollabMessage::Auth { token }.encode().into()))
        .await?;
    let live = receive.recv().await.context("upgrade dropped")?;
    server.abort();
    if let Ok(carrier) = &live {
        assert_eq!(carrier.peer(), pin);
        let Frame::Binary(data) = socket.next().await.context("missing auth reply")?? else {
            bail!("missing binary auth reply");
        };
        assert!(
            matches!(CollabMessage::decode(&data), Some(CollabMessage::AuthOk {
            client_id, token: None, ..
        }) if client_id == client.client_id)
        );
    }
    Ok((socket, live))
}

#[tokio::test]
async fn websocket_requires_real_token_and_live_membership_then_preserves_every_byte() -> Result<()>
{
    timeout(LIMIT, async {
        let member = Arc::new(AtomicBool::new(false));
        assert!(browser(true, Arc::clone(&member)).await?.1.is_err());
        member.store(true, Ordering::SeqCst);
        assert!(browser(false, Arc::clone(&member)).await?.1.is_err());
        let (mut browser, live) = browser(true, Arc::clone(&member)).await?;
        let mut host = live?;
        browser.send(Frame::Text("".into())).await?;
        for frame in corpus() {
            browser.send(Frame::Binary(frame.clone().into())).await?;
            let bytes = host.recv().await?.context("early closure")?;
            assert_eq!(bytes, frame);
            host.send(&bytes).await?;
            let reply = browser.next().await.context("missing echo")??;
            assert_eq!(reply, Frame::Binary(frame.into()));
        }
        member.store(false, Ordering::SeqCst);
        assert!(
            host.send(&CollabMessage::Ack { version: 2 }.encode())
                .await
                .is_err()
        );
        assert_eq!(host.recv().await?, None);
        host.close().await?;
        Ok(())
    })
    .await?
}

#[tokio::test]
async fn websocket_refuses_a_second_value_and_nonempty_text() -> Result<()> {
    timeout(LIMIT, async {
        for frame in [
            Frame::Binary(vec![0x92, 3, 1, 0].into()),
            Frame::Text("not a step".into()),
            Frame::Binary(vec![0x92, 12, 1].into()),
        ] {
            let (mut client, live) = browser(true, Arc::new(AtomicBool::new(true))).await?;
            let mut host = live?;
            client.send(frame).await?;
            assert!(host.recv().await.is_err());
            assert_eq!(host.recv().await?, None);
        }
        Ok(())
    })
    .await?
}

async fn endpoint(seed: u8) -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

fn address(node: &Endpoint) -> EndpointAddr {
    let mut address = EndpointAddr::from(node.id());
    for socket in node.bound_sockets().iter() {
        address.addrs.insert(TransportAddr::Ip(*socket));
    }
    address
}

// Both entry points must refuse ambiguous routing before they dial.
// No DNS, relay service or external network is needed for this oracle.
#[tokio::test]
async fn direct_and_operator_paths_cannot_fall_back_to_one_another() -> Result<()> {
    let host = endpoint(11).await?;
    let guest = endpoint(12).await?;
    let pin = *host.id().as_bytes();
    let route = target(Carrier::Iroh, pin);
    assert!(operator_address(&guest, pin).is_err());
    for url in [OPERATOR_RELAY, "https://unapproved.example.org"] {
        let relayed = EndpointAddr::new(host.id()).with_relay_url(url.parse()?);
        assert!(
            LiveCarrier::connect(&guest, relayed.clone(), &route, |_| true)
                .await
                .is_err()
        );
        let mut mixed = address(&host);
        mixed.addrs.extend(relayed.addrs);
        assert!(
            LiveCarrier::connect(&guest, mixed, &route, |_| true)
                .await
                .is_err()
        );
    }
    Ok(())
}

async fn accept(node: &Endpoint, route: &Target, expected: [u8; 32]) -> Result<LiveCarrier> {
    let incoming = node.accept().await.context("listener stopped")?;
    LiveCarrier::accept(
        incoming.await?,
        route,
        *node.id().as_bytes(),
        expected,
        move |peer| peer == expected,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_quic_preserves_every_frame_and_a_cancelled_receive_does_not_desync() -> Result<()> {
    timeout(LIMIT, async {
        let host = endpoint(4).await?;
        let peer = endpoint(9).await?;
        let local = *host.id().as_bytes();
        let remote = *peer.id().as_bytes();
        let route = target(Carrier::Iroh, local);
        let (authority, mut client) = tokio::try_join!(
            accept(&host, &route, remote),
            LiveCarrier::connect(&peer, address(&host), &route, move |id| id == local),
        )?;
        assert_eq!(client.peer(), local);
        assert_eq!(authority.peer(), remote);
        let (mut read, mut write) = authority.split();
        assert!(
            timeout(Duration::from_millis(5), read.recv())
                .await
                .is_err()
        );
        for frame in corpus() {
            let (_, incoming) = tokio::try_join!(client.send(&frame), read.recv())?;
            assert_eq!(incoming.as_ref(), Some(&frame));
            let (_, echo) = tokio::try_join!(write.send(&frame), client.recv())?;
            assert_eq!(echo.as_ref(), Some(&frame));
        }
        assert!(write.send(&vec![0; MAX_FRAME_BYTES + 1]).await.is_err());
        client.close().await?;
        assert_eq!(read.recv().await?, None);
        assert!(
            write
                .send(&CollabMessage::Ack { version: 0 }.encode())
                .await
                .is_err()
        );
        Ok(())
    })
    .await?
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quic_refuses_wrong_identity_document_and_session_without_directory_fallback() -> Result<()>
{
    timeout(LIMIT, async {
        let host = endpoint(11).await?;
        let peer = endpoint(12).await?;
        let local = *host.id().as_bytes();
        let remote = *peer.id().as_bytes();
        let live = target(Carrier::Iroh, local);
        let wrong = target(Carrier::Iroh, [13; 32]);
        assert!(
            LiveCarrier::connect(&peer, address(&host), &wrong, |_| true)
                .await
                .is_err()
        );
        assert!(
            LiveCarrier::connect(&peer, address(&host), &live, |_| false)
                .await
                .is_err()
        );
        assert!(
            LiveCarrier::connect(&peer, host.id().into(), &live, |_| true)
                .await
                .is_err()
        );
        for changed in ["peer", "document", "session", "head", "roster"] {
            let mut offer = live.clone();
            let mut allowed = remote;
            match changed {
                "peer" => allowed = [13; 32],
                "document" => offer.doc = format!("content/raw-blake3-256.{}", "1".repeat(64)),
                "session" => offer.session.push('x'),
                "head" => offer.head = "f".repeat(64),
                _ => offer.roster = format!("content/raw-blake3-256.{}", "2".repeat(64)),
            }
            let (server, client) = tokio::join!(
                accept(&host, &live, allowed),
                LiveCarrier::connect(&peer, address(&host), &offer, |_| true),
            );
            assert!(server.is_err(), "unexpected grant for {changed}");
            assert!(client.is_err(), "unexpected connection for {changed}");
        }
        Ok(())
    })
    .await?
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupted_or_oversize_quic_frames_end_only_that_transport() -> Result<()> {
    timeout(LIMIT, async {
        let host = endpoint(17).await?;
        let peer = endpoint(18).await?;
        let route = target(Carrier::Iroh, *host.id().as_bytes());
        for prefix in [
            vec![0, 0],                // truncated envelope
            vec![0, 0, 0, 3, 0x92, 3], // missing the last ack byte
            vec![0, 0x10, 0, 1],       // 1 MiB + 1, with no body
        ] {
            let (mut server, mut client) = tokio::try_join!(
                accept(&host, &route, *peer.id().as_bytes()),
                LiveCarrier::connect(&peer, address(&host), &route, |_| true),
            )?;
            // Write below the safe sender to emulate an interrupted peer.
            let Some(Output::Peer(tx)) = client.writer.output.as_mut() else {
                bail!("expected QUIC");
            };
            tx.write_all(&prefix).await?;
            client.close().await?;
            assert!(server.recv().await.is_err());
            assert_eq!(server.recv().await?, None);
            assert!(server.send(&[0x92, 3, 1]).await.is_err());
        }
        // A new authorized stream starts on a clean frame boundary.
        let (mut server, mut client) = tokio::try_join!(
            accept(&host, &route, *peer.id().as_bytes()),
            LiveCarrier::connect(&peer, address(&host), &route, |_| true),
        )?;
        client.send(&[0x92, 3, 1]).await?;
        assert_eq!(server.recv().await?, Some(vec![0x92, 3, 1]));
        Ok(())
    })
    .await?
}
