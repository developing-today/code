//! Iroh transport for friend envelopes (`/id-envelope/1`) and signed artifacts
//! (`/id-artifact-push/1`).
//!
//! One bidirectional stream carries one payload: the sender writes a frame
//! holding the payload's JSON, and the receiver answers with a frame holding a
//! [`Reply`]. The payload's signature is what makes it trusted, not the iroh
//! node that delivered it.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};

use id_core::Refusal;
use id_core::boundary_surfaces::FrameworkOutcome;
use id_core::connectivity::connect;

use crate::canonical_envelope::{
    AdmissionError, Admitted, IngressConsumer, IngressError, IngressOutcome, JournalBufferError,
    TransportIngress,
};
use crate::envelope::Envelope;
use crate::envelope_outbox::Outcome;
use crate::host::{Availability, EnvelopeReceived, SessionHost};
use id_core::frames::{read_frame, write_frame};

/// ALPN for friend envelopes. Within version 1 fields may be added; removing or
/// changing one needs `/id-envelope/2`.
pub const ENVELOPE_ALPN: &[u8] = b"/id-envelope/1";

const TIMEOUT: Duration = Duration::from_secs(30);

/// The answer to one frame. `Refused` will never succeed; `Retry` may.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reply {
    /// The frame was applied.
    Applied,
    /// The frame was already applied.
    Duplicate,
    /// The frame is invalid and must not be sent again.
    Refused {
        /// Why it was refused.
        message: String,
    },
    /// The frame could not be applied now but may be later.
    Retry {
        /// Why it could not be applied now.
        message: String,
    },
}

/// Converts one ID-ENV carrier unit into the reply used by a live transport.
///
/// A buffered journal gap and a full waiting buffer are retryable. Fresh
/// admissions are acknowledged as applied only after `TransportIngress` has
/// synchronously routed them to its consumer; redeliveries containing only
/// duplicates receive the duplicate acknowledgement. All other ingress errors
/// are deterministic refusals.
pub fn reply_for_id_env_ingress<C: IngressConsumer>(
    ingress: &mut TransportIngress<C>,
    unit: &[u8],
    now_ms: u64,
    revoked: impl Fn(&[u8; 32]) -> bool,
) -> Reply {
    match ingress.receive_callback(unit, now_ms, revoked) {
        Ok(IngressOutcome::Admitted(verdicts)) if verdicts.contains(&Admitted::Fresh) => {
            Reply::Applied
        }
        Ok(IngressOutcome::Admitted(verdicts)) if !verdicts.is_empty() => Reply::Duplicate,
        Ok(IngressOutcome::Admitted(_)) => Reply::Retry {
            message: "ID-ENV ingress admitted no envelopes".to_owned(),
        },
        Ok(IngressOutcome::Buffered { waiting }) => Reply::Retry {
            message: format!("ID-ENV journal gap buffered ({waiting} waiting)"),
        },
        Err(IngressError::JournalBuffer(JournalBufferError::Full { limit })) => Reply::Retry {
            message: format!("ID-ENV journal waiting buffer is full (limit {limit})"),
        },
        Err(IngressError::Admission(AdmissionError::JournalGap { expected, received })) => {
            Reply::Retry {
                message: format!("ID-ENV journal gap: expected {expected}, received {received}"),
            }
        }
        Err(error) => Reply::Refused {
            message: format!("ID-ENV ingress refused: {error}"),
        },
    }
}

/// The server's shared boundary evaluator for direct envelope ingress and
/// world-session outbox delivery. The envelope author is the subject and its
/// audience is the world scope when one is available.
pub trait EnvelopeBoundaryGate: Send + Sync + std::fmt::Debug {
    /// Evaluate the bridge/federation boundary for an envelope subject.
    fn check_envelope(&self, subject: &str, world: Option<&str>) -> FrameworkOutcome;
}

/// Sends `envelope` to the node at `target`, and says whether it is done.
pub async fn deliver(
    endpoint: &Endpoint,
    target: impl Into<EndpointAddr>,
    envelope: &Envelope,
) -> Outcome {
    let json = match serde_json::to_vec(envelope) {
        Ok(json) => json,
        Err(error) => return Outcome::Refused(format!("envelope does not encode: {error}")),
    };
    send(endpoint, ENVELOPE_ALPN, target.into(), &json).await
}

/// Sends one frame on `alpn` to `target`, and says whether the peer took it.
/// The whole delivery, address lookup included, must finish within [`TIMEOUT`].
pub async fn send(endpoint: &Endpoint, alpn: &[u8], target: EndpointAddr, json: &[u8]) -> Outcome {
    send_within(endpoint, alpn, target, json, TIMEOUT).await
}

/// [`send`] with `limit` on the whole delivery.
pub async fn send_within(
    endpoint: &Endpoint,
    alpn: &[u8],
    target: EndpointAddr,
    json: &[u8],
    limit: Duration,
) -> Outcome {
    match tokio::time::timeout(limit, exchange(endpoint, alpn, target, json)).await {
        Ok(Ok(Reply::Applied | Reply::Duplicate)) => Outcome::Delivered,
        Ok(Ok(Reply::Refused { message })) => Outcome::Refused(message),
        Ok(Ok(Reply::Retry { message })) => Outcome::Retry(message),
        Ok(Err(error)) => Outcome::Retry(format!("{error:#}")),
        Err(_) => Outcome::Retry("delivery timed out".to_owned()),
    }
}

async fn exchange(
    endpoint: &Endpoint,
    alpn: &[u8],
    target: EndpointAddr,
    json: &[u8],
) -> Result<Reply> {
    let conn = connect(endpoint, target, alpn)
        .await
        .context("connecting to the recipient's server")?;
    let reply = async {
        let (mut send, mut recv) = conn.open_bi().await.context("opening a stream")?;
        write_frame(&mut send, json).await?;
        send.finish().context("finishing the request")?;
        let frame = read_frame(&mut recv).await?.context("no reply")?;
        crate::checked_json::from_slice_unique::<Reply>(&frame).context("malformed reply")
    }
    .await;
    conn.close(0_u32.into(), b"done");
    reply
}

/// Accepts friend envelopes over Iroh. Register with
/// `Router::builder(..).accept(ENVELOPE_ALPN, EnvelopeProtocol::new(hub))`.
#[derive(Clone, Debug)]
pub struct EnvelopeProtocol<H> {
    hub: H,
    boundary_gate: Option<Arc<dyn EnvelopeBoundaryGate>>,
}

impl<H: SessionHost> EnvelopeProtocol<H> {
    /// Serve the friend envelopes of every world in `hub`.
    #[must_use]
    pub const fn new(hub: H) -> Self {
        Self {
            hub,
            boundary_gate: None,
        }
    }

    /// Install the server's shared boundary evaluator for direct ingress.
    #[must_use]
    pub fn with_boundary_gate(mut self, gate: Arc<dyn EnvelopeBoundaryGate>) -> Self {
        self.boundary_gate = Some(gate);
        self
    }
}

impl<H: SessionHost> ProtocolHandler for EnvelopeProtocol<H> {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let hub = self.hub.clone();
        let boundary_gate = self.boundary_gate.clone();
        answer_frames(&conn, move |body| {
            let hub = hub.clone();
            let boundary_gate = boundary_gate.clone();
            async move { receive_with_boundary_gate(&hub, boundary_gate.as_deref(), &body).await }
        })
        .await
    }
}

/// Answers frames sequentially on `conn` with the [`Reply`] `receive` gives it.
/// Each stream is bounded by [`TIMEOUT`]; a timed-out stream is reset and the
/// accept loop advances to the next stream.
pub async fn answer_frames<F, Fut>(conn: &Connection, receive: F) -> Result<(), AcceptError>
where
    F: Fn(Vec<u8>) -> Fut,
    Fut: Future<Output = Reply> + Send,
{
    answer_frames_within(conn, receive, TIMEOUT).await
}

async fn answer_frames_within<F, Fut>(
    conn: &Connection,
    receive: F,
    deadline: Duration,
) -> Result<(), AcceptError>
where
    F: Fn(Vec<u8>) -> Fut,
    Fut: Future<Output = Reply> + Send,
{
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let timed_out = tokio::time::timeout(deadline, async {
            let reply = match read_frame(&mut recv).await {
                Ok(Some(body)) => receive(body).await,
                Ok(None) => return,
                Err(error) => Reply::Refused {
                    message: format!("{error:#}"),
                },
            };
            let Ok(json) = serde_json::to_vec(&reply) else {
                return;
            };
            if write_frame(&mut send, &json).await.is_ok() {
                let _ = send.finish();
            }
        })
        .await
        .is_err();
        if timed_out {
            // `read_frame` is not cancel-safe. Abandon both halves rather
            // than attempting to reuse a partially consumed stream.
            let _ = send.reset(0_u32.into());
            let _ = recv.stop(0_u32.into());
        }
    }
    Ok(())
}

#[cfg(test)]
async fn receive<H: SessionHost>(hub: &H, body: &[u8]) -> Reply {
    receive_with_boundary_gate(hub, None, body).await
}

async fn receive_with_boundary_gate<H: SessionHost>(
    hub: &H,
    boundary_gate: Option<&dyn EnvelopeBoundaryGate>,
    body: &[u8],
) -> Reply {
    let envelope: Envelope = match crate::checked_json::from_slice_unique(body) {
        Ok(envelope) => envelope,
        Err(error) => {
            return Reply::Refused {
                message: format!("not an envelope: {error:#}"),
            };
        }
    };
    if let Err(error) = envelope.verify() {
        return Reply::Refused {
            message: format!("invalid envelope: {error:#}"),
        };
    }
    if let Some(boundary_gate) = boundary_gate {
        let outcome = boundary_gate.check_envelope(&envelope.from, Some(&envelope.audience));
        if !outcome.is_allow() {
            return Reply::Refused {
                message: format!("envelope boundary refused ({})", outcome.name()),
            };
        }
    }
    match hub.receive_envelope(envelope).await {
        Ok(Availability::Busy) => Reply::Retry {
            message: "the server is busy; try again".to_owned(),
        },
        Ok(Availability::Available(Some(EnvelopeReceived::Applied))) => Reply::Applied,
        Ok(Availability::Available(Some(EnvelopeReceived::Duplicate))) => Reply::Duplicate,
        Ok(Availability::Available(None)) => Reply::Retry {
            message: "envelope was not received".to_owned(),
        },
        Err(error) if error.downcast_ref::<Refusal>().is_some() => Reply::Refused {
            message: format!("{error:#}"),
        },
        Err(error) => Reply::Retry {
            message: format!("{error:#}"),
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use ed25519_dalek::SigningKey;
    use iroh::{
        address_lookup::MemoryLookup,
        endpoint::{RelayMode, presets},
        protocol::Router,
    };
    use iroh_blobs::{BlobFormat, Hash, api::blobs::AddBytesOptions, store::mem::MemStore};
    use tokio::sync::Mutex;

    use super::*;
    use crate::host::{Availability, EnvelopeReceived, SessionHost, UnreachedHost};
    use id_core::connectivity::silent::{
        endpoint_with_silent_lookup, unanswered_addr, unanswered_id,
    };

    use crate::envelope::EnvelopeKind;
    const NOW: u64 = 1_000_000_000;
    async fn endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }
    async fn endpoint_with(lookup: &MemoryLookup) -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .address_lookup(lookup.clone())
            .bind()
            .await
            .unwrap()
    }
    fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                iroh::TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
            }),
        )
    }
    /// Test-only receiver for exercising the raw frame transport. This is not
    /// the production [`EnvelopeProtocol`], which accepts directory envelopes
    /// and deliberately refuses chat-frame JSON.
    #[derive(Clone, Debug)]
    struct CaptureFrames(Arc<Mutex<Vec<Vec<u8>>>>);
    impl ProtocolHandler for CaptureFrames {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            let frames = self.0.clone();
            answer_frames(&conn, move |body| {
                let frames = frames.clone();
                async move {
                    frames.lock().await.push(body);
                    Reply::Applied
                }
            })
            .await
        }
    }
    #[derive(Clone, Debug)]
    struct DeadlineCaptureFrames {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        deadline: Duration,
    }
    impl ProtocolHandler for DeadlineCaptureFrames {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            let frames = self.frames.clone();
            answer_frames_within(
                &conn,
                move |body| {
                    let frames = frames.clone();
                    async move {
                        frames.lock().await.push(body);
                        Reply::Applied
                    }
                },
                self.deadline,
            )
            .await
        }
    }
    /// A throwaway transport fixture for the proposed chat frame. It proves
    /// byte-preserving exchange on the existing ALPN and a local content-hash
    /// hit; it does not test CLI routing, production envelope acceptance, or
    /// chat signature verification.
    #[tokio::test]
    async fn test_review_gated_chat_frame_round_trips_and_resolves_local_blob() {
        let alice = endpoint().await;
        let bob = endpoint().await;
        let alice_frames = Arc::new(Mutex::new(Vec::new()));
        let bob_frames = Arc::new(Mutex::new(Vec::new()));
        let alice_router = Router::builder(alice.clone())
            .accept(ENVELOPE_ALPN, CaptureFrames(alice_frames.clone()))
            .spawn();
        let bob_router = Router::builder(bob.clone())
            .accept(ENVELOPE_ALPN, CaptureFrames(bob_frames.clone()))
            .spawn();

        let receiver_store: iroh_blobs::api::Store = MemStore::new().into();
        let blob_bytes = b"review-gated chat PoC local blob";
        let _keep = receiver_store
            .add_bytes_with_opts(AddBytesOptions {
                data: blob_bytes.to_vec().into(),
                format: BlobFormat::Raw,
            })
            .temp_tag()
            .await
            .unwrap();
        let blob_hash = _keep.hash();

        let frame_alice_to_bob = serde_json::to_vec(&serde_json::json!({
            "v": 1,
            "channel": "group:local-poc",
            "author": alice.id().to_string(),
            "seq": 1,
            "after": [],
            "text": "blob link fixture",
            "links": [{
                "kind": "blob",
                "hash": blob_hash.to_string(),
                "author": alice.id().to_string()
            }],
            "sig": "test-only; no signature verification"
        }))
        .unwrap();
        let frame_bob_to_alice = serde_json::to_vec(&serde_json::json!({
            "v": 1,
            "channel": "group:local-poc",
            "author": bob.id().to_string(),
            "seq": 1,
            "after": [],
            "text": "acknowledged",
            "links": [],
            "sig": "test-only; no signature verification"
        }))
        .unwrap();

        println!(
            "Alice -> Bob /id-envelope/1 frame bytes (UTF-8): {}",
            String::from_utf8(frame_alice_to_bob.clone()).unwrap()
        );
        println!(
            "Bob -> Alice /id-envelope/1 frame bytes (UTF-8): {}",
            String::from_utf8(frame_bob_to_alice.clone()).unwrap()
        );

        assert_eq!(
            send_within(
                &alice,
                ENVELOPE_ALPN,
                loopback_addr(&bob),
                &frame_alice_to_bob,
                Duration::from_secs(5),
            )
            .await,
            Outcome::Delivered
        );
        assert_eq!(
            send_within(
                &bob,
                ENVELOPE_ALPN,
                loopback_addr(&alice),
                &frame_bob_to_alice,
                Duration::from_secs(5),
            )
            .await,
            Outcome::Delivered
        );

        assert_eq!(
            bob_frames.lock().await.as_slice(),
            &[frame_alice_to_bob.clone()]
        );
        assert_eq!(
            alice_frames.lock().await.as_slice(),
            &[frame_bob_to_alice.clone()]
        );

        let received_alice_to_bob = bob_frames.lock().await[0].clone();
        let received_frame: serde_json::Value =
            serde_json::from_slice(&received_alice_to_bob).unwrap();
        let linked_hash: Hash = received_frame["links"][0]["hash"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(linked_hash, blob_hash);
        assert!(receiver_store.blobs().has(linked_hash).await.unwrap());
        let resolved = receiver_store.blobs().get_bytes(linked_hash).await.unwrap();
        assert_eq!(&*resolved, blob_bytes);
        assert_eq!(Hash::new(&*resolved), blob_hash);
        println!(
            "Bob local blob resolution: hash={blob_hash} bytes={} hash_verified=true",
            resolved.len()
        );

        alice.close().await;
        bob.close().await;
        alice_router.shutdown().await.unwrap();
        bob_router.shutdown().await.unwrap();
    }
    #[tokio::test]
    async fn an_unreachable_recipient_is_retried() {
        let client = endpoint().await;
        let gone = endpoint().await;
        let gone_id = gone.id();
        gone.close().await;
        let envelope = test_envelope();
        assert!(matches!(
            deliver(&client, gone_id, &envelope).await,
            Outcome::Retry(_)
        ));
    }
    #[tokio::test]
    async fn a_partial_frame_times_out_before_the_next_stream_is_answered() {
        let server = endpoint().await;
        let client = endpoint().await;
        let frames = Arc::new(Mutex::new(Vec::new()));
        let router = Router::builder(server.clone())
            .accept(
                ENVELOPE_ALPN,
                DeadlineCaptureFrames {
                    frames: frames.clone(),
                    deadline: Duration::from_millis(100),
                },
            )
            .spawn();
        let conn = connect(&client, loopback_addr(&server), ENVELOPE_ALPN)
            .await
            .unwrap();

        let (mut first_send, mut first_recv) = conn.open_bi().await.unwrap();
        first_send.write_all(&[0, 0]).await.unwrap();

        let (mut second_send, mut second_recv) = conn.open_bi().await.unwrap();
        write_frame(&mut second_send, b"valid second frame")
            .await
            .unwrap();
        second_send.finish().unwrap();

        let second_reply = tokio::time::timeout(Duration::from_secs(2), async {
            let frame = read_frame(&mut second_recv).await.unwrap().unwrap();
            serde_json::from_slice::<Reply>(&frame).unwrap()
        })
        .await
        .expect("second stream should be answered after the first times out");
        assert!(matches!(second_reply, Reply::Applied));
        assert_eq!(
            frames.lock().await.as_slice(),
            &[b"valid second frame".to_vec()]
        );

        let first_reply =
            tokio::time::timeout(Duration::from_secs(1), first_recv.read_to_end(16)).await;
        assert!(
            matches!(first_reply, Ok(Err(_))),
            "first stream should be reset"
        );

        drop(first_send);
        conn.close(0_u32.into(), b"done");
        client.close().await;
        server.close().await;
        router.shutdown().await.unwrap();
    }
    /// A delivery to an address nothing answers must give up at its deadline.
    #[tokio::test]
    async fn a_delivery_to_an_unanswered_address_gives_up_at_its_deadline() {
        let client = endpoint().await;
        let started = Instant::now();
        let outcome = send_within(
            &client,
            ENVELOPE_ALPN,
            unanswered_addr(),
            b"{}",
            Duration::from_millis(500),
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(outcome, Outcome::Retry("delivery timed out".to_owned()));
    }
    /// A delivery by node ID whose address lookup never answers gives up at its
    /// deadline. The lookup is inside the deadline, so this is the step that hung.
    #[tokio::test]
    async fn a_delivery_whose_lookup_never_answers_gives_up_at_its_deadline() {
        let client = endpoint_with_silent_lookup().await;
        let started = Instant::now();
        let outcome = send_within(
            &client,
            ENVELOPE_ALPN,
            unanswered_id(),
            b"{}",
            Duration::from_millis(500),
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(outcome, Outcome::Retry("delivery timed out".to_owned()));
    }
    /// #8794: a received envelope with a duplicated key is refused before the
    /// hub sees it, and the refusal names the key.
    #[tokio::test]
    async fn an_envelope_with_a_duplicated_key_is_refused_by_name() {
        let body = serde_json::to_vec(&test_envelope()).unwrap();
        let (duplicated, key) = crate::checked_json::with_duplicated_first_key(&body);
        match receive(&crate::host::UnreachedHost, &duplicated).await {
            Reply::Refused { message } => {
                assert!(message.contains(&format!("{key:?}")), "{message}");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
    /// #8794: a peer's reply frame with a duplicated key is refused, not
    /// collapsed into the outcome the caller acts on.
    #[test]
    fn a_reply_with_a_duplicated_key_is_refused_by_name() {
        let body = serde_json::to_vec(&Reply::Refused {
            message: "no".to_owned(),
        })
        .unwrap();
        let (duplicated, key) = crate::checked_json::with_duplicated_first_key(&body);
        let error = crate::checked_json::from_slice_unique::<Reply>(&duplicated).unwrap_err();
        assert!(
            format!("{error:#}").contains(&format!("{key:?}")),
            "{error:#}"
        );
    }
    /// A signed envelope from a throwaway account, for the delivery tests
    /// that never reach a server which would check it.
    fn test_envelope() -> Envelope {
        let key = SigningKey::from_bytes(&[7_u8; 32]);
        Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &crate::hex::hex_encode(&key.verifying_key().to_bytes()),
            &"ab".repeat(32),
            "lobby",
            None,
            NOW,
        )
        .unwrap()
    }

    #[derive(Debug)]
    struct DenyEnvelopeBoundary(Arc<AtomicUsize>);

    impl EnvelopeBoundaryGate for DenyEnvelopeBoundary {
        fn check_envelope(&self, _: &str, _: Option<&str>) -> FrameworkOutcome {
            self.0.fetch_add(1, Ordering::SeqCst);
            FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            }
        }
    }

    #[derive(Debug)]
    struct TraceEnvelopeBoundary(Arc<std::sync::Mutex<Vec<&'static str>>>);

    impl EnvelopeBoundaryGate for TraceEnvelopeBoundary {
        fn check_envelope(&self, _: &str, _: Option<&str>) -> FrameworkOutcome {
            self.0.lock().unwrap().push("boundary");
            FrameworkOutcome::Allow
        }
    }

    #[derive(Clone, Debug)]
    struct TraceHost(Arc<std::sync::Mutex<Vec<&'static str>>>);

    impl SessionHost for TraceHost {
        async fn receive_envelope(
            &self,
            _envelope: Envelope,
        ) -> anyhow::Result<Availability<Option<EnvelopeReceived>>> {
            self.0.lock().unwrap().push("host");
            Ok(Availability::Available(Some(EnvelopeReceived::Applied)))
        }

        async fn receive_artifact(
            &self,
            _artifact: crate::artifact::SignedArtifact,
        ) -> anyhow::Result<Availability<Option<crate::artifact::Stored>>> {
            panic!("artifact receive is outside this envelope test")
        }

        async fn read_artifacts(
            &self,
            _account: String,
            _after: u64,
        ) -> anyhow::Result<Availability<Vec<crate::artifact::SignedArtifact>>> {
            panic!("artifact reads are outside this envelope test")
        }
    }

    #[derive(Clone, Debug)]
    struct CountingHost(Arc<AtomicUsize>);

    impl SessionHost for CountingHost {
        async fn receive_envelope(
            &self,
            _envelope: Envelope,
        ) -> anyhow::Result<Availability<Option<EnvelopeReceived>>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(Availability::Available(Some(EnvelopeReceived::Applied)))
        }

        async fn receive_artifact(
            &self,
            _artifact: crate::artifact::SignedArtifact,
        ) -> anyhow::Result<Availability<Option<crate::artifact::Stored>>> {
            panic!("artifact receive is outside this envelope test")
        }

        async fn read_artifacts(
            &self,
            _account: String,
            _after: u64,
        ) -> anyhow::Result<Availability<Vec<crate::artifact::SignedArtifact>>> {
            panic!("artifact reads are outside this envelope test")
        }
    }

    #[tokio::test]
    async fn invalid_signature_is_refused_before_host_receive() {
        // Oracle: the envelope's signature is verified at the wire boundary;
        // malformed signed data never reaches the host persistence API.
        let calls = Arc::new(AtomicUsize::new(0));
        let host = CountingHost(Arc::clone(&calls));
        let mut envelope = test_envelope();
        envelope.signature = "invalid-signature".to_owned();
        let body = serde_json::to_vec(&envelope).unwrap();

        let reply = receive(&host, &body).await;

        assert!(matches!(reply, Reply::Refused { .. }));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn boundary_denial_refuses_envelope_before_host_receive() {
        // Oracle: the configured BridgeFederation evaluator rejects ingress
        // before the host's persistence API is invoked.
        let checks = Arc::new(AtomicUsize::new(0));
        let body = serde_json::to_vec(&test_envelope()).unwrap();

        let reply = receive_with_boundary_gate(
            &UnreachedHost,
            Some(&DenyEnvelopeBoundary(Arc::clone(&checks))),
            &body,
        )
        .await;

        assert!(matches!(reply, Reply::Refused { .. }));
        assert_eq!(checks.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn signed_envelope_admission_checks_signature_and_boundary_before_host_commit() {
        // Oracle: invalid signatures never reach policy or the host; a valid
        // carrier runs the shared boundary check before the commit callback.
        let trace = Arc::new(std::sync::Mutex::new(Vec::new()));
        let host = TraceHost(Arc::clone(&trace));
        let mut invalid = test_envelope();
        invalid.signature = "invalid-signature".to_owned();
        let invalid_reply = receive_with_boundary_gate(
            &host,
            Some(&TraceEnvelopeBoundary(Arc::clone(&trace))),
            &serde_json::to_vec(&invalid).unwrap(),
        )
        .await;
        assert!(matches!(invalid_reply, Reply::Refused { .. }));
        assert!(trace.lock().unwrap().is_empty());

        let valid_reply = receive_with_boundary_gate(
            &host,
            Some(&TraceEnvelopeBoundary(Arc::clone(&trace))),
            &serde_json::to_vec(&test_envelope()).unwrap(),
        )
        .await;
        assert!(matches!(valid_reply, Reply::Applied));
        assert_eq!(trace.lock().unwrap().as_slice(), &["boundary", "host"]);
    }
}
