//! The Android bridge negotiates screen patches (#31584): after the
//! first full screen, the host sends each change as a cell-run patch,
//! and the bridge rebuilds the same full screen a fresh join shows.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_android_remote::text_input::{RemoteKey, key_frame};
use id_android_remote::{RemoteSessionUpdate, RemoteView, RemoteWorldSession, join_world_session};
use id_worlds::world::{
    Participant, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram,
    WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(30);
const WIDTH: usize = 20;
const HEIGHT: usize = 4;

/// The counter's screen rows: a 20x4 grid of dots with the count's last
/// digit in the first cell, so each tick changes one cell.
fn rows(count: u32) -> Vec<String> {
    (0..HEIGHT)
        .map(|row| {
            let mut line = ".".repeat(WIDTH);
            if row == 0 {
                line.replace_range(0..1, &(count % 10).to_string());
            }
            line
        })
        .collect()
}

/// The screen document the program presents, in the guest's rows form.
fn presented(count: u32) -> String {
    json!({"kind": "screen", "version": 1, "width": WIDTH, "height": HEIGHT, "rows": rows(count)})
        .to_string()
}

/// The surface the host sends for `count`: the rows as default-styled
/// cells.
fn screen(count: u32) -> Value {
    let cells: Vec<Value> = rows(count)
        .iter()
        .flat_map(|line| line.chars().collect::<Vec<_>>())
        .map(|symbol| {
            json!({"symbol": symbol.to_string(), "fg": 0, "bg": 0, "bold": false, "columns": 1})
        })
        .collect();
    json!({"kind": "screen", "version": 1, "width": WIDTH, "height": HEIGHT, "cells": cells})
}

/// A world whose screen counts the inputs it has seen.
struct Counter {
    count: Arc<Mutex<u32>>,
}

impl WorldProgram for Counter {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some(presented(*self.count.lock().unwrap())))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        if matches!(event.kind, WorldEventKind::Input(_)) {
            *self.count.lock().unwrap() += 1;
        }
        Ok(())
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// The next view whose screen shows `count`.
async fn view_showing(session: &mut RemoteWorldSession, count: u32) -> RemoteView {
    let mut last = None;
    let found = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let RemoteSessionUpdate::View(view) = session.next_update().await.unwrap() {
                if view.surface.as_ref() == Some(&screen(count)) {
                    return view;
                }
                last = Some(view);
            }
        }
    })
    .await;
    found.unwrap_or_else(|_| panic!("timed out waiting for a view showing {count}; last {last:?}"))
}

#[tokio::test]
async fn screen_changes_arrive_as_patches_and_rebuild_the_full_screen() {
    let count = Arc::new(Mutex::new(0));
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", WorldLimits::default()).unwrap(),
        Box::new(Counter {
            count: count.clone(),
        }),
    );
    let service = WorldService::new(world.clone(), None);
    let host = loopback_endpoint().await;
    let _router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service))
        .spawn();
    let addr = EndpointAddr::from_parts(
        host.id(),
        host.bound_sockets().iter().map(|socket| {
            let ip = if socket.ip().is_unspecified() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                socket.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
        }),
    );
    let client = loopback_endpoint().await;
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let (mut session, first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr.clone(), Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");
    assert_eq!(first.surface, Some(screen(0)));

    // Each key press changes one cell; the host sends it as a patch and
    // the bridge hands the app the whole screen.
    for tick in 1..=3 {
        session
            .send_text_input_frame(&key_frame(RemoteKey::Tab).unwrap())
            .await
            .unwrap();
        let view = view_showing(&mut session, tick).await;
        assert_eq!(
            view.data.lines().next().unwrap(),
            format!("{tick}...................")
        );
    }
    let recorded = session.recorded_frames();
    let join = recorded
        .iter()
        .find(|entry| entry["frame"]["type"] == "join")
        .unwrap();
    assert_eq!(join["frame"]["screen_patches"], true);
    assert_eq!(join["frame"]["screen_msgpack"], true);
    assert_eq!(join["frame"]["screen_compress"], true);
    // The host sends each patch as a binary MessagePack frame, since that
    // is smaller than the full view (#32055); the recording keeps the JSON
    // view each one stands for.
    assert!(
        session.binary_patches() >= 3,
        "the patches arrive as binary frames: {}",
        session.binary_patches()
    );
    let views: Vec<&Value> = recorded
        .iter()
        .filter(|entry| entry["from"] == "server" && entry["frame"]["type"] == "view")
        .map(|entry| &entry["frame"])
        .collect();
    let patches: Vec<&&Value> = views
        .iter()
        .filter(|view| view.get("patch").is_some_and(|patch| !patch.is_null()))
        .collect();
    assert!(
        patches.len() >= 3,
        "the changes after the first screen arrive as patches: {views:?}"
    );
    let full_size = views[0].to_string().len();
    assert!(
        patches
            .iter()
            .all(|patch| patch.to_string().len() < full_size),
        "a patch is smaller than the full screen"
    );

    // A fresh join shows the same screen the patches rebuilt.
    let (_, fresh) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the second session succeeds");
    assert_eq!(fresh.surface, Some(screen(3)));
}
