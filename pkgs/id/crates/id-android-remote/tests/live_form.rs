//! The Android bridge answers a live host's form (#29878): a world
//! program presents a `form/1` surface over an iroh loopback host, the
//! bridge reads it from the view, answers it with a `form_result`
//! checked against the form and the shell contract, and folds the
//! host's `form_result_status` reply, which closes the form.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_android_remote::form::{FormTracker, form_result_frame};
use id_android_remote::{RemoteSessionUpdate, join_world_session};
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

fn rsvp_form(token: Option<&str>) -> Value {
    let mut form = json!({
        "version": 1,
        "form_id": "android-rsvp",
        "title": "Coming Saturday?",
        "fields": [
            {"kind": "text", "id": "name", "label": "Name", "required": true, "max_length": 32},
            {"kind": "choice", "id": "answer", "label": "Answer", "required": true,
             "options": ["yes", "no"]},
        ],
        "actions": [
            {"id": "send", "label": "Send"},
            {"id": "skip", "label": "Not now", "kind": "cancel"},
        ],
    });
    if let Some(token) = token {
        form["presentation_token"] = json!(token);
    }
    form
}

/// A program that presents one form and keeps the results it receives.
struct RsvpProgram {
    token: Arc<Mutex<Option<String>>>,
    results: Arc<Mutex<Vec<Value>>>,
}

impl WorldProgram for RsvpProgram {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(
            json!({
                "requests": [{
                    "id": "present-1",
                    "cap": "form.present",
                    "args": {"form_id": "android-rsvp", "form": rsvp_form(None)},
                }],
            })
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            return Ok(());
        };
        let value: Value = serde_json::from_str(event)?;
        if value["cap"] == "result"
            && value["id"] == "present-1"
            && value["ok"] == true
            && let Some(token) = value["value"]["presentation_token"].as_str()
        {
            *self.token.lock().unwrap() = Some(token.to_owned());
        } else if value["cap"] == "form.result" {
            self.results.lock().unwrap().push(value);
        }
        Ok(())
    }

    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        let Some(token) = self.token.lock().unwrap().clone() else {
            return Ok(None);
        };
        let mut surface = rsvp_form(Some(&token));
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

#[tokio::test]
async fn the_bridge_answers_a_live_form_and_the_host_accepts_it() {
    let results = Arc::new(Mutex::new(Vec::new()));
    let program = RsvpProgram {
        token: Arc::new(Mutex::new(None)),
        results: Arc::clone(&results),
    };
    // grant_on_use opens the form caps when the program asks.
    let limits = WorldLimits {
        grant_on_use: true,
        ..WorldLimits::default()
    };
    let world = WorldHandle::spawn_with_device_manifest(
        WorldCore::new("lobby", limits).unwrap(),
        Box::new(program),
        Some(WorldHandle::host_device_manifest()),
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

    // Read views until one presents the form.
    let mut forms = FormTracker::default();
    let mut surface = first.surface;
    let form = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Some(active) = forms.active(surface.as_ref()) {
                return active;
            }
            if let RemoteSessionUpdate::View(view) = session.next_update().await.unwrap() {
                surface = view.surface;
            }
        }
    })
    .await
    .expect("the host presents its form before the deadline");
    assert_eq!(form.form.form_id, "android-rsvp");
    assert!(!form.pending);

    // An answer the form refuses never leaves the bridge.
    let missing = json!({"answer": "yes"}).as_object().cloned().unwrap();
    assert!(form_result_frame(&form.form, "send", missing).is_err());

    let values = json!({"name": "Ada", "answer": "yes"})
        .as_object()
        .cloned()
        .unwrap();
    let answer = form_result_frame(&form.form, "send", values).expect("a valid answer");
    assert_eq!(
        session.send_queued_frame(&answer).await.unwrap(),
        "form_result"
    );
    forms.answered(&answer, surface.as_ref());
    assert!(forms.active(surface.as_ref()).unwrap().pending);

    let status = tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::FormStatus(status) => return status,
                RemoteSessionUpdate::View(view) => surface = view.surface,
                RemoteSessionUpdate::InputRefused(refusal) => panic!("refused: {refusal}"),
                RemoteSessionUpdate::Event(_)
                | RemoteSessionUpdate::Records(_)
                | RemoteSessionUpdate::Documents(_)
                | RemoteSessionUpdate::Document(_)
                | RemoteSessionUpdate::ProviderRequest(_)
                | RemoteSessionUpdate::BlobStored(_)
                | RemoteSessionUpdate::Shared(_) => {}
            }
        }
    })
    .await
    .expect("the host replies before the deadline");
    assert!(status.ok, "host rejected the answer: {status:?}");
    assert_eq!(status.notice(), "form accepted");
    forms.settle(&status);
    assert!(forms.active(surface.as_ref()).is_none());

    let results = results.lock().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["values"]["name"], "Ada");
    assert_eq!(results[0]["values"]["answer"], "yes");

    // The answer is in the recording the conformance suite reads.
    assert!(
        session
            .recorded_frames()
            .iter()
            .any(|entry| entry["from"] == "client" && entry["frame"]["type"] == "form_result")
    );
    assert!(
        session.recorded_frames().iter().any(
            |entry| entry["from"] == "server" && entry["frame"]["type"] == "form_result_status"
        )
    );
}
