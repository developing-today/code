//! The `ws.connect` and `net.connect` request contracts (#21547).
//!
//! Protocol viewers and bridges used to reach remote sockets only
//! through host-side proxy routes. This module is the pure half of
//! both capabilities and their `send` and `close` companions: what a
//! program may ask to dial or write, checked before any connection is
//! made. id-worlds runs them (`world/ws_client.rs`).
//!
//! Both reuse the `http.fetch` operator allowlist (#1062) and its
//! exact `host[:port]` match. A `ws://` URL is matched as `http://`
//! and a `wss://` URL as `https://`, so a bare entry admits only the
//! default port (80 or 443). A `net.connect` target has no scheme
//! and so no default port: only an entry that names the port admits
//! it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::http_fetch_url::{
    http_fetch_entry_admits, normalize_http_fetch_host, validate_http_fetch_entry,
};
use crate::world_caps::{CapError, MAX_HTTP_FETCH_URL_BYTES};

/// The capability that opens an outbound WebSocket.
pub const WS_CONNECT_CAP: &str = "ws.connect";

/// The most subprotocols a program may offer on one connection.
pub const MAX_WS_CONNECT_PROTOCOLS: usize = 8;

/// The longest subprotocol name, in bytes.
pub const MAX_WS_PROTOCOL_BYTES: usize = 64;

/// The largest message a program may ask to receive, in bytes. It
/// matches the host's own WebSocket endpoints (`MAX_FRAME_BYTES`).
pub const MAX_WS_CLIENT_MESSAGE_BYTES: u32 = 1024 * 1024;

/// The message cap when a program names none, in bytes.
pub const DEFAULT_WS_CLIENT_MESSAGE_BYTES: u32 = 64 * 1024;

/// The shortest idle timeout a program may ask for, in milliseconds.
pub const MIN_WS_IDLE_TIMEOUT_MS: u64 = 1_000;

/// The longest idle timeout a program may ask for, in milliseconds.
/// A connection with no traffic for this long is closed, so an
/// abandoned socket cannot hold a slot for ever.
pub const MAX_WS_IDLE_TIMEOUT_MS: u64 = 300_000;

/// The idle timeout when a program names none, in milliseconds.
pub const DEFAULT_WS_IDLE_TIMEOUT_MS: u64 = 60_000;

/// The most outbound sockets, of both kinds, one world may hold open.
pub const MAX_OUTBOUND_SOCKETS_PER_WORLD: usize = 8;

/// The arguments a program sends with a `ws.connect`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WsConnectArgs {
    /// The `ws://` or `wss://` URL to dial.
    pub url: String,
    /// Subprotocols to offer in `Sec-WebSocket-Protocol`, most
    /// preferred first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocols: Vec<String>,
    /// The largest message to accept, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_message_bytes: Option<u32>,
    /// How long the connection may sit idle, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_timeout_ms: Option<u64>,
}

/// A `ws.connect` that passed every check, ready for the executor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsConnect {
    /// The URL, as the program gave it.
    pub url: String,
    /// The URL's normalized host.
    pub host: String,
    /// The subprotocols to offer, in the program's order.
    pub protocols: Vec<String>,
    /// The largest message to accept, in bytes.
    pub max_message_bytes: u32,
    /// The idle timeout, in milliseconds.
    pub idle_timeout_ms: u64,
}

/// Check `ws.connect` arguments and return the connection they
/// describe.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason names the rule broken:
/// `malformed_args`, `malformed_url`, `too_many_protocols`,
/// `protocol_invalid`, `duplicate_protocol`,
/// `message_cap_out_of_range` or `idle_timeout_out_of_range`.
pub fn validate_ws_connect(args: &serde_json::Value) -> Result<WsConnect, CapError> {
    let args: WsConnectArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    let host =
        validate_ws_url(&args.url).ok_or_else(|| CapError::bad_args_with("malformed_url"))?;
    if args.protocols.len() > MAX_WS_CONNECT_PROTOCOLS {
        return Err(CapError::bad_args_with("too_many_protocols"));
    }
    let mut seen = BTreeSet::new();
    for protocol in &args.protocols {
        if !protocol_is_token(protocol) {
            return Err(CapError::bad_args_with("protocol_invalid"));
        }
        // Subprotocol names compare case-sensitively (RFC 6455
        // §11.3.4), so only an exact repeat is a duplicate.
        if !seen.insert(protocol.as_str()) {
            return Err(CapError::bad_args_with("duplicate_protocol"));
        }
    }
    let max_message_bytes = args
        .max_message_bytes
        .unwrap_or(DEFAULT_WS_CLIENT_MESSAGE_BYTES);
    if max_message_bytes == 0 || max_message_bytes > MAX_WS_CLIENT_MESSAGE_BYTES {
        return Err(CapError::bad_args_with("message_cap_out_of_range"));
    }
    let idle_timeout_ms = args.idle_timeout_ms.unwrap_or(DEFAULT_WS_IDLE_TIMEOUT_MS);
    if !(MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS).contains(&idle_timeout_ms) {
        return Err(CapError::bad_args_with("idle_timeout_out_of_range"));
    }
    Ok(WsConnect {
        url: args.url,
        host,
        protocols: args.protocols,
        max_message_bytes,
        idle_timeout_ms,
    })
}

/// Check a WebSocket URL and return its normalized host.
///
/// Only `ws` and `wss` URLs with a host pass. Credentials and
/// fragments are refused: RFC 6455 §3 gives a WebSocket URL no fragment, and
/// credentials in a URL leak into logs.
#[must_use]
pub fn validate_ws_url(url: &str) -> Option<String> {
    if url.is_empty() || url.len() > MAX_HTTP_FETCH_URL_BYTES {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "ws" | "wss") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return None;
    }
    parsed.host_str().map(normalize_http_fetch_host)
}

/// Whether one allowlist entry admits a WebSocket URL.
///
/// The URL is matched as its HTTP twin (`ws` as `http`, `wss` as `https`), so
/// the same entry admits `wss://host/` and `https://host/`. The
/// executor's opening handshake follows no redirects, so this one check
/// covers the host it dials.
#[must_use]
pub fn ws_entry_admits(entry: &str, url: &str) -> bool {
    if validate_ws_url(url).is_none() {
        return false;
    }
    let Ok(mut twin) = url::Url::parse(url) else {
        return false;
    };
    let scheme = if twin.scheme() == "wss" {
        "https"
    } else {
        "http"
    };
    // `Url::port` stays `None` for the twin when the WebSocket URL
    // used its default port, because 80 and 443 are the defaults of
    // both pairs.
    if twin.set_scheme(scheme).is_err() {
        return false;
    }
    http_fetch_entry_admits(entry, twin.as_str())
}

/// Check the subprotocol a server chose against what was offered.
///
/// See RFC 6455 §4.1. A server may choose none of them. It may not
/// choose one that was not offered, and it may not choose one when
/// none was offered.
///
/// # Errors
///
/// `protocol_not_offered`, a failed [`CapError`]: the executor
/// closes the connection before the program sees a frame.
pub fn check_negotiated_protocol(
    offered: &[String],
    selected: Option<&str>,
) -> Result<Option<String>, CapError> {
    match selected {
        None => Ok(None),
        Some(chosen) if offered.iter().any(|protocol| protocol == chosen) => {
            Ok(Some(chosen.to_owned()))
        }
        Some(_) => Err(CapError::failed_with("protocol_not_offered")),
    }
}

/// Whether `name` is a subprotocol token (RFC 6455 §4.1, RFC 9110
/// token) of at most [`MAX_WS_PROTOCOL_BYTES`] bytes.
fn protocol_is_token(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_WS_PROTOCOL_BYTES
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// The transport a `net.connect` opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetProtocol {
    /// TLS over TCP, the certificate checked against the host name.
    #[default]
    Tls,
    /// Plain TCP. Only for hosts an operator lists with a port, as
    /// every `net.connect` target must be.
    Tcp,
}

/// The arguments a program sends with a `net.connect`, as the
/// catalog declares them: host, port and an optional protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetConnectArgs {
    /// The host to dial: a name, an IPv4 address, or an IPv6
    /// address with or without brackets.
    pub host: String,
    /// The port to dial.
    pub port: u32,
    /// `tls` (the default) or `tcp`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
}

/// A `net.connect` that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetConnect {
    /// The target in the allowlist's form, `host:port`, with an
    /// IPv6 host in brackets.
    pub entry: String,
    /// The normalized host, without brackets.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The transport.
    pub protocol: NetProtocol,
}

/// Check `net.connect` arguments and return the target they name.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason is `malformed_args`,
/// `host_invalid`, `port_invalid` or `protocol_not_allowed`.
pub fn validate_net_connect(args: &serde_json::Value) -> Result<NetConnect, CapError> {
    let args: NetConnectArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    let port = u16::try_from(args.port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| CapError::bad_args_with("port_invalid"))?;
    let protocol = match args.protocol.as_deref() {
        None | Some("tls") => NetProtocol::Tls,
        Some("tcp") => NetProtocol::Tcp,
        Some(_) => return Err(CapError::bad_args_with("protocol_not_allowed")),
    };
    let bare = args
        .host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(&args.host);
    if bare.is_empty() || (bare.contains(':') && bare.parse::<std::net::Ipv6Addr>().is_err()) {
        return Err(CapError::bad_args_with("host_invalid"));
    }
    let spelled = if bare.contains(':') {
        format!("[{bare}]:{port}")
    } else {
        format!("{bare}:{port}")
    };
    let entry = validate_http_fetch_entry(&spelled)
        .map_err(|_error| CapError::bad_args_with("host_invalid"))?;
    Ok(NetConnect {
        entry,
        host: normalize_http_fetch_host(bare),
        port,
        protocol,
    })
}

/// Whether one allowlist entry admits a `net.connect` target. The
/// entry must name the port: a bare host is a web entry, and admits
/// no raw socket.
#[must_use]
pub fn net_entry_admits(entry: &str, target: &NetConnect) -> bool {
    validate_http_fetch_entry(entry).is_ok_and(|canonical| canonical == target.entry)
}

/// The capability that writes bytes to an open outbound raw socket.
pub const NET_SEND_CAP: &str = "net.send";

/// The capability that closes an outbound raw socket.
pub const NET_CLOSE_CAP: &str = "net.close";

/// The most bytes one `net.send` may write.
pub const MAX_NET_SEND_BYTES: usize = 64 * 1024;

/// The most bytes one inbound `net` event carries. A longer read is
/// split across events.
pub const MAX_NET_READ_CHUNK_BYTES: usize = 16 * 1024;

/// The arguments a program sends with a `net.send`: the socket the
/// `net.connect` result named and the bytes, standard base64.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetSendArgs {
    /// The socket id from the `net.connect` result.
    pub socket: u64,
    /// The bytes to write, standard base64.
    pub data: String,
}

/// Check a `net.send` and return the socket and the still-encoded
/// bytes. The executor decodes them.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason is `malformed_args` or
/// `message_too_large`.
pub fn validate_net_send(args: &serde_json::Value) -> Result<(u64, String), CapError> {
    let args: NetSendArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    if args.data.len() / 4 * 3 > MAX_NET_SEND_BYTES {
        return Err(CapError::bad_args_with("message_too_large"));
    }
    Ok((args.socket, args.data))
}

/// Check a `net.close` and return the socket it names. The shape is
/// the same as `ws.close`.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason is `malformed_args`.
pub fn validate_net_close(args: &serde_json::Value) -> Result<u64, CapError> {
    validate_ws_close(args)
}

/// The capability that sends one message on an open outbound WebSocket.
pub const WS_SEND_CAP: &str = "ws.send";

/// The capability that closes an outbound WebSocket.
pub const WS_CLOSE_CAP: &str = "ws.close";

/// The arguments a program sends with a `ws.send`: the socket the
/// `ws.connect` result named, and exactly one of `text` (a text
/// message) or `data` (a binary message, standard base64).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WsSendArgs {
    /// The socket id from the `ws.connect` result.
    pub socket: u64,
    /// A text message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A binary message, standard base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// The message of a `ws.send` that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsPayload {
    /// A text message.
    Text(String),
    /// A binary message, still base64: the executor decodes it.
    Base64(String),
}

/// A `ws.send` that passed every check, ready for the executor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsSend {
    /// The socket to send on.
    pub socket: u64,
    /// The message.
    pub payload: WsPayload,
}

/// Check a `ws.send`. The message is checked against the largest
/// cap a connection may have ([`MAX_WS_CLIENT_MESSAGE_BYTES`]); a
/// base64 message is measured by the bytes it decodes to at most.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason is `malformed_args`,
/// `one_of_text_or_data` or `message_too_large`.
pub fn validate_ws_send(args: &serde_json::Value) -> Result<WsSend, CapError> {
    let args: WsSendArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    let cap = MAX_WS_CLIENT_MESSAGE_BYTES as usize;
    let payload = match (args.text, args.data) {
        (Some(text), None) => {
            if text.len() > cap {
                return Err(CapError::bad_args_with("message_too_large"));
            }
            WsPayload::Text(text)
        }
        (None, Some(data)) => {
            if data.len() / 4 * 3 > cap {
                return Err(CapError::bad_args_with("message_too_large"));
            }
            WsPayload::Base64(data)
        }
        _ => return Err(CapError::bad_args_with("one_of_text_or_data")),
    };
    Ok(WsSend {
        socket: args.socket,
        payload,
    })
}

/// The arguments a program sends with a `ws.close`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WsCloseArgs {
    /// The socket id from the `ws.connect` result.
    pub socket: u64,
}

/// Check a `ws.close` and return the socket it names.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason is `malformed_args`.
pub fn validate_ws_close(args: &serde_json::Value) -> Result<u64, CapError> {
    let args: WsCloseArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    Ok(args.socket)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ws_refusal(args: &serde_json::Value) -> CapError {
        validate_ws_connect(args).expect_err("connect must be refused")
    }

    #[test]
    fn net_send_takes_base64_within_the_cap() {
        assert_eq!(
            validate_net_send(&serde_json::json!({"socket": 2, "data": "aGk="})).unwrap(),
            (2, "aGk=".to_owned())
        );
        let huge = "A".repeat((MAX_NET_SEND_BYTES / 3 + 1) * 4);
        assert_eq!(
            validate_net_send(&serde_json::json!({"socket": 2, "data": huge}))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("message_too_large")
        );
        assert_eq!(
            validate_net_send(&serde_json::json!({"socket": 2, "text": "hi"}))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("malformed_args")
        );
        assert_eq!(
            validate_net_close(&serde_json::json!({"socket": 4})).unwrap(),
            4
        );
    }

    #[test]
    fn ws_send_takes_exactly_one_message() {
        let text = validate_ws_send(&serde_json::json!({"socket": 3, "text": "hi"})).unwrap();
        assert_eq!(text.socket, 3);
        assert_eq!(text.payload, WsPayload::Text("hi".to_owned()));
        let data = validate_ws_send(&serde_json::json!({"socket": 3, "data": "aGk="})).unwrap();
        assert_eq!(data.payload, WsPayload::Base64("aGk=".to_owned()));
        for args in [
            serde_json::json!({"socket": 3}),
            serde_json::json!({"socket": 3, "text": "a", "data": "YQ=="}),
        ] {
            assert_eq!(
                validate_ws_send(&args)
                    .unwrap_err()
                    .reason()
                    .map(String::as_str),
                Some("one_of_text_or_data")
            );
        }
        assert_eq!(
            validate_ws_send(&serde_json::json!({"text": "hi"}))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("malformed_args")
        );
        let huge = "a".repeat(MAX_WS_CLIENT_MESSAGE_BYTES as usize + 1);
        assert_eq!(
            validate_ws_send(&serde_json::json!({"socket": 1, "text": huge}))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("message_too_large")
        );
    }

    #[test]
    fn ws_close_names_one_socket() {
        assert_eq!(
            validate_ws_close(&serde_json::json!({"socket": 9})).unwrap(),
            9
        );
        assert_eq!(
            validate_ws_close(&serde_json::json!({"socket": 9, "code": 1000}))
                .unwrap_err()
                .reason()
                .map(String::as_str),
            Some("malformed_args")
        );
    }

    #[test]
    fn a_bare_ws_url_takes_the_defaults() {
        let connect =
            validate_ws_connect(&json!({"url": "wss://Feed.Example.com/live"})).expect("valid");
        assert_eq!(connect.host, "feed.example.com");
        assert_eq!(connect.protocols, Vec::<String>::new());
        assert_eq!(connect.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        assert_eq!(connect.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
    }

    #[test]
    fn protocols_are_tokens_offered_once() {
        let connect = validate_ws_connect(&json!({
            "url": "wss://example.com/graphql",
            "protocols": ["graphql-transport-ws", "graphql-ws"],
        }))
        .expect("valid");
        assert_eq!(
            connect.protocols,
            vec!["graphql-transport-ws", "graphql-ws"]
        );
        for bad in ["", "has space", "comma,list", "\u{e9}"] {
            assert_eq!(
                ws_refusal(&json!({"url": "ws://example.com/", "protocols": [bad]})),
                CapError::bad_args_with("protocol_invalid"),
                "{bad:?}"
            );
        }
        assert_eq!(
            ws_refusal(&json!({"url": "ws://example.com/", "protocols": ["a", "a"]})),
            CapError::bad_args_with("duplicate_protocol")
        );
        let many: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
            .map(|n| format!("p{n}"))
            .collect();
        assert_eq!(
            ws_refusal(&json!({"url": "ws://example.com/", "protocols": many})),
            CapError::bad_args_with("too_many_protocols")
        );
    }

    #[test]
    fn bounds_are_checked() {
        for cap in [0, MAX_WS_CLIENT_MESSAGE_BYTES + 1] {
            assert_eq!(
                ws_refusal(&json!({"url": "ws://example.com/", "max_message_bytes": cap})),
                CapError::bad_args_with("message_cap_out_of_range")
            );
        }
        for timeout in [MIN_WS_IDLE_TIMEOUT_MS - 1, MAX_WS_IDLE_TIMEOUT_MS + 1] {
            assert_eq!(
                ws_refusal(&json!({"url": "ws://example.com/", "idle_timeout_ms": timeout})),
                CapError::bad_args_with("idle_timeout_out_of_range")
            );
        }
    }

    #[test]
    fn only_plain_ws_urls_pass() {
        for url in [
            "https://example.com/",
            "ws://user:pw@example.com/",
            "wss://example.com/#frag",
            "ws://",
        ] {
            assert_eq!(
                ws_refusal(&json!({"url": url})),
                CapError::bad_args_with("malformed_url"),
                "{url}"
            );
        }
        assert_eq!(
            ws_refusal(&json!({"url": "ws://example.com/", "origin": "x"})),
            CapError::bad_args_with("malformed_args")
        );
    }

    #[test]
    fn ws_urls_match_the_allowlist_as_their_http_twins() {
        assert!(ws_entry_admits("example.com", "wss://example.com/live"));
        assert!(ws_entry_admits("example.com", "ws://EXAMPLE.com:80/"));
        assert!(!ws_entry_admits("example.com", "wss://example.com:8443/"));
        assert!(ws_entry_admits(
            "example.com:8443",
            "wss://example.com:8443/"
        ));
        assert!(!ws_entry_admits("example.com", "wss://evil.example/"));
        assert!(!ws_entry_admits("example.com", "https://example.com/"));
    }

    #[test]
    fn the_server_may_only_choose_an_offered_protocol() {
        let offered = vec!["graphql-transport-ws".to_owned()];
        assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
        assert_eq!(
            check_negotiated_protocol(&offered, Some("graphql-transport-ws")),
            Ok(Some("graphql-transport-ws".to_owned()))
        );
        assert_eq!(
            check_negotiated_protocol(&offered, Some("chat")),
            Err(CapError::failed_with("protocol_not_offered"))
        );
        assert_eq!(
            check_negotiated_protocol(&[], Some("chat")),
            Err(CapError::failed_with("protocol_not_offered"))
        );
    }

    #[test]
    fn net_connect_names_a_host_port_and_transport() {
        let target =
            validate_net_connect(&json!({"host": "Gopher.Example", "port": 70, "protocol": "tcp"}))
                .expect("valid");
        assert_eq!(target.entry, "gopher.example:70");
        assert_eq!(target.protocol, NetProtocol::Tcp);
        let v6 = validate_net_connect(&json!({"host": "::1", "port": 1965})).expect("valid");
        assert_eq!(v6.entry, "[::1]:1965");
        assert_eq!(v6.protocol, NetProtocol::Tls);
        assert!(net_entry_admits("GOPHER.example:70", &target));
        assert!(net_entry_admits("[::1]:1965", &v6));
        // A bare host admits no raw socket, and another port is
        // another target.
        assert!(!net_entry_admits("gopher.example", &target));
        assert!(!net_entry_admits("gopher.example:71", &target));
    }

    #[test]
    fn bad_net_connect_arguments_are_refused() {
        let refusal = |args: serde_json::Value| validate_net_connect(&args).expect_err("refused");
        for port in [0, 65_536] {
            assert_eq!(
                refusal(json!({"host": "example.com", "port": port})),
                CapError::bad_args_with("port_invalid")
            );
        }
        assert_eq!(
            refusal(json!({"host": "example.com", "port": 22, "protocol": "udp"})),
            CapError::bad_args_with("protocol_not_allowed")
        );
        for host in [
            "",
            "a b",
            "http://x",
            "user@x",
            "*.example",
            "example.com:80",
            "[]",
        ] {
            assert_eq!(
                refusal(json!({"host": host, "port": 22})),
                CapError::bad_args_with("host_invalid"),
                "{host:?}"
            );
        }
        assert_eq!(
            refusal(json!({"host": "example.com", "port": 22, "tls": true})),
            CapError::bad_args_with("malformed_args")
        );
    }
}
