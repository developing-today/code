//! Private live transports for #32507. A signed directory observation is a
//! routing hint. The session host pins the endpoint, selects the document
//! and rechecks membership independently. The original MessagePack bytes
//! stay intact. The caller still verifies the author's signed operation and
//! submits it to GraphDocument before sending an acknowledgment.
//!
//! Use one dedicated connection per session. No listener, discovery,
//! default upstream, relay or public web route is installed here.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use futures::future::BoxFuture;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt as _, StreamExt as _};
use id_core::connectivity;
use id_core::frames::{MAX_FRAME_BYTES, read_frame, write_frame};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use tokio::sync::watch;
use tokio::time::timeout;

use super::directory::{Carrier, Target};
use crate::IdentityStore;
use crate::collab::{CollabMessage, MAX_STEPS_PER_MESSAGE};

pub mod session;

/// Register only on a node explicitly hosting graph collaboration.
pub const ALPN: &[u8] = b"/id-collab/1";
/// Explicit opt-in only. The ID relay contract names this operator service.
pub const OPERATOR_RELAY: &str = "https://relay.security.cab";

/// Build a single pinned relay route. Reject a direct-capable, offline or
/// differently homed endpoint instead of silently choosing another path.
pub fn operator_address(node: &Endpoint, peer: [u8; 32]) -> Result<EndpointAddr> {
    let relay = connectivity::validate_relay_url(OPERATOR_RELAY)?;
    let address = node.addr();
    ensure!(
        node.bound_sockets().is_empty()
            && address.ip_addrs().next().is_none()
            && address.relay_urls().eq([&relay])
            && node.id().as_bytes() != &peer,
        "expected a distinct peer and the operator relay alone"
    );
    Ok(EndpointAddr::new(iroh::EndpointId::from_bytes(&peer)?).with_relay_url(relay))
}

const IO_LIMIT: Duration = Duration::from_secs(5);
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// Apply both limits before upgrading an authenticated, origin-checked route.
pub fn websocket_upgrade(upgrade: WebSocketUpgrade) -> WebSocketUpgrade {
    upgrade
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
}

fn check_frame(bytes: &[u8]) -> Result<()> {
    ensure!(
        (1..=MAX_FRAME_BYTES).contains(&bytes.len()),
        "invalid frame size"
    );
    if super::presence::cursor(bytes).is_some() {
        return Ok(());
    }
    match CollabMessage::decode(bytes).context("invalid collab frame")? {
        CollabMessage::Steps { steps, .. } => {
            ensure!(
                (1..=MAX_STEPS_PER_MESSAGE).contains(&steps.len()),
                "invalid step count"
            );
        }
        CollabMessage::Update { steps, client_ids } => {
            ensure!(steps.len() == client_ids.len(), "missing client ids");
        }
        _ => {}
    }
    Ok(())
}

// The scoped QUIC preface makes the bi-stream visible to the recipient
// before any editor bytes flow. The directory never supplies an address.
// Both authenticated endpoints confirm the exact same session cut.
fn scope(target: &Target) -> Result<[u8; 32]> {
    ensure!(
        target.carrier == Carrier::Iroh
            && (1..=512).contains(&target.session.len())
            && super::directory::hash(&target.head)
            && super::directory::graph(&target.roster)
            && super::directory::graph(&target.doc),
        "invalid peer target"
    );
    let fields = serde_json::to_vec(&(
        ALPN,
        target.host,
        &target.doc,
        &target.session,
        &target.head,
        &target.roster,
    ))?;
    Ok(*p2panda_core::Hash::digest(fields).as_bytes())
}

type Check = dyn Fn([u8; 32]) -> bool + Send + Sync;

struct Guard {
    peer: [u8; 32],
    authorize: Box<Check>,
    closed: watch::Sender<bool>,
    connection: Option<Connection>,
}

impl Guard {
    fn end(&self) {
        self.closed.send_replace(true);
    }

    fn check(&self) -> Result<()> {
        ensure!(!*self.closed.borrow(), "collab stream closed");
        if !(self.authorize)(self.peer) {
            self.end();
            bail!("collab access withdrawn");
        }
        Ok(())
    }
}

enum Input {
    Socket(SplitStream<WebSocket>),
    Peer(RecvStream),
}

impl Input {
    async fn read(&mut self) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Peer(stream) => read_frame(stream).await,
            Self::Socket(stream) => loop {
                match stream.next().await.transpose()? {
                    None | Some(Message::Close(_)) => return Ok(None),
                    Some(Message::Binary(bytes)) => return Ok(Some(bytes.to_vec())),
                    Some(Message::Ping(_) | Message::Pong(_)) => {}
                    Some(Message::Text(text)) if text.is_empty() => {}
                    Some(Message::Text(_)) => bail!("binary collab frame required"),
                }
            },
        }
    }

    // read_frame cannot be cancelled partway through the length prefix.
    // Keep this owned future between calls, including lost select! races.
    fn next(mut self) -> PendingRead {
        Box::pin(async move {
            let result = timeout(IDLE_LIMIT, self.read())
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("collab read timeout")));
            (self, result)
        })
    }
}

type PendingRead = BoxFuture<'static, (Input, Result<Option<Vec<u8>>>)>;

enum Output {
    Socket(SplitSink<WebSocket, Message>),
    Peer(SendStream),
}

impl Output {
    async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        match self {
            Self::Socket(socket) => socket.send(Message::Binary(bytes.to_vec().into())).await?,
            Self::Peer(stream) => write_frame(stream, bytes).await?,
        }
        Ok(())
    }

    async fn close(mut self) -> Result<()> {
        match &mut self {
            Self::Socket(socket) => socket.close().await?,
            Self::Peer(stream) => stream.finish()?,
        }
        Ok(())
    }
}

/// A live connection with the peer authenticated before editor traffic.
#[derive(Debug)]
pub struct LiveCarrier {
    reader: LiveReader,
    writer: LiveWriter,
}

/// Incoming, backpressured, cancellation-safe half of a session stream.
pub struct LiveReader {
    guard: Arc<Guard>,
    pending: Option<PendingRead>,
}

/// Outbound half. Writes must finish in order. Cancellation retires the
/// stream rather than risking a partial frame followed by a new prefix.
pub struct LiveWriter {
    guard: Arc<Guard>,
    output: Option<Output>,
}

impl fmt::Debug for LiveReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveReader").finish_non_exhaustive()
    }
}

impl fmt::Debug for LiveWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveWriter").finish_non_exhaustive()
    }
}

impl LiveCarrier {
    fn new(
        input: Input,
        output: Output,
        connection: Option<Connection>,
        peer: [u8; 32],
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let guard = Arc::new(Guard {
            peer,
            authorize: Box::new(authorize),
            closed: watch::channel(false).0,
            connection,
        });
        guard.check()?;
        Ok(Self {
            reader: LiveReader {
                guard: Arc::clone(&guard),
                pending: Some(input.next()),
            },
            writer: LiveWriter {
                guard,
                output: Some(output),
            },
        })
    }

    /// Adopt an already authenticated host upgrade. Use the authenticated
    /// server-side session key, never a clientID, query parameter or hint.
    pub fn websocket(
        socket: WebSocket,
        target: &Target,
        local_host: [u8; 32],
        authenticated_peer: [u8; 32],
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        ensure!(
            target.carrier == Carrier::WebSocket && target.host == local_host,
            "wrong WebSocket host"
        );
        let (tx, rx) = socket.split();
        Self::new(
            Input::Socket(rx),
            Output::Socket(tx),
            None,
            authenticated_peer,
            authorize,
        )
    }

    /// Authenticate a browser with the existing tag-8 token and tag-9
    /// response. No anonymous note fallback. Trusted origin/TLS policy
    /// remains with the host before websocket_upgrade.
    pub async fn authenticate_websocket(
        mut socket: WebSocket,
        target: &Target,
        identities: &IdentityStore,
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let host = identities.author_key();
        ensure!(
            target.carrier == Carrier::WebSocket && target.host == host,
            "wrong WebSocket host"
        );
        let identity = timeout(IO_LIMIT, async {
            let Some(Ok(Message::Binary(data))) = socket.recv().await else {
                bail!("authentication required");
            };
            ensure!(data.len() <= MAX_FRAME_BYTES, "oversize authentication");
            let Some(CollabMessage::Auth { token }) = CollabMessage::decode(&data) else {
                bail!("authentication required");
            };
            identities
                .verify_token(&token)
                .await
                .context("invalid session token")
        })
        .await??;
        let key =
            IdentityStore::client_author_key(&identity.client_id).context("invalid identity")?;
        let mut live = Self::websocket(socket, target, host, key, authorize)?;
        let ack = CollabMessage::AuthOk {
            client_id: identity.client_id,
            name: identity.name,
            token: None,
        };
        live.send(&ack.encode()).await?;
        Ok(live)
    }

    /// Dial only caller-configured direct addresses for the independently
    /// pinned host. No automatic fallback to a hosted service.
    pub async fn connect(
        endpoint: &Endpoint,
        address: EndpointAddr,
        target: &Target,
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        ensure!(
            (1..=64).contains(&address.addrs.len())
                && address
                    .addrs
                    .iter()
                    .all(|a| matches!(a, TransportAddr::Ip(_))),
            "unapproved peer address"
        );
        Self::dial(endpoint, address, target, authorize).await
    }

    // Call only after validating the transport independently of the hint.
    async fn dial(
        endpoint: &Endpoint,
        address: EndpointAddr,
        target: &Target,
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let pin = scope(target)?;
        let peer = target.host;
        ensure!(
            address.id.as_bytes() == &peer && address.id != endpoint.id() && authorize(peer),
            "unapproved peer address"
        );
        let connection = connectivity::connect(endpoint, address, ALPN).await?;
        ensure!(
            connection.remote_id().as_bytes() == &peer && authorize(peer),
            "unexpected peer"
        );
        let (tx, rx) = timeout(IO_LIMIT, async {
            let (mut tx, mut rx) = connection.open_bi().await?;
            tx.write_all(&pin).await?;
            let mut accepted = [0; 32];
            rx.read_exact(&mut accepted).await?;
            ensure!(pin == accepted, "stale peer session");
            Ok::<_, anyhow::Error>((tx, rx))
        })
        .await??;
        Self::new(
            Input::Peer(rx),
            Output::Peer(tx),
            Some(connection),
            peer,
            authorize,
        )
    }

    /// Accept a dedicated connection dispatched to ALPN by the trusted
    /// host. Pin the local endpoint and verify the actual remote QUIC key.
    pub async fn accept(
        connection: Connection,
        target: &Target,
        local_host: [u8; 32],
        expected_peer: [u8; 32],
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let pin = scope(target)?;
        ensure!(
            target.host == local_host
                && local_host != expected_peer
                && connection.remote_id().as_bytes() == &expected_peer
                && authorize(expected_peer),
            "unauthorized peer"
        );
        let (tx, rx) = timeout(IO_LIMIT, async {
            let (mut tx, mut rx) = connection.accept_bi().await?;
            let mut offered = [0; 32];
            rx.read_exact(&mut offered).await?;
            ensure!(
                offered == pin && authorize(expected_peer),
                "stale or unauthorized peer"
            );
            tx.write_all(&pin).await?;
            Ok::<_, anyhow::Error>((tx, rx))
        })
        .await??;
        Self::new(
            Input::Peer(rx),
            Output::Peer(tx),
            Some(connection),
            expected_peer,
            authorize,
        )
    }

    /// Authenticated transport identity. The signed batch proves authorship.
    pub fn peer(&self) -> [u8; 32] {
        self.writer.guard.peer
    }

    /// Separate ordered outgoing and incoming halves, without a task queue.
    pub fn split(self) -> (LiveReader, LiveWriter) {
        (self.reader, self.writer)
    }

    /// Receive one original frame, or None after a clean close.
    pub async fn recv(&mut self) -> Result<Option<Vec<u8>>> {
        self.reader.recv().await
    }

    /// Send one frame without re-encoding.
    pub async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.writer.send(bytes).await
    }

    /// End a session transport. No persisted batch is removed.
    pub async fn close(&mut self) -> Result<()> {
        self.writer.close().await
    }
}

impl LiveReader {
    /// Receive the next complete frame. An interrupted or malformed frame
    /// ends the stream, leaving resumption to the verified catch-up path.
    pub async fn recv(&mut self) -> Result<Option<Vec<u8>>> {
        if *self.guard.closed.borrow() {
            return Ok(None);
        }
        self.guard.check()?;
        let mut closed = self.guard.closed.subscribe();
        let pending = self.pending.as_mut().context("no active read")?;
        let (input, result) = tokio::select! {
            biased;
            _ = closed.wait_for(|ended| *ended) => return Ok(None),
            read = pending => read,
        };
        self.pending = None;
        let verified = result.and_then(|frame| {
            if let Some(bytes) = &frame {
                check_frame(bytes)?;
                self.guard.check()?;
            }
            Ok(frame)
        });
        if matches!(verified, Ok(Some(_))) {
            self.pending = Some(input.next());
        } else {
            self.guard.end();
        }
        verified
    }
}

// Retiring the transport on a cancelled write also wakes its pending reader.
struct Retire<'a>(Option<&'a Guard>);

impl Drop for Retire<'_> {
    fn drop(&mut self) {
        if let Some(guard) = self.0 {
            guard.end();
        }
    }
}

impl LiveWriter {
    /// Send one complete frame and check live authorization on both sides
    /// of the await. No write is retried on an interrupted stream.
    pub async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.guard.check()?;
        check_frame(bytes)?;
        let mut retire = Retire(Some(&self.guard));
        let mut output = self.output.take().context("closed output")?;
        timeout(IO_LIMIT, output.send(bytes)).await??;
        self.guard.check()?;
        self.output = Some(output);
        retire.0 = None;
        Ok(())
    }

    /// End both directions and flush the transport's explicit close.
    pub async fn close(&mut self) -> Result<()> {
        self.guard.end();
        if let Some(output) = self.output.take() {
            timeout(IO_LIMIT, output.close()).await??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
