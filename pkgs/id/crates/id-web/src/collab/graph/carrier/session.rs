//! Bind an authenticated session carrier and its ordered evidence stream.
//! PM bytes retain the existing MessagePack representation. Sideband JSON
//! handles document-scoped resume, author headers and acceptance receipts.
//! A reservation is not acceptance. Only the durable subscriber may echo.
//!
//! No route is installed here. The owner supplies the independently verified
//! target and checks current transport authorization on every exchange.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt as _, StreamExt as _};
use id_core::frames::MAX_FRAME_BYTES;
use id_core::hex::hex_encode;
use id_store::collab_graph::{Batch, DocumentConflict, SignedBatch, Snapshot, Through};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::super::GraphDocument;
use super::super::catchup::{Page, Resume, Start};
use super::super::directory::{Carrier, Target};
use super::super::presence::{self, GossipPeer};
use super::{Guard, IO_LIMIT, LiveCarrier, LiveReader, scope};

const JOIN_TIMEOUT: Duration = Duration::from_secs(15);
const IDLE: Duration = Duration::from_secs(30 * 60);
// JSON octets require up to four bytes apiece. Only the server can send
// a full checkpoint (8 MiB) or a page of signed operations (4 MiB).
const REQUEST: usize = 4 * MAX_FRAME_BYTES + 64 * 1024;
const RESPONSE: usize = 4 * 8 * 1024 * 1024 + 128 * 1024;

/// Install the control limits before upgrade on the authenticated route.
/// The data channel uses the smaller original websocket_upgrade limits.
pub fn control_upgrade(upgrade: WebSocketUpgrade) -> WebSocketUpgrade {
    upgrade.max_message_size(REQUEST).max_frame_size(REQUEST)
}

enum Input {
    Browser(SplitStream<WebSocket>),
    Peer(RecvStream),
}

impl Input {
    // A cancelled control read retires the whole pair. No partial prefix is
    // reused on a later read, even if another direction wins a select.
    async fn read(&mut self, limit: usize) -> Result<Vec<u8>> {
        match self {
            Self::Browser(ws) => loop {
                match ws.next().await.context("closed control")?? {
                    Message::Text(text) if !text.is_empty() && text.len() <= limit => {
                        return Ok(text.as_bytes().to_vec());
                    }
                    Message::Ping(_) | Message::Pong(_) => {}
                    _ => bail!("invalid control frame"),
                }
            },
            Self::Peer(rx) => {
                let mut prefix = [0; 4];
                rx.read_exact(&mut prefix).await?;
                let len = usize::try_from(u32::from_be_bytes(prefix))?;
                ensure!((1..=limit).contains(&len), "control length");
                let mut bytes = vec![0; len];
                rx.read_exact(&mut bytes).await?;
                Ok(bytes)
            }
        }
    }

    async fn command(&mut self, guard: &Guard, wait: Duration) -> Result<Command> {
        guard.check()?;
        let bytes = timeout(wait, self.read(REQUEST)).await??;
        guard.check()?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

enum Output {
    Browser(SplitSink<WebSocket, Message>),
    Peer(SendStream),
}

impl Output {
    async fn send(&mut self, bytes: Vec<u8>) -> Result<()> {
        ensure!((1..=RESPONSE).contains(&bytes.len()), "control length");
        timeout(IO_LIMIT, async {
            match self {
                Self::Browser(ws) => {
                    ws.send(Message::Text(String::from_utf8(bytes)?.into()))
                        .await?
                }
                Self::Peer(tx) => {
                    tx.write_all(&u32::try_from(bytes.len())?.to_be_bytes())
                        .await?;
                    tx.write_all(&bytes).await?;
                }
            }
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    snapshot: Snapshot,
    through: Option<Through>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    Join { resume: Option<Box<Cursor>> },
    Page,
    Reserve { header: Vec<u8> },
}

#[derive(Serialize)]
struct Route<'a> {
    doc: &'a str,
    session: &'a str,
    host: String,
    head: &'a str,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Response<'a> {
    Start { target: Route<'a>, start: &'a Start },
    Page { page: Option<&'a Page> },
    Reserved,
    Evidence { batch: &'a Batch, header: &'a [u8] },
}

struct Replies<'a> {
    document: &'a GraphDocument,
    guard: Arc<Guard>,
    out: Mutex<Output>,
}

impl Replies<'_> {
    fn current(&self) -> Result<()> {
        self.guard.check()?;
        self.document.readable(&self.guard.peer)
    }

    async fn send(&self, reply: Response<'_>) -> Result<()> {
        let bytes = serde_json::to_vec(&reply)?;
        let mut out = self.out.lock().await;
        self.current()?;
        out.send(bytes).await?;
        self.current()
    }

    fn cursor(&self, frame: &[u8]) -> Result<bool> {
        let Some(msg) = presence::cursor(frame) else {
            return Ok(false);
        };
        // Peer presence never transits the host's QUIC edit stream.
        ensure!(self.guard.connection.is_none(), "unexpected peer cursor");
        self.current()?;
        let source = Arc::downgrade(&self.guard);
        presence::publish(self.document, self.guard.peer, msg, move || {
            source.upgrade().is_some_and(|guard| guard.check().is_ok())
        })?;
        Ok(true)
    }

    async fn proposals(&self, mut input: Input, mut data: LiveReader, mut next: u64) -> Result<()> {
        loop {
            let cmd = tokio::select! {
                command = input.command(&self.guard, IDLE) => command?,
                frame = data.recv() => {
                    ensure!(self.cursor(&frame?.context("closed socket")?)?, "unexpected data");
                    continue;
                }
            };
            let Command::Reserve { header } = cmd else {
                bail!("expected reservation");
            };
            ensure!(
                (1..=MAX_FRAME_BYTES).contains(&header.len()),
                "header length"
            );
            self.send(Response::Reserved).await?;
            // The binary and control channels are independently ordered.
            // A cursor racing a reservation neither consumes its header nor
            // restarts the proposal deadline.
            let frame = timeout(JOIN_TIMEOUT, async {
                loop {
                    let frame = data.recv().await?.context("transport lost")?;
                    if !self.cursor(&frame)? {
                        return Ok::<_, anyhow::Error>(frame);
                    }
                }
            })
            .await??;
            let signed = SignedBatch { header, frame };
            self.current()?;
            let accepted = tokio::task::block_in_place(|| {
                let peer = hex_encode(&self.guard.peer);
                self.document.accept_scoped(&signed, |batch| {
                    batch.author == peer && batch.sequence >= next && self.current().is_ok()
                })
            });
            // A concurrently committed operation is already on this
            // subscriber's live stream. Preserve it so ProseMirror can
            // rebase pending steps. Never fabricate an ack or retry a fork.
            next = match accepted {
                Ok(batch) => batch.sequence + 1,
                Err(error) => match error.downcast_ref::<DocumentConflict>() {
                    Some(DocumentConflict {
                        rebase_at: Some(position),
                    }) if *position >= next => *position + 1,
                    _ => return Err(error),
                },
            };
        }
    }
}

/// The two channels are inseparable. Failure of either retires both. No
/// caller may change the pinned opening or the peer after authentication.
pub struct SessionCarrier {
    live: LiveCarrier,
    target: Target,
    dialer: Option<[u8; 32]>,
    input: Input,
    output: Output,
}

impl std::fmt::Debug for SessionCarrier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionCarrier").finish_non_exhaustive()
    }
}

impl SessionCarrier {
    /// Adopt two origin-checked upgrades authenticated to the same principal
    /// and one-time session ticket. The embedding host must consume that pair
    /// atomically. Never infer the principal from a frame or a browser URL.
    pub fn websocket(
        data: WebSocket,
        control: WebSocket,
        target: &Target,
        local_host: [u8; 32],
        peer: [u8; 32],
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let live = LiveCarrier::websocket(data, target, local_host, peer, authorize)?;
        let (tx, rx) = control.split();
        Ok(Self {
            live,
            target: target.clone(),
            dialer: None,
            input: Input::Browser(rx),
            output: Output::Browser(tx),
        })
    }

    /// Dial the pinned iroh host. The control stream must belong to the same
    /// authenticated QUIC connection as the edit stream.
    pub async fn connect(
        node: &Endpoint,
        address: EndpointAddr,
        target: &Target,
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let live = LiveCarrier::connect(node, address, target, authorize).await?;
        Self::pair(node, target, live).await
    }

    /// Explicitly use the owned relay with a relay-only endpoint. No URL
    /// from the document, peer or directory is accepted.
    pub async fn connect_operator(
        node: &Endpoint,
        target: &Target,
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let address = super::operator_address(node, target.host)?;
        let live = LiveCarrier::dial(node, address, target, authorize).await?;
        Self::pair(node, target, live).await
    }

    async fn pair(node: &Endpoint, target: &Target, live: LiveCarrier) -> Result<Self> {
        let connection = live
            .reader
            .guard
            .connection
            .as_ref()
            .context("missing connection")?;
        let pin = scope(target)?;
        let (tx, rx) = timeout(IO_LIMIT, async {
            let (mut tx, mut rx) = connection.open_bi().await?;
            tx.write_all(&pin).await?;
            let mut ack = [0; 32];
            rx.read_exact(&mut ack).await?;
            ensure!(ack == pin, "wrong control session");
            Ok::<_, anyhow::Error>((tx, rx))
        })
        .await??;
        live.reader.guard.check()?;
        Ok(Self {
            live,
            target: target.clone(),
            dialer: Some(*node.id().as_bytes()),
            input: Input::Peer(rx),
            output: Output::Peer(tx),
        })
    }

    /// Accept two streams from the expected iroh identity on the host.
    pub async fn accept(
        connection: Connection,
        target: &Target,
        host: [u8; 32],
        peer: [u8; 32],
        authorize: impl Fn([u8; 32]) -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        let live = LiveCarrier::accept(connection, target, host, peer, authorize).await?;
        let connection = live
            .reader
            .guard
            .connection
            .as_ref()
            .context("missing connection")?;
        let pin = scope(target)?;
        let (tx, rx) = timeout(IO_LIMIT, async {
            let (mut tx, mut rx) = connection.accept_bi().await?;
            let mut offer = [0; 32];
            rx.read_exact(&mut offer).await?;
            ensure!(offer == pin, "wrong control session");
            live.reader.guard.check()?;
            tx.write_all(&pin).await?;
            Ok::<_, anyhow::Error>((tx, rx))
        })
        .await??;
        Ok(Self {
            live,
            target: target.clone(),
            dialer: None,
            input: Input::Peer(rx),
            output: Output::Peer(tx),
        })
    }

    /// Run a single authorized host subscription. Use a multithreaded Tokio
    /// runtime so redb and the pinned editor fold execute on a blocking lane.
    /// Failure, lag, a second join or a partial frame requires a fresh pair.
    pub async fn serve(self, document: &GraphDocument) -> Result<()> {
        ensure!(self.dialer.is_none(), "expected accepted connection");
        ensure!(
            tokio::runtime::Handle::current().runtime_flavor()
                == tokio::runtime::RuntimeFlavor::MultiThread,
            "multithreaded runtime required"
        );
        let Self {
            live,
            target,
            mut input,
            output,
            ..
        } = self;
        let viewer = live.peer();
        let (data, mut writer) = live.split();
        let replies = Replies {
            document,
            guard: Arc::clone(&data.guard),
            out: Mutex::new(output),
        };
        let mut termination = document.termination.subscribe();
        replies.current()?;
        let session = async {
            let Command::Join { resume } = input.command(&replies.guard, JOIN_TIMEOUT).await?
            else {
                bail!("expected join");
            };
            let resume = resume.as_deref().map(|cursor| Resume {
                snapshot: &cursor.snapshot,
                through: cursor.through.as_ref(),
            });
            let mut cursor =
                tokio::task::block_in_place(|| document.catch_up_routed(viewer, resume, &target))?;
            let route = Route {
                doc: &target.doc,
                host: hex_encode(&target.host),
                session: &target.session,
                head: &target.head,
            };
            document.admit_editor(viewer)?;
            let mut live_from = cursor.start().start;
            replies
                .send(Response::Start {
                    target: route,
                    start: cursor.start(),
                })
                .await?;
            loop {
                let command = input.command(&replies.guard, JOIN_TIMEOUT).await?;
                ensure!(matches!(command, Command::Page), "expected page");
                let page = tokio::task::block_in_place(|| cursor.next_page())?;
                replies
                    .send(Response::Page {
                        page: page.as_ref(),
                    })
                    .await?;
                let Some(page) = page else { break };
                live_from = page.end;
            }
            let mut updates = cursor.into_live()?;
            let mut cursors = document.presence.sockets.subscribe();
            let outbound = async {
                loop {
                    let update = tokio::select! {
                        biased;
                        update = updates.recv() => update?,
                        event = cursors.recv(), if target.carrier == Carrier::WebSocket => {
                            if let Ok(notice) = event {
                                replies.current()?;
                                if let Some(frame) = notice.visible(document, viewer) {
                                    writer.send(frame).await?;
                                }
                            }
                            continue;
                        }
                    };
                    replies
                        .send(Response::Evidence {
                            batch: &update.batch,
                            header: &update.signed.header,
                        })
                        .await?;
                    replies.current()?;
                    writer.send(&update.signed.frame).await?;
                }
            };
            tokio::select! {
                result = replies.proposals(input, data, live_from) => result,
                result = outbound => result,
            }
        };
        tokio::select! {
            biased;
            _ = termination.changed() => Ok(()),
            result = session => result,
        }
    }

    /// Forward local, authenticated editor sockets to a pinned peer. The
    /// local identity must match the QUIC endpoint. The bridge has no log,
    /// cannot sign or fabricate acknowledgments and never follows redirects.
    pub async fn bridge(self, data: WebSocket, control: WebSocket, local: [u8; 32]) -> Result<()> {
        self.bridge_with_presence(data, control, local, None).await
    }

    /// Bridge an authenticated browser to its own native gossip node. The
    /// admission cut is observed on the host control stream before a single
    /// presence frame may enter or leave the authorized browser context.
    pub async fn bridge_with_presence(
        self,
        data: WebSocket,
        control: WebSocket,
        local: [u8; 32],
        gossip: Option<Arc<GossipPeer>>,
    ) -> Result<()> {
        ensure!(
            gossip
                .as_ref()
                .is_none_or(|peer| peer.matches(local, &self.target)),
            "wrong presence peer"
        );
        ensure!(
            self.dialer == Some(local) && self.target.carrier == Carrier::Iroh,
            "wrong local editor"
        );
        let Self {
            live,
            mut input,
            mut output,
            ..
        } = self;
        let (mut reader, mut writer) = live.split();
        let guard = Arc::clone(&reader.guard);
        let (mut tx, mut rx) = data.split();
        let (response, request) = control.split();
        let mut requests = Input::Browser(request);
        let mut responses = Output::Browser(response);
        // Four independent directions with at most one frame in flight
        // per direction. A close on either channel cancels the entire pair.
        let joined = AtomicBool::new(false);
        let mut events = gossip.as_ref().map(|node| node.subscribe());
        let edits = async {
            while let Some(message) = rx.next().await {
                match message? {
                    Message::Binary(frame) if presence::cursor(&frame).is_some() => {
                        guard.check()?;
                        ensure!(joined.load(Ordering::Acquire), "presence before join");
                        if let Some(node) = &gossip {
                            node.send(&frame).await?;
                        }
                    }
                    Message::Binary(frame) => writer.send(&frame).await?,
                    Message::Ping(_) | Message::Pong(_) => {}
                    Message::Text(text) if text.is_empty() => {}
                    Message::Close(_) => break,
                    _ => bail!("expected binary edit"),
                }
            }
            Ok(())
        };
        let commits = async {
            loop {
                let frame = tokio::select! {
                    biased;
                    edit = reader.recv() => {
                        let Some(frame) = edit? else { break };
                        ensure!(presence::cursor(&frame).is_none(), "unexpected peer cursor");
                        frame
                    }
                    event = async {
                        match events.as_mut() {
                            Some(input) => input.recv().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        let frame = event?;
                        if !joined.load(Ordering::Acquire) { continue; }
                        frame
                    }
                };
                guard.check()?;
                timeout(IO_LIMIT, tx.send(Message::Binary(frame.into()))).await??;
            }
            Ok(())
        };
        let commands = async {
            loop {
                let bytes = requests.read(REQUEST).await?;
                guard.check()?;
                output.send(bytes).await?;
            }
        };
        let evidence = async {
            loop {
                let bytes = input.read(RESPONSE).await?;
                guard.check()?;
                // This is the exact canonical, small, host-generated handoff.
                if bytes.as_slice() == br#"{"type":"page","page":null}"# {
                    joined.store(true, Ordering::Release);
                }
                responses.send(bytes).await?;
            }
        };
        tokio::select! {
            result = edits => result,
            result = commits => result,
            result = commands => result,
            result = evidence => result,
        }
    }
}
