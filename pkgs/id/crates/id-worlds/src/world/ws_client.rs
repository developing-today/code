//! Outbound WebSocket executor for `ws.connect`, `ws.send` and
//! `ws.close` (#21547 slice 3).
//!
//! `ws.connect` dials an allowlisted `ws://` or `wss://` URL on the
//! actor's Tokio runtime and hands back a socket id. One task per
//! socket then pumps frames both ways: messages the program sends go
//! out through a bounded queue, and messages the server sends come
//! back to the actor, which delivers each as a `{"cap":"ws",...}`
//! event. A socket closes when the program closes it, the server
//! closes it, a frame breaks the message cap, or it sits idle past its
//! timeout; every close but the program's own is reported as a
//! `closed` event with a reason.
//!
//! The allowlist is the one `http.fetch` and `http.request` use, with
//! the WebSocket URL matched as its HTTP twin. The opening handshake
//! follows no redirects, so the URL that was checked is the URL that
//! is dialled.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use id_caps::ws_connect::{
    MAX_OUTBOUND_SOCKETS_PER_WORLD, WsConnect, WsPayload, WsSend, check_negotiated_protocol,
    validate_ws_close, validate_ws_connect, validate_ws_send, ws_entry_admits,
};
use tokio::io::{AsyncRead, AsyncWrite};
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

/// What a socket's pump reports to the actor.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WsInbound {
    /// A text message from the server.
    Text(String),
    /// A binary message from the server.
    Binary(Vec<u8>),
    /// The socket closed for the reason given.
    Closed(&'static str),
}

/// One report from one socket.
#[derive(Debug)]
pub(crate) struct WsNotice {
    /// The socket id `ws.connect` returned.
    pub(crate) socket: u64,
    /// What happened.
    pub(crate) inbound: WsInbound,
}

/// What the program asked to do on an open socket.
enum Outbound {
    Message(Message),
    Close,
}

/// One open socket, as the actor holds it.
struct OpenSocket {
    outbound: mpsc::Sender<Outbound>,
    max_message_bytes: usize,
    pump: JoinHandle<()>,
}

/// Every outbound WebSocket one world holds open.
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
                outbound,
                max_message_bytes: request.max_message_bytes as usize,
                pump,
            },
        );
        Ok(serde_json::json!({ "socket": id, "protocol": protocol }))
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
        let open = self
            .sockets
            .get(&socket)
            .ok_or_else(|| CapError::bad_args_with("unknown_socket"))?;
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
        if bytes > open.max_message_bytes {
            return Err(CapError::bad_args_with("message_too_large"));
        }
        match open.outbound.try_send(Outbound::Message(message)) {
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
        let open = self
            .sockets
            .remove(&socket)
            .ok_or_else(|| CapError::bad_args_with("unknown_socket"))?;
        if open.outbound.try_send(Outbound::Close).is_err() {
            open.pump.abort();
        }
        Ok(serde_json::json!({ "socket": socket }))
    }

    /// Close every socket at once, as when the grant is withdrawn.
    pub(crate) fn close_all(&mut self) {
        for (_, open) in std::mem::take(&mut self.sockets) {
            if open.outbound.try_send(Outbound::Close).is_err() {
                open.pump.abort();
            }
        }
    }

    /// Turn a report into the event the program receives, or `None`
    /// when the socket is no longer the program's (it closed it). A
    /// message too large for one event closes its socket and reports
    /// that instead.
    pub(crate) fn event_for(&mut self, notice: WsNotice) -> Option<String> {
        if !self.sockets.contains_key(&notice.socket) {
            return None;
        }
        let socket = notice.socket;
        let event = match notice.inbound {
            WsInbound::Text(text) => {
                serde_json::json!({ "cap": "ws", "socket": socket, "type": "text", "text": text })
            }
            WsInbound::Binary(data) => serde_json::json!({
                "cap": "ws",
                "socket": socket,
                "type": "binary",
                "data": super::blob_encode(&data),
            }),
            WsInbound::Closed(reason) => {
                self.forget(socket);
                return Some(closed_event(socket, reason));
            }
        }
        .to_string();
        if event.len() > MAX_EVENT_BYTES {
            if let Some(open) = self.sockets.remove(&socket)
                && open.outbound.try_send(Outbound::Close).is_err()
            {
                open.pump.abort();
            }
            return Some(closed_event(socket, "message_too_large"));
        }
        Some(event)
    }

    fn forget(&mut self, socket: u64) {
        if let Some(open) = self.sockets.remove(&socket) {
            open.pump.abort();
        }
    }
}

fn closed_event(socket: u64, reason: &str) -> String {
    serde_json::json!({ "cap": "ws", "socket": socket, "type": "closed", "reason": reason })
        .to_string()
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
}
