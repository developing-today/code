//! End-to-end proof for the outbound socket providers (#21547 slice
//! 4): a world whose operator lists a raw `host:port` reads a
//! Gopher-style menu through `net.connect` and `net.send`, without any
//! host-side proxy, and withdrawing one kind's connect grant closes
//! only that kind's sockets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::super::super::ws_client::{WsInbound, WsNotice};
use super::*;

struct QuietProgram;

impl WorldProgram for QuietProgram {
    fn snapshot(&mut self) -> Result<Option<String>> {
        Ok(Some("{}".to_owned()))
    }
}

const MENU: &str = "1Docs\t/docs\texample.org\t70\r\niWelcome\t\terror.host\t1\r\n.\r\n";

/// A one-shot Gopher-style server (RFC 1436): read a selector line,
/// answer with the menu, and hang up.
async fn gopher_server() -> (u16, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut selector = Vec::new();
        let mut byte = [0_u8; 1];
        while !selector.ends_with(b"\r\n") {
            if stream.read(&mut byte).await.unwrap() == 0 {
                break;
            }
            selector.push(byte[0]);
        }
        stream.write_all(MENU.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
        String::from_utf8(selector).unwrap()
    });
    (port, task)
}

/// A server that accepts raw connections and holds them open.
async fn holding_server() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    (port, task)
}

/// A WebSocket server that accepts one socket and holds it open.
async fn ws_holding_server() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        std::future::pending::<()>().await;
    });
    (port, task)
}

fn actor_with(granted: &[&str], hosts: &[String]) -> WorldActor {
    let mut limits = WorldLimits::default();
    limits.http_fetch_hosts = hosts.iter().cloned().collect();
    let mut core = WorldCore::new("lobby", limits).unwrap();
    let names: BTreeSet<String> = granted.iter().map(|name| (*name).to_owned()).collect();
    core.ledger.set_granted(names.clone());
    core.ledger.set_allowed(names);
    WorldActor::for_test(core, Box::new(QuietProgram), None)
}

fn request(cap: &str, args: serde_json::Value) -> Request {
    Request {
        id: "s1".to_owned(),
        cap: cap.to_owned(),
        args,
    }
}

async fn next_notice(actor: &mut WorldActor) -> WsNotice {
    tokio::time::timeout(Duration::from_secs(5), actor.ws_clients.next_notice())
        .await
        .expect("a notice in time")
        .expect("the notice channel stays open")
}

#[tokio::test]
async fn a_granted_world_reads_a_gopher_menu_over_a_raw_socket() {
    // Oracle: RFC 1436. The client sends a selector line ending in
    // CRLF; the server answers with tab-separated menu lines ending in
    // a lone "." and closes. The world sees the bytes as `net` data
    // events and the hang-up as one `closed` event.
    let (port, server) = gopher_server().await;
    let mut actor = actor_with(
        &["net.connect", "net.send", "net.close"],
        &[format!("127.0.0.1:{port}")],
    );
    let opened = actor
        .execute_socket_connect(&request(
            "net.connect",
            serde_json::json!({ "host": "127.0.0.1", "port": port, "protocol": "tcp" }),
        ))
        .await
        .unwrap();
    assert_eq!(opened["protocol"], "tcp");
    let socket = opened["socket"].as_u64().unwrap();

    let selector = super::super::super::blob_encode(b"\r\n");
    actor
        .execute(&request(
            "net.send",
            serde_json::json!({ "socket": socket, "data": selector }),
        ))
        .unwrap();

    let mut menu = Vec::new();
    loop {
        let notice = next_notice(&mut actor).await;
        let event: serde_json::Value =
            serde_json::from_str(&actor.ws_clients.event_for(notice).expect("an event")).unwrap();
        assert_eq!(event["cap"], "net");
        assert_eq!(event["socket"], socket);
        match event["type"].as_str() {
            Some("data") => menu
                .extend(super::super::super::blob_decode(event["data"].as_str().unwrap()).unwrap()),
            Some("closed") => {
                assert_eq!(event["reason"], "remote_closed");
                break;
            }
            other => panic!("unexpected event type {other:?}"),
        }
    }
    assert_eq!(String::from_utf8(menu).unwrap(), MENU);
    assert_eq!(server.await.unwrap(), "\r\n");
    assert_eq!(actor.ws_clients.open_count(), 0);
}

#[tokio::test]
async fn an_ungranted_world_cannot_dial() {
    // Oracle: the capability ledger. Without the `net.connect` grant
    // the request is refused before any connection is made.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut actor = actor_with(&["net.send", "net.close"], &[format!("127.0.0.1:{port}")]);
    let refused = actor
        .execute_socket_connect(&request(
            "net.connect",
            serde_json::json!({ "host": "127.0.0.1", "port": port, "protocol": "tcp" }),
        ))
        .await;
    assert!(refused.is_err());
    let accepted = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
    assert!(accepted.is_err(), "no connection may reach the listener");
    assert_eq!(actor.ws_clients.open_count(), 0);
}

#[tokio::test]
async fn withdrawing_net_connect_closes_only_raw_sockets() {
    // Oracle: the slice 3b rule. Each socket kind lives under its own
    // connect grant, so withdrawing `net.connect` closes the raw
    // sockets at their next report and leaves the WebSocket open.
    let (raw_port, _raw_server) = holding_server().await;
    let (ws_port, _ws_server) = ws_holding_server().await;
    let mut actor = actor_with(
        &[
            "net.connect",
            "net.send",
            "net.close",
            "ws.connect",
            "ws.send",
            "ws.close",
        ],
        &[
            format!("127.0.0.1:{raw_port}"),
            format!("127.0.0.1:{ws_port}"),
        ],
    );
    let mut raw = Vec::new();
    for _ in 0..2 {
        let opened = actor
            .execute_socket_connect(&request(
                "net.connect",
                serde_json::json!({ "host": "127.0.0.1", "port": raw_port, "protocol": "tcp" }),
            ))
            .await
            .unwrap();
        raw.push(opened["socket"].as_u64().unwrap());
    }
    let ws = actor
        .execute_socket_connect(&request(
            "ws.connect",
            serde_json::json!({ "url": format!("ws://127.0.0.1:{ws_port}/") }),
        ))
        .await
        .unwrap();
    let ws = ws["socket"].as_u64().unwrap();
    assert_eq!(actor.ws_clients.open_count(), 3);

    let still: BTreeSet<String> = ["ws.connect", "ws.send", "ws.close", "net.send", "net.close"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    actor.core.ledger.set_granted(still);
    actor
        .deliver_ws_notice(WsNotice {
            socket: raw[0],
            inbound: WsInbound::Binary(b"late".to_vec()),
        })
        .await;
    assert_eq!(actor.ws_clients.open_count(), 1);
    assert!(actor.ws_clients.kind_of(raw[0]).is_none());
    assert!(actor.ws_clients.kind_of(raw[1]).is_none());
    assert!(actor.ws_clients.kind_of(ws).is_some());
}
