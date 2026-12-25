//! Outbound socket executor for `ws.connect`, `ws.send` and
//! `ws.close` (#21547 slice 3) and `net.connect`, `net.send` and
//! `net.close` (slice 3b).
//!
//! `ws.connect` dials an allowlisted `ws://` or `wss://` URL, and
//! `net.connect` a `host:port` the allowlist names with its port, over
//! TLS by default or plain TCP. Both run on the actor's Tokio runtime
//! and hand back a socket id from one shared space, under one limit
//! of [`MAX_OUTBOUND_SOCKETS_PER_WORLD`]. One task per socket then
//! pumps both ways: what the program sends goes out through a bounded
//! queue, and what the server sends comes back to the actor, which
//! delivers it as a `{"cap":"ws",...}` or `{"cap":"net",...}` event. A
//! socket closes when the program closes it, the server closes it, a
//! frame breaks the message cap, or it sits idle past its timeout;
//! every close but the program's own is reported as a `closed` event
//! with a reason.
//!
//! The allowlist is the one `http.fetch` and `http.request` use, with
//! a WebSocket URL matched as its HTTP twin. The opening handshake
//! follows no redirects, so the URL that was checked is the URL that
//! is dialled.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use id_caps::ws_connect::{
    DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES, MAX_NET_SEND_BYTES,
    MAX_OUTBOUND_SOCKETS_PER_WORLD, NetConnect, NetProtocol, WsConnect, WsPayload, WsSend,
    check_negotiated_protocol, net_entry_admits, validate_net_close, validate_net_connect,
    validate_net_send, validate_ws_close, validate_ws_connect, validate_ws_send, ws_entry_admits,
};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::world_caps::{CapError, MAX_EVENT_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS};

/// How long the TCP connect, TLS and opening handshake may take
/// together, matching the HTTP providers' timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(MAX_HTTP_FETCH_TIMEOUT_MS);

/// Messages the program may have queued on one socket and not yet
/// written. A full queue refuses the send rather than growing.
const OUTBOUND_QUEUE: usize = 32;

/// Inbound messages, across every socket, waiting for the actor. The
/// pumps wait when it is full, so a slow program slows its sockets
/// instead of buffering without bound.
const INBOUND_QUEUE: usize = 64;

/// A byte stream the WebSocket runs over: plain TCP or TLS over TCP.
trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

type Socket = WebSocketStream<Box<dyn Io>>;

/// Which provider family opened a socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SocketKind {
    /// A WebSocket from `ws.connect`.
    Ws,
    /// A raw TCP or TLS socket from `net.connect`.
    Net,
}

impl SocketKind {
    /// The capability whose grant keeps sockets of this kind open.
    #[must_use]
    pub(crate) const fn connect_cap(self) -> &'static str {
        match self {
            Self::Ws => "ws.connect",
            Self::Net => "net.connect",
        }
    }

    /// The `cap` field of this kind's events.
    const fn event_cap(self) -> &'static str {
        match self {
            Self::Ws => "ws",
            Self::Net => "net",
        }
    }
}

/// What a socket's pump reports to the actor.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WsInbound {
    /// A text message from the server.
    Text(String),
    /// A binary message from a WebSocket server, or bytes read from a
    /// raw socket.
    Binary(Vec<u8>),
    /// The socket closed for the reason given.
    Closed(&'static str),
}

/// One report from one socket.
#[derive(Debug)]
pub(crate) struct WsNotice {
    /// The socket id `ws.connect` or `net.connect` returned.
    pub(crate) socket: u64,
    /// What happened.
    pub(crate) inbound: WsInbound,
}

/// What the program asked to do on an open socket.
enum Outbound {
    Message(Message),
    Bytes(Vec<u8>),
    Close,
}

/// One open socket, as the actor holds it.
struct OpenSocket {
    kind: SocketKind,
    outbound: mpsc::Sender<Outbound>,
    max_message_bytes: usize,
    pump: JoinHandle<()>,
}

/// Every outbound socket one world holds open.
pub(crate) struct WsClients {
    notices_tx: mpsc::Sender<WsNotice>,
    notices_rx: mpsc::Receiver<WsNotice>,
    sockets: BTreeMap<u64, OpenSocket>,
    next_id: u64,
}

impl Default for WsClients {
    fn default() -> Self {
        let (notices_tx, notices_rx) = mpsc::channel(INBOUND_QUEUE);
        Self {
            notices_tx,
            notices_rx,
            sockets: BTreeMap::new(),
            next_id: 1,
        }
    }
}

impl Drop for WsClients {
    fn drop(&mut self) {
        for socket in self.sockets.values() {
            socket.pump.abort();
        }
    }
}

impl std::fmt::Debug for WsClients {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WsClients")
            .field("open", &self.sockets.len())
            .finish_non_exhaustive()
    }
}

impl WsClients {
    /// How many sockets are open.
    #[must_use]
    pub(crate) fn open_count(&self) -> usize {
        self.sockets.len()
    }

    /// Which kind of socket `socket` is, while it is open.
    #[must_use]
    pub(crate) fn kind_of(&self, socket: u64) -> Option<SocketKind> {
        self.sockets.get(&socket).map(|open| open.kind)
    }

    /// Wait for the next report from any socket. Never ends: the
    /// clients hold a sender of their own.
    pub(crate) async fn next_notice(&mut self) -> Option<WsNotice> {
        self.notices_rx.recv().await
    }

    /// Run a `ws.connect`: check the arguments, the socket limit and
    /// the allowlist, dial, and start the socket's pump.
    ///
    /// # Errors
    ///
    /// The contract's bad-args reasons, `too_many_sockets` and
    /// `host_not_allowed` before any dial; `connect_timeout`,
    /// `connect_failed`, `tls_failed`, `handshake_failed` and
    /// `protocol_not_offered` after one.
    pub(crate) async fn connect(
        &mut self,
        args: &serde_json::Value,
        allowed_hosts: &BTreeSet<String>,
    ) -> Result<serde_json::Value, CapError> {
        let request = validate_ws_connect(args)?;
        if self.sockets.len() >= MAX_OUTBOUND_SOCKETS_PER_WORLD {
            return Err(CapError::failed_with("too_many_sockets"));
        }
        if !allowed_hosts
            .iter()
            .any(|entry| ws_entry_admits(entry, &request.url))
        {
            return Err(CapError::bad_args_with("host_not_allowed"));
        }
        let (socket, protocol) = tokio::time::timeout(CONNECT_TIMEOUT, open(&request))
            .await
            .map_err(|_elapsed| CapError::failed_with("connect_timeout"))??;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let (outbound, outbound_rx) = mpsc::channel(OUTBOUND_QUEUE);
        let idle = Duration::from_millis(request.idle_timeout_ms);
        let pump = tokio::spawn(pump(id, socket, outbound_rx, self.notices_tx.clone(), idle));
        self.sockets.insert(
            id,
            OpenSocket {
                kind: SocketKind::Ws,
                outbound,
                max_message_bytes: request.max_message_bytes as usize,
                pump,
            },
        );
        Ok(serde_json::json!({ "socket": id, "protocol": protocol }))
    }

    /// Run a `net.connect`: check the target, the socket limit and the
    /// allowlist (an entry that names the port), dial, and start the
    /// socket's pump.
    ///
    /// # Errors
    ///
    /// The contract's bad-args reasons, `too_many_sockets` and
    /// `host_not_allowed` before any dial; `connect_timeout`,
    /// `connect_failed` and `tls_failed` after one.
    pub(crate) async fn connect_net(
        &mut self,
        args: &serde_json::Value,
        allowed_hosts: &BTreeSet<String>,
    ) -> Result<serde_json::Value, CapError> {
        let target = validate_net_connect(args)?;
        if self.sockets.len() >= MAX_OUTBOUND_SOCKETS_PER_WORLD {
            return Err(CapError::failed_with("too_many_sockets"));
        }
        if !allowed_hosts
            .iter()
            .any(|entry| net_entry_admits(entry, &target))
        {
            return Err(CapError::bad_args_with("host_not_allowed"));
        }
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, open_net(&target))
            .await
            .map_err(|_elapsed| CapError::failed_with("connect_timeout"))??;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let (outbound, outbound_rx) = mpsc::channel(OUTBOUND_QUEUE);
        let idle = Duration::from_millis(DEFAULT_WS_IDLE_TIMEOUT_MS);
        let pump = tokio::spawn(pump_net(
            id,
            stream,
            outbound_rx,
            self.notices_tx.clone(),
            idle,
        ));
        self.sockets.insert(
            id,
            OpenSocket {
                kind: SocketKind::Net,
                outbound,
                max_message_bytes: MAX_NET_SEND_BYTES,
                pump,
            },
        );
        let protocol = match target.protocol {
            NetProtocol::Tls => "tls",
            NetProtocol::Tcp => "tcp",
        };
        Ok(serde_json::json!({ "socket": id, "protocol": protocol }))
    }

    /// Run a `net.send`: queue bytes on an open raw socket.
    ///
    /// # Errors
    ///
    /// The contract's bad-args reasons, `unknown_socket`,
    /// `malformed_data`, `message_too_large`, `send_queue_full` and
    /// `socket_closed`.
    pub(crate) fn send_net(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let (socket, data) = validate_net_send(args)?;
        let decoded =
            super::blob_decode(&data).ok_or_else(|| CapError::bad_args_with("malformed_data"))?;
        let bytes = decoded.len();
        self.queue(socket, SocketKind::Net, Outbound::Bytes(decoded), bytes)
    }

    /// Run a `net.close`: close an open raw socket. As with `ws.close`,
    /// the result is the program's notice and no event follows.
    ///
    /// # Errors
    ///
    /// `malformed_args` and `unknown_socket`.
    pub(crate) fn close_net(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let socket = validate_net_close(args)?;
        self.close_socket(socket, SocketKind::Net)
    }

    /// Run a `ws.send`: queue one message on an open socket.
    ///
    /// # Errors
    ///
    /// The contract's bad-args reasons, `unknown_socket`,
    /// `malformed_data`, `message_too_large` (over the socket's own
    /// cap), `send_queue_full` and `socket_closed`.
    pub(crate) fn send(&mut self, args: &serde_json::Value) -> Result<serde_json::Value, CapError> {
        let WsSend { socket, payload } = validate_ws_send(args)?;
        let (message, bytes) = match payload {
            WsPayload::Text(text) => {
                let bytes = text.len();
                (Message::text(text), bytes)
            }
            WsPayload::Base64(data) => {
                let decoded = super::blob_decode(&data)
                    .ok_or_else(|| CapError::bad_args_with("malformed_data"))?;
                let bytes = decoded.len();
                (Message::binary(decoded), bytes)
            }
        };
        self.queue(socket, SocketKind::Ws, Outbound::Message(message), bytes)
    }

    /// Queue one outbound item on an open socket of `kind`. A socket of
    /// the other kind is as unknown as one that never opened.
    fn queue(
        &mut self,
        socket: u64,
        kind: SocketKind,
        item: Outbound,
        bytes: usize,
    ) -> Result<serde_json::Value, CapError> {
        let open = self
            .sockets
            .get(&socket)
            .filter(|open| open.kind == kind)
            .ok_or_else(|| CapError::bad_args_with("unknown_socket"))?;
        if bytes > open.max_message_bytes {
            return Err(CapError::bad_args_with("message_too_large"));
        }
        match open.outbound.try_send(item) {
            Ok(()) => Ok(serde_json::json!({ "socket": socket, "bytes": bytes })),
            Err(mpsc::error::TrySendError::Full(_)) => {
                Err(CapError::failed_with("send_queue_full"))
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                self.forget(socket);
                Err(CapError::failed_with("socket_closed"))
            }
        }
    }

    /// Run a `ws.close`: close an open socket. Closing is not
    /// reported back as an event; the result is the program's notice.
    ///
    /// # Errors
    ///
    /// `malformed_args` and `unknown_socket`.
    pub(crate) fn close(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let socket = validate_ws_close(args)?;
        self.close_socket(socket, SocketKind::Ws)
    }

    fn close_socket(
        &mut self,
        socket: u64,
        kind: SocketKind,
    ) -> Result<serde_json::Value, CapError> {
        if self.kind_of(socket) != Some(kind) {
            return Err(CapError::bad_args_with("unknown_socket"));
        }
        self.shut(socket);
        Ok(serde_json::json!({ "socket": socket }))
    }

    /// Close every socket of `kind` at once, as when its connect grant
    /// is withdrawn.
    pub(crate) fn close_kind(&mut self, kind: SocketKind) {
        let doomed: Vec<u64> = self
            .sockets
            .iter()
            .filter(|(_, open)| open.kind == kind)
            .map(|(socket, _)| *socket)
            .collect();
        for socket in doomed {
            self.shut(socket);
        }
    }

    /// Close every socket of both kinds at once.
    pub(crate) fn close_all(&mut self) {
        self.close_kind(SocketKind::Ws);
        self.close_kind(SocketKind::Net);
    }

    /// Ask a socket's pump to close it, or stop the pump when it cannot
    /// hear, and forget the socket.
    fn shut(&mut self, socket: u64) {
        if let Some(open) = self.sockets.remove(&socket)
            && open.outbound.try_send(Outbound::Close).is_err()
        {
            open.pump.abort();
        }
    }

    /// Turn a report into the event the program receives, or `None`
    /// when the socket is no longer the program's (it closed it). A
    /// message too large for one event closes its socket and reports
    /// that instead.
    pub(crate) fn event_for(&mut self, notice: WsNotice) -> Option<String> {
        let kind = self.kind_of(notice.socket)?;
        let cap = kind.event_cap();
        let socket = notice.socket;
        let event = match notice.inbound {
            WsInbound::Text(text) => {
                serde_json::json!({ "cap": cap, "socket": socket, "type": "text", "text": text })
            }
            WsInbound::Binary(data) => serde_json::json!({
                "cap": cap,
                "socket": socket,
                "type": if kind == SocketKind::Ws { "binary" } else { "data" },
                "data": super::blob_encode(&data),
            }),
            WsInbound::Closed(reason) => {
                self.forget(socket);
                return Some(closed_event(cap, socket, reason));
            }
        }
        .to_string();
        if event.len() > MAX_EVENT_BYTES {
            self.shut(socket);
            return Some(closed_event(cap, socket, "message_too_large"));
        }
        Some(event)
    }

    fn forget(&mut self, socket: u64) {
        if let Some(open) = self.sockets.remove(&socket) {
            open.pump.abort();
        }
    }
}

fn closed_event(cap: &str, socket: u64, reason: &str) -> String {
    serde_json::json!({ "cap": cap, "socket": socket, "type": "closed", "reason": reason })
        .to_string()
}

/// Dial a raw socket, wrapping it in TLS unless the target asked for
/// plain TCP.
async fn open_net(target: &NetConnect) -> Result<Box<dyn Io>, CapError> {
    let tcp = tokio::net::TcpStream::connect((target.host.as_str(), target.port))
        .await
        .map_err(|_error| CapError::failed_with("connect_failed"))?;
    let _ = tcp.set_nodelay(true);
    Ok(match target.protocol {
        NetProtocol::Tcp => Box::new(tcp),
        NetProtocol::Tls => Box::new(wrap_tls(&target.host, tcp).await?),
    })
}

/// Move bytes both ways on one raw socket until it closes. Each read
/// is at most [`MAX_NET_READ_CHUNK_BYTES`] and becomes one event.
async fn pump_net(
    id: u64,
    mut stream: Box<dyn Io>,
    mut outbound: mpsc::Receiver<Outbound>,
    notices: mpsc::Sender<WsNotice>,
    idle: Duration,
) {
    let mut buffer = vec![0_u8; MAX_NET_READ_CHUNK_BYTES];
    let reason = loop {
        tokio::select! {
            queued = outbound.recv() => match queued {
                Some(Outbound::Bytes(bytes)) => {
                    if stream.write_all(&bytes).await.is_err() || stream.flush().await.is_err() {
                        break "send_failed";
                    }
                }
                Some(Outbound::Message(_)) => {}
                Some(Outbound::Close) | None => {
                    let _ = stream.shutdown().await;
                    return;
                }
            },
            read = tokio::time::timeout(idle, stream.read(&mut buffer)) => match read {
                Err(_elapsed) => {
                    let _ = stream.shutdown().await;
                    break "idle_timeout";
                }
                Ok(Ok(0)) => break "remote_closed",
                Ok(Err(_)) => break "connection_failed",
                Ok(Ok(read)) => {
                    let chunk = buffer.get(..read).map(<[u8]>::to_vec).unwrap_or_default();
                    let notice = WsNotice { socket: id, inbound: WsInbound::Binary(chunk) };
                    if notices.send(notice).await.is_err() {
                        return;
                    }
                }
            },
        }
    };
    let _ = notices
        .send(WsNotice {
            socket: id,
            inbound: WsInbound::Closed(reason),
        })
        .await;
}

/// Dial, wrap in TLS for `wss`, and run the opening handshake. Returns
/// the socket and the subprotocol the server chose, if any.
async fn open(request: &WsConnect) -> Result<(Socket, Option<String>), CapError> {
    let mut handshake = request
        .url
        .as_str()
        .into_client_request()
        .map_err(|_error| CapError::bad_args_with("malformed_url"))?;
    if !request.protocols.is_empty() {
        let offered = HeaderValue::from_str(&request.protocols.join(", "))
            .map_err(|_error| CapError::bad_args_with("protocol_invalid"))?;
        handshake
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", offered);
    }
    let uri = handshake.uri();
    let secure = uri.scheme_str() == Some("wss");
    let host = uri
        .host()
        .ok_or_else(|| CapError::bad_args_with("malformed_url"))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = tokio::net::TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|_error| CapError::failed_with("connect_failed"))?;
    let _ = tcp.set_nodelay(true);
    let stream: Box<dyn Io> = if secure {
        Box::new(wrap_tls(&host, tcp).await?)
    } else {
        Box::new(tcp)
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(request.max_message_bytes as usize))
        .max_frame_size(Some(request.max_message_bytes as usize));
    let (socket, response) =
        tokio_tungstenite::client_async_with_config(handshake, stream, Some(config))
            .await
            .map_err(|error| {
                match error {
        WsError::Protocol(
            tokio_tungstenite::tungstenite::error::ProtocolError::SecWebSocketSubProtocolError(_),
        ) => CapError::failed_with("protocol_not_offered"),
        _ => CapError::failed_with("handshake_failed"),
    }
            })?;
    let selected = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok());
    let protocol = check_negotiated_protocol(&request.protocols, selected)?;
    Ok((socket, protocol))
}

/// TLS over `tcp` for `host`, verified against the WebPKI roots with
/// the ring provider.
async fn wrap_tls(
    host: &str,
    tcp: tokio::net::TcpStream,
) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>, CapError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_error| CapError::failed_with("tls_failed"))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_owned())
        .map_err(|_error| CapError::failed_with("tls_failed"))?;
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(|_error| CapError::failed_with("tls_failed"))
}

/// Move frames both ways on one socket until it closes.
async fn pump(
    id: u64,
    mut socket: Socket,
    mut outbound: mpsc::Receiver<Outbound>,
    notices: mpsc::Sender<WsNotice>,
    idle: Duration,
) {
    let reason = loop {
        tokio::select! {
            queued = outbound.recv() => match queued {
                Some(Outbound::Message(message)) => {
                    if socket.send(message).await.is_err() {
                        break "send_failed";
                    }
                }
                Some(Outbound::Bytes(_)) => {}
                Some(Outbound::Close) | None => {
                    let _ = socket.close(None).await;
                    return;
                }
            },
            incoming = tokio::time::timeout(idle, socket.next()) => match incoming {
                Err(_elapsed) => {
                    let _ = socket.close(None).await;
                    break "idle_timeout";
                }
                Ok(None | Some(Ok(Message::Close(_)))) => break "remote_closed",
                Ok(Some(Err(WsError::Capacity(_)))) => break "message_too_large",
                Ok(Some(Err(_))) => break "connection_failed",
                Ok(Some(Ok(Message::Text(text)))) => {
                    let notice = WsNotice { socket: id, inbound: WsInbound::Text(text.as_str().to_owned()) };
                    if notices.send(notice).await.is_err() {
                        return;
                    }
                }
                Ok(Some(Ok(Message::Binary(data)))) => {
                    let notice = WsNotice { socket: id, inbound: WsInbound::Binary(data.to_vec()) };
                    if notices.send(notice).await.is_err() {
                        return;
                    }
                }
                // Pings are answered by the protocol layer; pongs and
                // raw frames carry nothing for the program.
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)))) => {}
            },
        }
    };
    let _ = notices
        .send(WsNotice {
            socket: id,
            inbound: WsInbound::Closed(reason),
        })
        .await;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    async fn echo_server(
        protocol: Option<&'static str>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let callback = move |_request: &Request,
                                 mut response: Response|
                  -> Result<Response, ErrorResponse> {
                if let Some(chosen) = protocol {
                    response
                        .headers_mut()
                        .insert("Sec-WebSocket-Protocol", HeaderValue::from_static(chosen));
                }
                Ok(response)
            };
            let mut socket = tokio_tungstenite::accept_hdr_async(stream, callback)
                .await
                .unwrap();
            while let Some(Ok(message)) = socket.next().await {
                match message {
                    Message::Text(_) | Message::Binary(_) => {
                        if socket.send(message).await.is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
        });
        (address, task)
    }

    fn allow(address: std::net::SocketAddr) -> BTreeSet<String> {
        BTreeSet::from([format!("127.0.0.1:{}", address.port())])
    }

    async fn next_event(clients: &mut WsClients) -> serde_json::Value {
        let notice = tokio::time::timeout(Duration::from_secs(5), clients.next_notice())
            .await
            .expect("a notice in time")
            .expect("the notice channel stays open");
        serde_json::from_str(&clients.event_for(notice).expect("an event")).unwrap()
    }

    #[tokio::test]
    async fn echoes_text_and_binary_and_reports_the_server_closing() {
        // Oracle: RFC 6455 echo. Text comes back as a text event and
        // base64 binary as a binary event; when the server goes away the
        // program hears `closed` once and the socket is gone.
        let (address, server) = echo_server(None).await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect(
                &serde_json::json!({ "url": format!("ws://127.0.0.1:{}/", address.port()) }),
                &allow(address),
            )
            .await
            .unwrap();
        let socket = opened["socket"].as_u64().unwrap();
        assert_eq!(opened["protocol"], serde_json::Value::Null);
        assert_eq!(clients.open_count(), 1);

        clients
            .send(&serde_json::json!({ "socket": socket, "text": "hello" }))
            .unwrap();
        let event = next_event(&mut clients).await;
        assert_eq!(event["cap"], "ws");
        assert_eq!(event["type"], "text");
        assert_eq!(event["text"], "hello");

        clients
            .send(&serde_json::json!({ "socket": socket, "data": "AAEC" }))
            .unwrap();
        let event = next_event(&mut clients).await;
        assert_eq!(event["type"], "binary");
        assert_eq!(event["data"], "AAEC");

        server.abort();
        let event = next_event(&mut clients).await;
        assert_eq!(event["type"], "closed");
        assert_eq!(clients.open_count(), 0);
        assert_eq!(
            clients
                .send(&serde_json::json!({ "socket": socket, "text": "late" }))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("unknown_socket")
        );
    }

    #[tokio::test]
    async fn refuses_hosts_outside_the_allowlist_before_dialling() {
        // Oracle: the allowlist is checked against the URL's HTTP twin
        // before any connection; a listener nobody is allowed to reach
        // never sees a connection.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut clients = WsClients::default();
        let error = clients
            .connect(
                &serde_json::json!({ "url": format!("ws://127.0.0.1:{}/", address.port()) }),
                &BTreeSet::from(["127.0.0.1:1".to_owned()]),
            )
            .await
            .unwrap_err();
        assert_eq!(error.reason().map(String::as_str), Some("host_not_allowed"));
        let accepted = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
        assert!(accepted.is_err(), "no connection may reach the listener");
    }

    #[tokio::test]
    async fn checks_the_subprotocol_the_server_chose() {
        // Oracle: RFC 6455 §4.1. A protocol that was offered comes back
        // in the result; one that was not fails the connect.
        let (address, _server) = echo_server(Some("chat.v1")).await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect(
                &serde_json::json!({
                    "url": format!("ws://127.0.0.1:{}/", address.port()),
                    "protocols": ["chat.v2", "chat.v1"],
                }),
                &allow(address),
            )
            .await
            .unwrap();
        assert_eq!(opened["protocol"], "chat.v1");

        let (address, _server) = echo_server(Some("rogue")).await;
        let error = clients
            .connect(
                &serde_json::json!({
                    "url": format!("ws://127.0.0.1:{}/", address.port()),
                    "protocols": ["chat.v1"],
                }),
                &allow(address),
            )
            .await
            .unwrap_err();
        assert_eq!(
            error.reason().map(String::as_str),
            Some("protocol_not_offered")
        );
    }

    #[tokio::test]
    async fn enforces_the_message_cap_and_the_idle_timeout() {
        // Oracle: a send over the socket's own cap is refused locally;
        // a socket with no traffic for its idle timeout closes with
        // `idle_timeout`.
        let (address, _server) = echo_server(None).await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect(
                &serde_json::json!({
                    "url": format!("ws://127.0.0.1:{}/", address.port()),
                    "max_message_bytes": 4,
                    "idle_timeout_ms": 1_000,
                }),
                &allow(address),
            )
            .await
            .unwrap();
        let socket = opened["socket"].as_u64().unwrap();
        assert_eq!(
            clients
                .send(&serde_json::json!({ "socket": socket, "text": "too long" }))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("message_too_large")
        );
        let event = next_event(&mut clients).await;
        assert_eq!(event["type"], "closed");
        assert_eq!(event["reason"], "idle_timeout");
    }

    #[tokio::test]
    async fn the_program_closing_a_socket_frees_it_without_an_event() {
        // Oracle: `ws.close` frees the slot at once; any frame still in
        // flight for that socket is dropped rather than delivered.
        let (address, _server) = echo_server(None).await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect(
                &serde_json::json!({ "url": format!("ws://127.0.0.1:{}/", address.port()) }),
                &allow(address),
            )
            .await
            .unwrap();
        let socket = opened["socket"].as_u64().unwrap();
        clients
            .close(&serde_json::json!({ "socket": socket }))
            .unwrap();
        assert_eq!(clients.open_count(), 0);
        assert!(
            clients
                .event_for(WsNotice {
                    socket,
                    inbound: WsInbound::Text("late".to_owned()),
                })
                .is_none()
        );
        assert_eq!(
            clients
                .close(&serde_json::json!({ "socket": socket }))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("unknown_socket")
        );
    }

    async fn tcp_echo_server() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0_u8; 1024];
            loop {
                match stream.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if stream.write_all(&buffer[..read]).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });
        (address, task)
    }

    fn tcp_target(address: std::net::SocketAddr) -> serde_json::Value {
        serde_json::json!({ "host": "127.0.0.1", "port": address.port(), "protocol": "tcp" })
    }

    #[tokio::test]
    async fn a_raw_tcp_socket_echoes_bytes_and_reports_the_server_closing() {
        // Oracle: a byte echo over plain TCP to a port-listed entry. The
        // bytes come back as a `net` data event; the server going away
        // is one `closed` event.
        let (address, server) = tcp_echo_server().await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect_net(&tcp_target(address), &allow(address))
            .await
            .unwrap();
        assert_eq!(opened["protocol"], "tcp");
        let socket = opened["socket"].as_u64().unwrap();
        assert_eq!(clients.kind_of(socket), Some(SocketKind::Net));

        let sent = clients
            .send_net(&serde_json::json!({ "socket": socket, "data": "AAEC" }))
            .unwrap();
        assert_eq!(sent["bytes"], 3);
        let event = next_event(&mut clients).await;
        assert_eq!(event["cap"], "net");
        assert_eq!(event["type"], "data");
        assert_eq!(event["data"], "AAEC");

        // A WebSocket call cannot reach a raw socket.
        let error = clients
            .send(&serde_json::json!({ "socket": socket, "text": "hi" }))
            .unwrap_err();
        assert_eq!(error.reason().map(String::as_str), Some("unknown_socket"));

        server.abort();
        let event = next_event(&mut clients).await;
        assert_eq!(event["cap"], "net");
        assert_eq!(event["type"], "closed");
        assert_eq!(clients.open_count(), 0);
    }

    #[tokio::test]
    async fn a_raw_socket_needs_an_entry_that_names_its_port() {
        // Oracle: a bare host is a web entry and admits no raw socket;
        // the refusal comes before any dial.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut clients = WsClients::default();
        let error = clients
            .connect_net(
                &tcp_target(address),
                &BTreeSet::from(["127.0.0.1".to_owned()]),
            )
            .await
            .unwrap_err();
        assert_eq!(error.reason().map(String::as_str), Some("host_not_allowed"));
        let accepted = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
        assert!(accepted.is_err(), "no connection may reach the listener");
    }

    #[tokio::test]
    async fn the_program_closes_a_raw_socket_and_both_kinds_share_the_limit() {
        // Oracle: `net.close` frees the slot at once, a WebSocket close
        // cannot name a raw socket, and the per-world limit counts
        // WebSockets and raw sockets together.
        let (address, _server) = tcp_echo_server().await;
        let mut clients = WsClients::default();
        let opened = clients
            .connect_net(&tcp_target(address), &allow(address))
            .await
            .unwrap();
        let socket = opened["socket"].as_u64().unwrap();
        let error = clients
            .close(&serde_json::json!({ "socket": socket }))
            .unwrap_err();
        assert_eq!(error.reason().map(String::as_str), Some("unknown_socket"));
        clients
            .close_net(&serde_json::json!({ "socket": socket }))
            .unwrap();
        assert_eq!(clients.open_count(), 0);

        let mut servers = Vec::new();
        for _ in 0..MAX_OUTBOUND_SOCKETS_PER_WORLD {
            let (address, server) = tcp_echo_server().await;
            servers.push(server);
            clients
                .connect_net(&tcp_target(address), &allow(address))
                .await
                .unwrap();
        }
        let (address, _ws_server) = echo_server(None).await;
        let error = clients
            .connect(
                &serde_json::json!({ "url": format!("ws://127.0.0.1:{}/", address.port()) }),
                &allow(address),
            )
            .await
            .unwrap_err();
        assert_eq!(error.reason().map(String::as_str), Some("too_many_sockets"));
        clients.close_kind(SocketKind::Net);
        assert_eq!(clients.open_count(), 0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_socket_kind() -> impl Strategy<Value = SocketKind> {
        prop_oneof![Just(SocketKind::Ws), Just(SocketKind::Net)]
    }

    fn arb_ws_inbound() -> impl Strategy<Value = WsInbound> {
        prop_oneof![
            ".{0,64}".prop_map(WsInbound::Text),
            prop::collection::vec(any::<u8>(), 0..64).prop_map(WsInbound::Binary),
            prop_oneof![
                Just("peer_closed"),
                Just("idle_timeout"),
                Just("message_too_large"),
                Just("protocol_error"),
            ]
            .prop_map(WsInbound::Closed),
        ]
    }

    proptest! {
        #[test]
        fn socket_kind_capability_names_are_stable_and_distinct(kind in arb_socket_kind()) {
            match kind {
                SocketKind::Ws => {
                    prop_assert_eq!(kind.connect_cap(), "ws.connect");
                    prop_assert_eq!(kind.event_cap(), "ws");
                }
                SocketKind::Net => {
                    prop_assert_eq!(kind.connect_cap(), "net.connect");
                    prop_assert_eq!(kind.event_cap(), "net");
                }
            }
            prop_assert_ne!(SocketKind::Ws.connect_cap(), SocketKind::Net.connect_cap());
            prop_assert_ne!(SocketKind::Ws.event_cap(), SocketKind::Net.event_cap());
        }

        #[test]
        fn empty_clients_ignore_unknown_notices_and_reject_unknown_closes(
            socket in 1_u64..=u64::MAX,
            inbound in arb_ws_inbound(),
        ) {
            let mut clients = WsClients::default();
            prop_assert_eq!(clients.open_count(), 0);
            prop_assert_eq!(clients.kind_of(socket), None);
            prop_assert_eq!(clients.event_for(WsNotice { socket, inbound }), None);

            let ws_err = clients
                .close(&serde_json::json!({ "socket": socket }))
                .unwrap_err();
            prop_assert_eq!(ws_err.reason().map(String::as_str), Some("unknown_socket"));

            let net_err = clients
                .close_net(&serde_json::json!({ "socket": socket }))
                .unwrap_err();
            prop_assert_eq!(net_err.reason().map(String::as_str), Some("unknown_socket"));

            clients.close_all();
            prop_assert_eq!(clients.open_count(), 0);
        }

        #[test]
        fn empty_clients_reject_valid_ws_and_net_sends_as_unknown_socket(
            socket in 1_u64..=1_000_000_u64,
            text in "[a-zA-Z0-9 _-]{0,64}",
            payload in prop::collection::vec(any::<u8>(), 0..48),
        ) {
            let mut clients = WsClients::default();
            let ws_text_err = clients
                .send(&serde_json::json!({ "socket": socket, "text": text }))
                .unwrap_err();
            prop_assert_eq!(
                ws_text_err.reason().map(String::as_str),
                Some("unknown_socket")
            );

            let encoded = super::super::blob_encode(&payload);
            let net_err = clients
                .send_net(&serde_json::json!({ "socket": socket, "data": encoded }))
                .unwrap_err();
            prop_assert_eq!(net_err.reason().map(String::as_str), Some("unknown_socket"));
            prop_assert_eq!(clients.open_count(), 0);
        }

        #[test]
        fn closed_event_roundtrips_json_fields(
            kind in arb_socket_kind(),
            socket in any::<u64>(),
            reason in "[a-z_]{1,32}",
        ) {
            let raw = closed_event(kind.event_cap(), socket, &reason);
            let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
            prop_assert_eq!(parsed["cap"].as_str(), Some(kind.event_cap()));
            prop_assert_eq!(parsed["socket"].as_u64(), Some(socket));
            prop_assert_eq!(parsed["type"].as_str(), Some("closed"));
            prop_assert_eq!(parsed["reason"].as_str(), Some(reason.as_str()));
        }
    }
}
