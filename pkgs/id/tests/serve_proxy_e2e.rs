//! End-to-end ciphertext forwarding through the serve-proxy broker — the
//! E2E slice of issue #14918 (decision #5792 invariant 1).
//!
//! Topology on loopback: a client whose UDP is denied reaches the broker
//! over the WebSocket fallback leg; the server's rendezvous leg reaches
//! the broker over a TCP byte-stream leg. The client and server share an
//! end-to-end key the broker never holds and exchange ChaCha20-Poly1305
//! ciphertext in DATA payloads. The broker relays with the production
//! routing path (`route_paired_frame` into a credit-accounted `LiveLeg`,
//! then `flush_live_leg`) and records every payload it handles.
//!
//! Testing oracle: each side decrypts exactly the plaintext sequence the
//! other sent, in order, with no duplicate or missing sequence; no
//! payload the broker handled contains any plaintext; and a broker that
//! alters one ciphertext byte makes the receiver reject that frame.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};
use ed25519_dalek::SigningKey;
use id::serve_proxy::{ErrorReason, Frame, FrameType, MAX_DATA_PAYLOAD};
use id::serve_proxy_broker::{
    ResumeOutcome, SERVE_PROXY_ALPN, ServeProxyProtocol, handle_authenticated_resume,
};
use id::serve_proxy_leg::{
    ByteStreamLeg, PairedLegSide, ServeProxyTransport, WebSocketLeg, establish_websocket_leg_over,
    flush_live_leg, receive_typed_frame, route_paired_frame,
};
use id::serve_proxy_mux::StreamIdMap;
use id::serve_proxy_route::LiveLeg;
use id::serve_proxy_scheduler::StreamPriority;
use id::serve_proxy_session::{ResumeAck, ResumeRequest, SessionRegistry, SessionToken};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, SecretKey};
use tokio::net::{TcpListener, TcpStream};

/// Client-leg stream; the broker maps it to `SERVER_STREAM`.
const CLIENT_STREAM: u32 = 1;
const SERVER_STREAM: u32 = 4;
const POLY1305_TAG: usize = 16;

/// The end-to-end key. Only the two endpoints receive it.
const E2E_KEY: [u8; 32] = [0x42; 32];

#[derive(Clone, Copy)]
enum Direction {
    ClientToServer = 1,
    ServerToClient = 2,
}

fn nonce(direction: Direction, seq: u64) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[0] = direction as u8;
    nonce[4..].copy_from_slice(&seq.to_be_bytes());
    nonce
}

fn seal(direction: Direction, seq: u64, plaintext: &[u8]) -> Vec<u8> {
    ChaCha20Poly1305::new_from_slice(&E2E_KEY)
        .unwrap()
        .encrypt(&Nonce::from(nonce(direction, seq)), plaintext)
        .unwrap()
}

fn open(direction: Direction, seq: u64, ciphertext: &[u8]) -> Option<Vec<u8>> {
    ChaCha20Poly1305::new_from_slice(&E2E_KEY)
        .unwrap()
        .decrypt(&Nonce::from(nonce(direction, seq)), ciphertext)
        .ok()
}

/// Distinctive plaintexts, including one whose ciphertext fills the DATA
/// payload cap exactly.
fn messages(label: &str) -> Vec<Vec<u8>> {
    let mut full = format!("{label}: full-size secret ").into_bytes();
    full.resize(MAX_DATA_PAYLOAD - POLY1305_TAG, b'#');
    vec![
        format!("{label}: SSH-2.0-secret-banner").into_bytes(),
        format!("{label}: password=hunter2 never visible to the broker").into_bytes(),
        full,
        format!("{label}: last line").into_bytes(),
    ]
}

/// What the broker handled, for the oracle.
#[derive(Default)]
struct BrokerTap {
    payloads: Vec<Vec<u8>>,
}

/// Relays `count` frames from `from` to `to` through the production
/// routing path, recording each payload. With `tamper_seq`, flips one
/// payload byte of that DATA frame before routing it.
#[allow(clippy::too_many_arguments)]
async fn relay<A: ServeProxyTransport, B: ServeProxyTransport>(
    from: &mut A,
    from_live: &mut LiveLeg,
    to: &mut B,
    to_live: &mut LiveLeg,
    ids: &StreamIdMap,
    side: PairedLegSide,
    count: usize,
    tamper_seq: Option<u64>,
    tap: &mut BrokerTap,
) {
    for _ in 0..count {
        let mut frame = receive_typed_frame(from).await.unwrap().unwrap();
        if frame.ty == FrameType::Data && Some(frame.seq) == tamper_seq {
            frame.payload[0] ^= 0x01;
        }
        tap.payloads.push(frame.payload.clone());
        route_paired_frame(from_live, to_live, ids, side, frame).unwrap();
        assert_eq!(flush_live_leg(to_live, to).await.unwrap(), 1);
    }
}

/// Sends `plaintexts` as sealed DATA frames on `stream`.
async fn send_sealed<T: ServeProxyTransport>(
    leg: &mut T,
    stream: u32,
    direction: Direction,
    plaintexts: &[Vec<u8>],
) {
    for (index, plaintext) in plaintexts.iter().enumerate() {
        let seq = index as u64 + 1;
        let ciphertext = seal(direction, seq, plaintext);
        assert!(ciphertext.len() <= MAX_DATA_PAYLOAD);
        leg.send_typed_frame(&Frame::data(stream, seq, ciphertext).unwrap())
            .await
            .unwrap();
    }
}

/// Receives `count` DATA frames on `stream` and opens each; `None` marks a
/// frame that failed authentication.
async fn receive_opened<T: ServeProxyTransport>(
    leg: &mut T,
    stream: u32,
    direction: Direction,
    count: usize,
) -> Vec<Option<Vec<u8>>> {
    let mut opened = Vec::with_capacity(count);
    for index in 0..count {
        let frame = receive_typed_frame(leg).await.unwrap().unwrap();
        assert_eq!(frame.ty, FrameType::Data);
        assert_eq!(frame.stream_id, stream);
        assert_eq!(frame.seq, index as u64 + 1, "no duplicate or reorder");
        opened.push(open(direction, frame.seq, &frame.payload));
    }
    opened
}

/// The two broker-side legs and their peers' ends.
struct Topology {
    client: WebSocketLeg<TcpStream>,
    broker_client: WebSocketLeg<TcpStream>,
    server: ByteStreamLeg<TcpStream>,
    broker_server: ByteStreamLeg<TcpStream>,
}

async fn topology() -> Topology {
    // Client leg: WebSocket fallback (UDP and CONNECT unavailable).
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let accept_ws = tokio::spawn(async move {
        let (stream, _) = ws_listener.accept().await.unwrap();
        WebSocketLeg::new(tokio_tungstenite::accept_async(stream).await.unwrap())
    });
    let client = establish_websocket_leg_over(
        TcpStream::connect(ws_addr).await.unwrap(),
        &format!("ws://{ws_addr}/serve-proxy"),
    )
    .await
    .unwrap();
    let broker_client = accept_ws.await.unwrap();

    // Server rendezvous leg: typed frames over a TCP byte stream.
    let rv_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rv_addr = rv_listener.local_addr().unwrap();
    let server = ByteStreamLeg::new(TcpStream::connect(rv_addr).await.unwrap());
    let broker_server = ByteStreamLeg::new(rv_listener.accept().await.unwrap().0);

    Topology {
        client,
        broker_client,
        server,
        broker_server,
    }
}

fn broker_state() -> (LiveLeg, LiveLeg, StreamIdMap) {
    let mut client_live = LiveLeg::new();
    let mut server_live = LiveLeg::new();
    assert!(client_live.open_stream(CLIENT_STREAM, StreamPriority::Interactive));
    assert!(server_live.open_stream(SERVER_STREAM, StreamPriority::Interactive));
    let mut ids = StreamIdMap::default();
    assert!(ids.register(CLIENT_STREAM, SERVER_STREAM));
    (client_live, server_live, ids)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn assert_resume_refused(frame: &Frame) {
    assert_eq!(frame.ty, FrameType::Error);
    assert_eq!(
        frame.error_reason().unwrap(),
        Some(ErrorReason::BrokerRefused)
    );
    assert_eq!(&frame.payload[1..], b"RESUME refused");
}

#[tokio::test]
async fn serve_proxy_e2e_broker_forwards_only_ciphertext_both_ways() {
    let Topology {
        mut client,
        mut broker_client,
        mut server,
        mut broker_server,
    } = topology().await;
    let (mut client_live, mut server_live, ids) = broker_state();
    let mut tap = BrokerTap::default();

    let upstream = messages("client");
    let downstream = messages("server");

    send_sealed(
        &mut client,
        CLIENT_STREAM,
        Direction::ClientToServer,
        &upstream,
    )
    .await;
    relay(
        &mut broker_client,
        &mut client_live,
        &mut broker_server,
        &mut server_live,
        &ids,
        PairedLegSide::Left,
        upstream.len(),
        None,
        &mut tap,
    )
    .await;
    let at_server = receive_opened(
        &mut server,
        SERVER_STREAM,
        Direction::ClientToServer,
        upstream.len(),
    )
    .await;
    assert_eq!(
        at_server,
        upstream.iter().cloned().map(Some).collect::<Vec<_>>()
    );

    send_sealed(
        &mut server,
        SERVER_STREAM,
        Direction::ServerToClient,
        &downstream,
    )
    .await;
    relay(
        &mut broker_server,
        &mut server_live,
        &mut broker_client,
        &mut client_live,
        &ids,
        PairedLegSide::Right,
        downstream.len(),
        None,
        &mut tap,
    )
    .await;
    let at_client = receive_opened(
        &mut client,
        CLIENT_STREAM,
        Direction::ServerToClient,
        downstream.len(),
    )
    .await;
    assert_eq!(
        at_client,
        downstream.iter().cloned().map(Some).collect::<Vec<_>>()
    );

    // The broker handled every frame and never held a plaintext byte run.
    assert_eq!(tap.payloads.len(), upstream.len() + downstream.len());
    assert_eq!(tap.payloads[2].len(), MAX_DATA_PAYLOAD);
    for payload in &tap.payloads {
        for plaintext in upstream.iter().chain(&downstream) {
            // A 16-byte run is enough to rule out a plaintext copy.
            for probe in plaintext.chunks(16).filter(|chunk| chunk.len() == 16) {
                assert!(
                    !contains(payload, probe),
                    "broker-visible payload leaked plaintext"
                );
            }
        }
    }
}

#[tokio::test]
async fn serve_proxy_e2e_receiver_rejects_broker_tampering() {
    let Topology {
        mut client,
        mut broker_client,
        mut server,
        mut broker_server,
    } = topology().await;
    let (mut client_live, mut server_live, ids) = broker_state();
    let mut tap = BrokerTap::default();
    let upstream = messages("client");

    send_sealed(
        &mut client,
        CLIENT_STREAM,
        Direction::ClientToServer,
        &upstream,
    )
    .await;
    relay(
        &mut broker_client,
        &mut client_live,
        &mut broker_server,
        &mut server_live,
        &ids,
        PairedLegSide::Left,
        upstream.len(),
        Some(2),
        &mut tap,
    )
    .await;
    let at_server = receive_opened(
        &mut server,
        SERVER_STREAM,
        Direction::ClientToServer,
        upstream.len(),
    )
    .await;
    assert_eq!(at_server[0].as_deref(), Some(upstream[0].as_slice()));
    assert_eq!(at_server[1], None, "an altered ciphertext must not open");
    assert_eq!(at_server[2].as_deref(), Some(upstream[2].as_slice()));
    assert_eq!(at_server[3].as_deref(), Some(upstream[3].as_slice()));
}

#[test]
fn serve_proxy_e2e_ciphertext_is_bound_to_direction_and_sequence() {
    let sealed = seal(Direction::ClientToServer, 1, b"bound");
    assert_eq!(
        open(Direction::ClientToServer, 1, &sealed).as_deref(),
        Some(&b"bound"[..])
    );
    // A broker replaying a frame under another sequence or reflecting it
    // back the other way cannot get it accepted.
    assert_eq!(open(Direction::ClientToServer, 2, &sealed), None);
    assert_eq!(open(Direction::ServerToClient, 1, &sealed), None);
}

#[tokio::test]
async fn serve_proxy_e2e_live_resume_validates_identity_then_replays_exact_tail() {
    let owner = SigningKey::from_bytes(&[0x31; 32]);
    let intruder = SigningKey::from_bytes(&[0x72; 32]);
    let token = SessionToken::from_bytes([0xa5; 32]);
    let mut sessions = SessionRegistry::new();
    sessions.issue(owner.verifying_key(), token).unwrap();
    let replay = sessions.replay_mut(&token).unwrap();
    assert!(replay.open_stream(3));
    assert!(replay.open_stream(5));
    for (stream_id, seq, payload) in [
        (3, 1, b"interactive-1".as_slice()),
        (3, 2, b"interactive-2".as_slice()),
        (5, 1, b"bulk-1".as_slice()),
        (5, 2, b"bulk-2".as_slice()),
    ] {
        replay
            .record_sent(Frame::data(stream_id, seq, payload.to_vec()).unwrap())
            .unwrap();
    }
    assert!(sessions.mark_dead(&token, Duration::from_secs(10)));

    let (endpoint_io, broker_io) = tokio::io::duplex(64 * 1024);
    let mut endpoint = ByteStreamLeg::new(endpoint_io);
    let mut broker = ByteStreamLeg::new(broker_io);
    let mut live_leg = LiveLeg::new();
    assert!(live_leg.open_stream(3, StreamPriority::Interactive));
    assert!(live_leg.open_stream(5, StreamPriority::Bulk));

    // The authenticated identity is supplied by the accepted leg's auth
    // context. A client cannot choose it in the RESUME payload.
    let stolen = ResumeRequest::sign(token, vec![(3, 1), (5, 0)], &intruder)
        .unwrap()
        .to_frame()
        .unwrap();
    endpoint.send_typed_frame(&stolen).await.unwrap();
    assert_eq!(
        handle_authenticated_resume(
            &mut broker,
            &mut live_leg,
            &mut sessions,
            &intruder.verifying_key(),
            Duration::from_secs(20),
        )
        .await
        .unwrap(),
        ResumeOutcome::Rejected
    );
    assert_resume_refused(&endpoint.recv_typed_frame().await.unwrap().unwrap());

    let mut bad_signature = ResumeRequest::sign(token, vec![(3, 1), (5, 0)], &owner)
        .unwrap()
        .encode();
    *bad_signature.last_mut().unwrap() ^= 1;
    endpoint
        .send_typed_frame(&Frame::new(FrameType::Resume, 0, 0, bad_signature).unwrap())
        .await
        .unwrap();
    assert_eq!(
        handle_authenticated_resume(
            &mut broker,
            &mut live_leg,
            &mut sessions,
            &owner.verifying_key(),
            Duration::from_secs(20),
        )
        .await
        .unwrap(),
        ResumeOutcome::Rejected
    );
    assert_resume_refused(&endpoint.recv_typed_frame().await.unwrap().unwrap());

    let unknown_session = ResumeRequest::sign(
        SessionToken::from_bytes([0x6b; 32]),
        vec![(3, 1), (5, 0)],
        &owner,
    )
    .unwrap()
    .to_frame()
    .unwrap();
    endpoint.send_typed_frame(&unknown_session).await.unwrap();
    assert_eq!(
        handle_authenticated_resume(
            &mut broker,
            &mut live_leg,
            &mut sessions,
            &owner.verifying_key(),
            Duration::from_secs(20),
        )
        .await
        .unwrap(),
        ResumeOutcome::Rejected
    );
    assert_resume_refused(&endpoint.recv_typed_frame().await.unwrap().unwrap());

    let acknowledgement_ahead = ResumeRequest::sign(token, vec![(3, 99), (5, 0)], &owner)
        .unwrap()
        .to_frame()
        .unwrap();
    endpoint
        .send_typed_frame(&acknowledgement_ahead)
        .await
        .unwrap();
    assert_eq!(
        handle_authenticated_resume(
            &mut broker,
            &mut live_leg,
            &mut sessions,
            &owner.verifying_key(),
            Duration::from_secs(20),
        )
        .await
        .unwrap(),
        ResumeOutcome::Rejected
    );
    assert_resume_refused(&endpoint.recv_typed_frame().await.unwrap().unwrap());

    let valid = ResumeRequest::sign(token, vec![(3, 1), (5, 0)], &owner)
        .unwrap()
        .to_frame()
        .unwrap();
    endpoint.send_typed_frame(&valid).await.unwrap();
    assert_eq!(
        handle_authenticated_resume(
            &mut broker,
            &mut live_leg,
            &mut sessions,
            &owner.verifying_key(),
            Duration::from_secs(20),
        )
        .await
        .unwrap(),
        ResumeOutcome::Replayed { frames: 3 }
    );

    let ack = endpoint.recv_typed_frame().await.unwrap().unwrap();
    assert_eq!(ack.ty, FrameType::ResumeAck);
    assert_eq!(
        ResumeAck::from_frame(&ack).unwrap().replay_through(),
        &[(3, 2), (5, 2)]
    );
    let replayed = [
        endpoint.recv_typed_frame().await.unwrap().unwrap(),
        endpoint.recv_typed_frame().await.unwrap().unwrap(),
        endpoint.recv_typed_frame().await.unwrap().unwrap(),
    ];
    assert_eq!(
        replayed
            .iter()
            .map(|frame| (frame.stream_id, frame.seq, frame.payload.as_slice()))
            .collect::<Vec<_>>(),
        vec![
            (3, 2, b"interactive-2".as_slice()),
            (5, 1, b"bulk-1".as_slice()),
            (5, 2, b"bulk-2".as_slice()),
        ]
    );
}

/// The registered `id serve` protocol handler gets its identity from Iroh's
/// authenticated connection, then sends the ACK and exact remaining stream
/// tail on the real loopback listener.
#[tokio::test]
async fn serve_proxy_e2e_id_serve_acceptor_resumes_authenticated_leg() {
    let owner = SigningKey::from_bytes(&[0x31; 32]);
    let intruder = SigningKey::from_bytes(&[0x72; 32]);
    let token = SessionToken::from_bytes([0xa5; 32]);
    let protocol = ServeProxyProtocol::new();
    let now = protocol.now();
    {
        let sessions = protocol.sessions();
        let mut sessions = sessions.lock().await;
        sessions.issue(owner.verifying_key(), token).unwrap();
        assert!(sessions.open_stream(&token, 3, StreamPriority::Interactive));
        assert!(sessions.open_stream(&token, 5, StreamPriority::Bulk));
        let replay = sessions.replay_mut(&token).unwrap();
        replay
            .record_sent(Frame::data(3, 1, b"already delivered".to_vec()).unwrap())
            .unwrap();
        replay
            .record_sent(Frame::data(3, 2, b"interactive replay 1".to_vec()).unwrap())
            .unwrap();
        replay
            .record_sent(Frame::data(3, 3, b"interactive replay 2".to_vec()).unwrap())
            .unwrap();
        replay
            .record_sent(Frame::data(5, 1, b"bulk replay 1".to_vec()).unwrap())
            .unwrap();
        replay
            .record_sent(Frame::data(5, 2, b"bulk replay 2".to_vec()).unwrap())
            .unwrap();
        assert!(sessions.mark_dead(&token, now));
    }

    let server = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&[0x81; 32]))
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let router = Router::builder(server.clone())
        .accept(SERVE_PROXY_ALPN, protocol)
        .spawn();
    let client = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&owner.to_bytes()))
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let intruder_client = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&intruder.to_bytes()))
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap();

    // The request signature and authenticated Iroh peer identity must both
    // match the identity bound to the token. Each refusal leaves the original
    // replay tail available to the final valid RESUME.
    let vector = vec![(3, 1), (5, 0)];
    let wrong_identity = ResumeRequest::sign(token, vector.clone(), &intruder)
        .unwrap()
        .to_frame()
        .unwrap();
    let response = serve_proxy_resume_over_iroh(&intruder_client, &server, wrong_identity, 1).await;
    assert_resume_refused(&response[0]);

    let mut bad_signature = ResumeRequest::sign(token, vector.clone(), &owner)
        .unwrap()
        .encode();
    *bad_signature.last_mut().unwrap() ^= 1;
    let bad_signature = Frame::new(FrameType::Resume, 0, 0, bad_signature).unwrap();
    let response = serve_proxy_resume_over_iroh(&client, &server, bad_signature, 1).await;
    assert_resume_refused(&response[0]);

    let unknown_token = SessionToken::from_bytes([0x6b; 32]);
    let unknown_token = ResumeRequest::sign(unknown_token, vector.clone(), &owner)
        .unwrap()
        .to_frame()
        .unwrap();
    let response = serve_proxy_resume_over_iroh(&client, &server, unknown_token, 1).await;
    assert_resume_refused(&response[0]);

    let ahead = ResumeRequest::sign(token, vec![(3, 99), (5, 0)], &owner)
        .unwrap()
        .to_frame()
        .unwrap();
    let response = serve_proxy_resume_over_iroh(&client, &server, ahead, 1).await;
    assert_resume_refused(&response[0]);

    let valid = ResumeRequest::sign(token, vector, &owner)
        .unwrap()
        .to_frame()
        .unwrap();
    let response = serve_proxy_resume_over_iroh(&client, &server, valid, 5).await;

    let ack = &response[0];
    assert_eq!(ack.ty, FrameType::ResumeAck);
    assert_eq!(
        ResumeAck::from_frame(&ack).unwrap().replay_through(),
        &[(3, 3), (5, 2)]
    );
    let replayed = response[1..]
        .iter()
        .map(|frame| {
            (
                frame.ty,
                frame.stream_id,
                frame.seq,
                frame.payload.as_slice(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        replayed,
        vec![
            (FrameType::Data, 3, 2, b"interactive replay 1".as_slice()),
            (FrameType::Data, 3, 3, b"interactive replay 2".as_slice()),
            (FrameType::Data, 5, 1, b"bulk replay 1".as_slice()),
            (FrameType::Data, 5, 2, b"bulk replay 2".as_slice()),
        ]
    );

    intruder_client.close().await;
    client.close().await;
    router.shutdown().await.unwrap();
}

async fn serve_proxy_resume_over_iroh(
    client: &Endpoint,
    server: &Endpoint,
    request: Frame,
    response_count: usize,
) -> Vec<Frame> {
    let connection = client
        .connect(server.addr(), SERVE_PROXY_ALPN)
        .await
        .unwrap();
    let (send, recv) = connection.open_bi().await.unwrap();
    let mut leg = ByteStreamLeg::new(tokio::io::join(recv, send));
    leg.send_typed_frame(&request).await.unwrap();
    let mut response = Vec::with_capacity(response_count);
    for _ in 0..response_count {
        let frame = tokio::time::timeout(Duration::from_secs(15), leg.recv_typed_frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        response.push(frame);
    }
    response
}
