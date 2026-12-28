//! WebSocket streaming search (#34352): `GET /v1/search/stream`.
//! Rehomed verbatim copy of pkgs/atlas-search's server_ws.rs (#34352):
//! the streaming door must behave identically under either name, so
//! mirror every change in both copies. Drift guard:
//! .github/scripts/check-fleet-search-parity.sh.
//! Protocol (all frames are JSON text frames):
//!
//! 1. The client opens the socket (upgrade + bearer auth, same
//!    client table as every /v1 route) and sends ONE text frame:
//!    the `SearchRequest` JSON — the same shape `POST /v1/search`
//!    takes.
//! 2. The server answers with a `meta` frame reporting whether
//!    streaming ACTIVATED for this request's profile (rule below)
//!    or is running on-request only.
//! 3. `shard` frames report each shard's pulled prefix as the
//!    fan-out lands it (a later frame for a shard replaces the
//!    earlier one); `branch` frames mark branch completion.
//! 4. A `final` frame carries the first page — byte-identical to
//!    the one-shot page for the same effective request — plus the
//!    merge proofs. The server then closes the socket.
//!
//! Cancellation: the client closes the socket — user cancels,
//! edits the search (the requery supersedes), selects a result,
//! closes the window; on the wire these are all the same close.
//! The close sets the search's cancel flag, which the fan-out
//! checks before every round and while waiting on one: no new
//! shard statement is dispatched, in-flight results are
//! discarded, and the search thread ends without writing
//! anything anywhere (streaming searches are never deduped or
//! result-cached). A second request frame on one socket is a
//! protocol error with the same effect. There is no resume: a
//! new search is a new socket.
//!
//! Activation rule — streaming is the right transport when the
//! fan-out is slow or partial, which the request's own profile
//! predicts:
//!
//! * any session-level filter is set (kind/topic/project/client/
//!   since/until or a generic dimension): the query routes to the
//!   monolith fallback, per-shard pages do not exist, and the
//!   stream's value is prompt cancellation of a full-corpus scan;
//! * a corpus scope is set: selection narrows the fan-out to a
//!   subset of shards, whose arrivals are the interesting signal;
//! * a deep pull: k >= 26 or pool >= 200 (the defaults are
//!   10/100) — the threshold merge runs extra rounds and each
//!   round's pages are worth showing as they land;
//! * the effective ceiling (after the client-cap clamp) is
//!   secret-bearing: the secret tier's shards answer from the
//!   slowest storage and callers should see partial progress.
//!
//! Otherwise the search runs one-shot-fast in practice; the meta
//! frame says so (`activated: false`), and a client that opened
//! the socket anyway still gets the full frame sequence —
//! activation governs whether consumers SHOULD open the socket,
//! never whether it works.
//!
//! The WebSocket framing is implemented in-tree (RFC 6455 subset:
//! text/close/ping/pong, fragmentation reassembly, client masking)
//! with SHA-1 and base64 also in-tree, so both server copies stay
//! dependency-identical.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use atlas_core::backend::BranchStreamEvent;
use atlas_proto::{SearchRequest, Sensitivity as ProtoSensitivity};
use serde_json::{Value as Json, json};

use super::server_http::{HttpRequest, HttpResponse, write_response};
use super::{ClientConfig, JobManager, ServerError, ServerInner, StreamOutcome};

// ------------------------------------------------------------ SHA-1 ----

/// SHA-1 (FIPS 180-1), for the RFC 6455 accept key only.
struct Sha1 {
    state: [u32; 5],
    buf: [u8; 64],
    buflen: usize,
    total: u64,
}

impl Sha1 {
    fn new() -> Sha1 {
        Sha1 {
            state: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            buf: [0; 64],
            buflen: 0,
            total: 0,
        }
    }

    fn compress(&mut self, block: &[u8]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (
            self.state[0],
            self.state[1],
            self.state[2],
            self.state[3],
            self.state[4],
        );
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buflen > 0 {
            let take = (64 - self.buflen).min(data.len());
            self.buf[self.buflen..self.buflen + take].copy_from_slice(&data[..take]);
            self.buflen += take;
            data = &data[take..];
            if self.buflen == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buflen = 0;
            }
        }
        while data.len() >= 64 {
            self.compress(&data[..64]);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buflen = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 20] {
        let bitlen = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buflen != 56 {
            self.update(&[0]);
        }
        // The length append must not recount itself as message.
        self.total = self.total.wrapping_sub(8);
        self.update(&bitlen.to_be_bytes());
        let mut out = [0u8; 20];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(data);
    h.finalize()
}

// ----------------------------------------------------------- base64 ----

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The RFC 6455 accept key for a client's `Sec-WebSocket-Key`.
pub(super) fn accept_key(client_key: &str) -> String {
    let mut material = client_key.as_bytes().to_vec();
    material.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64_encode(&sha1(&material))
}

// ------------------------------------------------------------ frames ----

const OP_TEXT: u8 = 0x1;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

enum ClientSignal {
    /// One complete text message (fragments reassembled).
    Text(String),
    /// A close frame, a protocol error, or a vanished peer: every
    /// consumer-side end means the same thing — cancel.
    Closed,
}

fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut head = vec![0x80 | opcode];
    match payload.len() {
        0..=125 => head.push(payload.len() as u8),
        126..=65535 => {
            head.push(126);
            head.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        _ => {
            head.push(127);
            head.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
    }
    stream.write_all(&head)?;
    stream.write_all(payload)?;
    stream.flush()
}

fn write_text(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    write_frame(stream, OP_TEXT, text.as_bytes())
}

/// Read one client frame. Pings are answered in-line (through the
/// shared writer) and never surface; a close frame, EOF, an
/// unmasked frame, or a malformed header all read as `Closed` —
/// the only safe reading of a peer that stops speaking the
/// protocol is that the search is over.
fn read_client_message(reader: &mut TcpStream, writer: &Arc<Mutex<TcpStream>>) -> ClientSignal {
    let mut assembled: Vec<u8> = Vec::new();
    loop {
        let mut h = [0u8; 2];
        if reader.read_exact(&mut h).is_err() {
            return ClientSignal::Closed;
        }
        let fin = h[0] & 0x80 != 0;
        let opcode = h[0] & 0x0F;
        let masked = h[1] & 0x80 != 0;
        let mut len = (h[1] & 0x7F) as u64;
        if !masked {
            return ClientSignal::Closed;
        }
        match len {
            126 => {
                let mut ext = [0u8; 2];
                if reader.read_exact(&mut ext).is_err() {
                    return ClientSignal::Closed;
                }
                len = u16::from_be_bytes(ext) as u64;
            }
            127 => {
                let mut ext = [0u8; 8];
                if reader.read_exact(&mut ext).is_err() {
                    return ClientSignal::Closed;
                }
                len = u64::from_be_bytes(ext);
            }
            _ => {}
        }
        if len > 16 * 1024 * 1024 {
            return ClientSignal::Closed;
        }
        let mut mask = [0u8; 4];
        if reader.read_exact(&mut mask).is_err() {
            return ClientSignal::Closed;
        }
        let mut payload = vec![0u8; len as usize];
        if reader.read_exact(&mut payload).is_err() {
            return ClientSignal::Closed;
        }
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        match opcode {
            OP_PING => {
                if let Ok(mut w) = writer.lock() {
                    let _ = write_frame(&mut w, OP_PONG, &payload);
                }
            }
            OP_PONG => {}
            OP_CLOSE => return ClientSignal::Closed,
            OP_TEXT | 0x0 => {
                assembled.extend_from_slice(&payload);
                if assembled.len() > 16 * 1024 * 1024 {
                    return ClientSignal::Closed;
                }
                if fin {
                    return ClientSignal::Text(String::from_utf8_lossy(&assembled).into_owned());
                }
            }
            _ => return ClientSignal::Closed,
        }
    }
}

// --------------------------------------------------------- activation ----

/// The streaming activation rule (module docs): does this
/// request's profile make the fan-out slow or partial enough that
/// streaming is the right transport?
fn stream_activated(req: &SearchRequest, client: &ClientConfig) -> (bool, &'static str) {
    let f = &req.filters;
    if !f.kind.is_empty()
        || !f.topic.is_empty()
        || !f.project.is_empty()
        || !f.client.is_empty()
        || f.since.is_some()
        || f.until.is_some()
        || !f.dimensions.is_empty()
    {
        return (
            true,
            "session-level filters: served by the monolith fallback, where the stream carries cancellation rather than per-shard pages",
        );
    }
    if !req.corpora.is_empty() {
        return (
            true,
            "corpus scope: the fan-out covers a subset of shards, whose arrivals are the signal",
        );
    }
    if req.k >= 26 || req.pool >= 200 {
        return (
            true,
            "deep pull: the threshold merge runs extra rounds, and each round's pages are worth streaming",
        );
    }
    if req.ceiling.clamped_to(client.ceiling_cap) == ProtoSensitivity::Sensitive {
        return (
            true,
            "secret-bearing effective ceiling: the secret tier answers from the slowest storage",
        );
    }
    (
        false,
        "shallow unfiltered fan-out at the default depth: one-shot is the right transport; streaming on request",
    )
}

// -------------------------------------------------------------- serve ----

/// Is this request a WebSocket upgrade for the streaming door?
pub(super) fn is_stream_upgrade(req: &HttpRequest) -> bool {
    req.method == "GET"
        && req.path == "/v1/search/stream"
        && req
            .headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
        && req.headers.contains_key("sec-websocket-key")
}

enum LoopMsg {
    Event(BranchStreamEvent),
    Client(ClientSignal),
    Done(Result<StreamOutcome, ServerError>),
}

/// Own one streaming connection from the upgrade request to the
/// close. Runs on the connection's thread; the search itself runs
/// on a spawned thread so the socket loop stays responsive to a
/// close while the fan-out is mid-round.
pub(super) fn serve_stream(inner: &ServerInner, mut stream: TcpStream, req: &HttpRequest) {
    let client = match inner.require_client(req) {
        Ok(c) => c,
        Err(e) => {
            let response = HttpResponse::from_error(&e);
            write_response(&mut stream, &response);
            return;
        }
    };
    let Some(key) = req.headers.get("sec-websocket-key") else {
        return;
    };
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(key)
    );
    if stream.write_all(handshake.as_bytes()).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_nodelay(true);
    let writer = Arc::new(Mutex::new(stream));
    let Ok(mut reader) = writer
        .lock()
        .map(|w| w.try_clone())
        .unwrap_or_else(|_| Err(std::io::Error::other("lock poisoned")))
    else {
        return;
    };

    let (tx, rx) = mpsc::channel::<LoopMsg>();
    {
        let tx = tx.clone();
        let writer = Arc::clone(&writer);
        std::thread::spawn(move || {
            loop {
                match read_client_message(&mut reader, &writer) {
                    signal @ ClientSignal::Text(_) => {
                        if tx.send(LoopMsg::Client(signal)).is_err() {
                            return;
                        }
                    }
                    ClientSignal::Closed => {
                        let _ = tx.send(LoopMsg::Client(ClientSignal::Closed));
                        return;
                    }
                }
            }
        });
    }

    // The one request frame.
    let request: SearchRequest = loop {
        match rx.recv() {
            Ok(LoopMsg::Client(ClientSignal::Text(text))) => {
                match serde_json::from_str::<SearchRequest>(&text) {
                    Ok(r) => break r,
                    Err(e) => {
                        send_json(
                            &writer,
                            &json!({
                                "type": "error",
                                "error": {"code": "bad_request", "message": format!("invalid search request: {e}")},
                            }),
                        );
                        close_socket(&writer);
                        return;
                    }
                }
            }
            Ok(LoopMsg::Client(ClientSignal::Closed)) => return,
            Ok(_) => continue,
            Err(_) => return,
        }
    };

    let (activated, reason) = stream_activated(&request, &client);
    if !send_json(
        &writer,
        &json!({
            "type": "meta",
            "activated": activated,
            "reason": reason,
            "mode": request.mode.name(),
        }),
    ) {
        return;
    }

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let manager: Arc<JobManager> = Arc::clone(&inner.manager);
        let cancel = Arc::clone(&cancel);
        let tx = tx.clone();
        let sink_tx = tx.clone();
        let sink = move |ev: BranchStreamEvent| {
            let _ = sink_tx.send(LoopMsg::Event(ev));
        };
        std::thread::spawn(move || {
            let out = manager.stream_search(&client, request, &cancel, &sink);
            let _ = tx.send(LoopMsg::Done(out));
        });
    }
    drop(tx);

    loop {
        match rx.recv() {
            Ok(LoopMsg::Event(ev)) => {
                let frame = match &ev {
                    BranchStreamEvent::ShardPage {
                        shard,
                        tier,
                        round,
                        hits,
                        deepest_dist,
                        exhausted,
                    } => json!({
                        "type": "shard",
                        "shard": shard,
                        "tier": tier.name(),
                        "round": round,
                        "hits": hits.iter().map(|h| json!({
                            "chunk_id": h.chunk_id,
                            "dist": h.dist,
                        })).collect::<Vec<_>>(),
                        "deepest_dist": deepest_dist,
                        "exhausted": exhausted,
                    }),
                    BranchStreamEvent::BranchDone { branch, hits } => json!({
                        "type": "branch",
                        "branch": branch,
                        "hits": hits,
                    }),
                };
                if !send_json(&writer, &frame) {
                    cancel.store(true, Ordering::SeqCst);
                    return;
                }
            }
            Ok(LoopMsg::Client(ClientSignal::Closed)) => {
                // THE cancellation: user cancel, requery
                // supersede, result select, window close — all
                // the same close on the wire. No new shard work
                // starts; the search thread discards its outcome.
                cancel.store(true, Ordering::SeqCst);
                return;
            }
            Ok(LoopMsg::Client(ClientSignal::Text(_))) => {
                send_json(
                    &writer,
                    &json!({
                        "type": "error",
                        "error": {"code": "protocol", "message": "one search per socket; open a new socket for a new search"},
                    }),
                );
                cancel.store(true, Ordering::SeqCst);
                close_socket(&writer);
                return;
            }
            Ok(LoopMsg::Done(Ok(outcome))) => {
                let proofs: Vec<Json> = outcome
                    .proofs
                    .iter()
                    .map(|p| {
                        json!({
                            "model": p.model,
                            "global_top_k": p.global_top_k,
                            "cutoff_dist": p.cutoff_dist,
                            "rounds": p.rounds,
                            "shards": p.shards.iter().map(|s| json!({
                                "shard": s.shard,
                                "pulled": s.pulled,
                                "deepest_dist": s.deepest_dist,
                                "exhausted": s.exhausted,
                                "settled": s.settled,
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                let page = serde_json::to_value(&outcome.page).unwrap_or(Json::Null);
                send_json(
                    &writer,
                    &json!({"type": "final", "page": page, "merge_proofs": proofs}),
                );
                close_socket(&writer);
                return;
            }
            Ok(LoopMsg::Done(Err(e))) => {
                if e.body.error.code != "stream_cancelled" {
                    send_json(
                        &writer,
                        &json!({
                            "type": "error",
                            "error": {"code": e.body.error.code, "message": e.body.error.message},
                        }),
                    );
                }
                close_socket(&writer);
                return;
            }
            Err(_) => {
                cancel.store(true, Ordering::SeqCst);
                return;
            }
        }
    }
}

fn send_json(writer: &Arc<Mutex<TcpStream>>, frame: &Json) -> bool {
    let Ok(mut w) = writer.lock() else {
        return false;
    };
    write_text(&mut w, &frame.to_string()).is_ok()
}

fn close_socket(writer: &Arc<Mutex<TcpStream>>) {
    if let Ok(mut w) = writer.lock() {
        let _ = write_frame(&mut w, OP_CLOSE, &[]);
        let _ = w.shutdown(std::net::Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_key_matches_the_rfc6455_vector() {
        // RFC 6455 section 1.3 worked example.
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn sha1_matches_fips_vectors() {
        let hex = |b: [u8; 20]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(
            hex(sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        assert_eq!(hex(sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    /// Socket pair over a loopback listener for frame tests.
    fn pair() -> (TcpStream, TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let a = TcpStream::connect(addr).unwrap();
        let (b, _) = listener.accept().unwrap();
        (a, b)
    }

    fn masked_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mask = [0x12, 0x34, 0x56, 0x78];
        let mut out = vec![0x80 | opcode, 0x80 | payload.len() as u8];
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        out
    }

    #[test]
    fn masked_client_text_frame_round_trips() {
        let (mut client, server) = pair();
        let writer = Arc::new(Mutex::new(server));
        let mut reader = writer.lock().unwrap().try_clone().unwrap();
        client
            .write_all(&masked_frame(OP_TEXT, b"{\"query\":\"x\"}"))
            .unwrap();
        match read_client_message(&mut reader, &writer) {
            ClientSignal::Text(t) => assert_eq!(t, "{\"query\":\"x\"}"),
            ClientSignal::Closed => panic!("frame read as close"),
        }
        // An unmasked client frame is a protocol error = close.
        client.write_all(&[0x81, 0x02, b'h', b'i']).unwrap();
        assert!(matches!(
            read_client_message(&mut reader, &writer),
            ClientSignal::Closed
        ));
    }
}
