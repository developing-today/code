//! The Android bridge declares its inputs on join (#32177): a world
//! whose own device manifest has no text entry presents a text form
//! while it handles the phone's input, and the host checks the form
//! against the phone's `device_input` instead of its own manifest, so
//! the form is accepted and reaches the phone.
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust integration
//! test exercising `WorldProgram` (`wants`/`update`/`view`) over loopback
//! Iroh with zero FFI exports, host shims, or Roc platform bindings; audited
//! against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_android_remote::form::FormTracker;
use id_android_remote::text_input::{RemoteKey, key_frame};
use id_android_remote::{RemoteSessionUpdate, device_input_manifest, join_world_session};
use id_worlds::world::{
    Participant, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram,
    WorldScopes,
};
use id_worlds::world_caps::DeviceManifest;
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(30);

fn name_form(token: Option<&str>) -> Value {
    let mut form = json!({
        "version": 1,
        "form_id": "android-name",
        "title": "What should we call you?",
        "fields": [
            {"kind": "text", "id": "name", "label": "Name", "required": true, "max_length": 32},
        ],
        "actions": [{"id": "send", "label": "Send"}],
    });
    if let Some(token) = token {
        form["presentation_token"] = json!(token);
    }
    form
}

/// Presents the text form once, after the first participant input, so
/// the host checks it against that input's presenter.
#[derive(Default)]
struct AskOnInput {
    asked: bool,
    pending: bool,
    token: Arc<Mutex<Option<String>>>,
    results: Arc<Mutex<Vec<Value>>>,
}

impl WorldProgram for AskOnInput {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        if !self.pending || self.asked {
            return Ok(None);
        }
        self.asked = true;
        Ok(Some(
            json!({
                "requests": [{
                    "id": "ask-name",
                    "cap": "form.present",
                    "args": {"form_id": "android-name", "form": name_form(None)},
                }],
            })
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        match &event.kind {
            WorldEventKind::Input(_) => self.pending = true,
            WorldEventKind::System { event } => {
                let value: Value = serde_json::from_str(event)?;
                if value["cap"] == "result" && value["id"] == "ask-name" {
                    if let Some(token) = value["value"]["presentation_token"].as_str() {
                        *self.token.lock().unwrap() = Some(token.to_owned());
                    }
                    self.results.lock().unwrap().push(value);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        // Plain text until the form exists, so the join's first view
        // arrives before the phone has sent anything.
        let Some(token) = self.token.lock().unwrap().clone() else {
            return Ok(Some("lobby".to_owned()));
        };
        let mut surface = name_form(Some(&token));
        surface["kind"] = json!("form");
        Ok(Some(surface.to_string()))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

#[test]
fn the_manifest_says_what_the_phone_can_enter() {
    let manifest = device_input_manifest();
    assert_eq!(manifest["text_entry"], "keyboard");
    assert_eq!(manifest["pointer"], true);
    assert_eq!(manifest["encoder"], false);
    assert_eq!(manifest["keys"], 128);
}

#[tokio::test]
async fn a_host_without_text_entry_asks_the_phone_for_text() {
    let results = Arc::new(Mutex::new(Vec::new()));
    let program = AskOnInput {
        results: Arc::clone(&results),
        ..AskOnInput::default()
    };
    let limits = WorldLimits {
        grant_on_use: true,
        ..WorldLimits::default()
    };
    // A pixel device with keys and an encoder but no text entry: on its
    // own manifest, the host refuses a text field (text_entry_unavailable).
    let host_manifest = DeviceManifest {
        display: json!({"kind": "pixel", "width": 128, "height": 64, "colors": 1}),
        input: json!({"keys": 8, "encoder": true, "pointer": false, "text_entry": "none"}),
        sensors: json!({"gnss": null, "microphone": false, "camera": false}),
        audio: json!({"out": null, "in": null}),
        network: json!({"transport": "mqtt"}),
    };
    let world = WorldHandle::spawn_with_device_manifest(
        WorldCore::new("lobby", limits).unwrap(),
        Box::new(program),
        Some(host_manifest),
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
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let client = loopback_endpoint().await;
    let (mut session, first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");

    // The join told the host what the phone can enter.
    let join = session
        .recorded_frames()
        .iter()
        .find(|entry| entry["from"] == "client" && entry["frame"]["type"] == "join")
        .cloned()
        .expect("the join is recorded");
    assert_eq!(join["frame"]["device_input"], device_input_manifest());

    session
        .send_text_input_frame(&key_frame(RemoteKey::Tab).unwrap())
        .await
        .unwrap();

    let mut forms = FormTracker::default();
    let mut surface = first.surface;
    let form = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Some(active) = forms.active(surface.as_ref()) {
                return active;
            }
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::View(view) => surface = view.surface,
                RemoteSessionUpdate::InputRefused(refusal) => panic!("refused: {refusal}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the host presents the text form before the deadline");
    assert_eq!(form.form.form_id, "android-name");

    let results = results.lock().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["ok"], true, "{}", results[0]);
}
