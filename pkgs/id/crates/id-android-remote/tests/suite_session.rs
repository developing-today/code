//! The Android shell's recorded session under the shell conformance
//! suite (issue #18570).
//!
//! The committed session (`contract/sessions/android.jsonl`) is
//! recorded from the app's actual join and view path: this test joins
//! a loopback world host through `join_world_session` — the same call
//! the Android bridge makes — relays one tap on the board's centre
//! cell through `send_tap`, and reads the answering view, which shows
//! the move, through `next_view`. The session's frames
//! are the bridge's own recording of that run (with the join
//! capability redacted and the synthetic form token normalized),
//! never a hand-written transcript. The test asserts the recording is byte-identical to
//! the committed session and that the suite passes on it: every frame
//! inside the shell contract, every sent frame inside the capability
//! statement's `sends`, and every workflow frame exercised.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use id_android_remote::form::{FormTracker, form_result_frame};
use id_android_remote::{RemoteSessionUpdate, join_world_session, text_input};
use id_worlds::shell_contract::{
    CapabilityStatement, SessionSource, ShellContract, ShellSuite, SuiteEntry, check_suite,
};
use id_worlds::world::{
    EmptyWorldProgram, Participant, WorldCore, WorldEvent, WorldEventKind, WorldHandle,
    WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::{WorldService, module_hash};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use iroh_blobs::store::mem::MemStore;
use serde_json::{Value, json};

const TIC_TAC_TOE: &[u8] = include_bytes!("../../../tests/fixtures/tic-tac-toe-v1.wasm");
const TIMEOUT: Duration = Duration::from_secs(30);
const FORM_TRIGGER: &str = "open form";

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn contract_dir() -> PathBuf {
    manifest_dir().join("../../contract")
}

fn statement() -> CapabilityStatement {
    let path = manifest_dir().join("capability-statement.json");
    let text = std::fs::read_to_string(path).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    let kinds = |key: &str| -> BTreeSet<String> {
        value[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind.as_str().unwrap().to_owned())
            .collect()
    };
    CapabilityStatement {
        sends: kinds("sends"),
        presents: kinds("presents"),
        providers: value["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap().to_owned())
            .collect(),
        workflow: value["workflow"]
            .as_array()
            .unwrap()
            .iter()
            .map(|kind| kind.as_str().unwrap().to_owned())
            .collect(),
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// A second, in-memory fixture program presents a single name field.
#[derive(Default)]
struct SuiteForm {
    requested: bool,
    token: Option<String>,
}

fn form(token: Option<&str>) -> Value {
    let mut doc = json!({
        "version": 1,
        "form_id": "android-suite-form",
        "title": "Name for this inspection",
        "fields": [
            {"kind": "text", "id": "name", "label": "Name", "required": true, "max_length": 32},
        ],
        "actions": [{"id": "send", "label": "Send"}],
    });
    if let Some(token) = token {
        doc["kind"] = json!("form");
        doc["presentation_token"] = json!(token);
    }
    doc
}

impl WorldProgram for SuiteForm {
    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        if self.requested {
            return Ok(None);
        }
        self.requested = true;
        Ok(Some(
            json!({"requests": [{
                "id": "suite-form",
                "cap": "form.present",
                "args": {"form_id": "android-suite-form", "form": form(None)},
            }]})
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        if let WorldEventKind::System { event } = &event.kind {
            let value: Value = serde_json::from_str(event)?;
            if value["cap"] == "result" && value["id"] == "suite-form" && value["ok"] == true {
                self.token = value["value"]["presentation_token"]
                    .as_str()
                    .map(str::to_owned);
            }
        }
        Ok(())
    }

    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(self
            .token
            .as_deref()
            .map(|token| form(Some(token)).to_string()))
    }
}

/// Drive the app's actual join and view path over a loopback host and
/// return the session the bridge recorded.
async fn record_live_session() -> String {
    // Only this isolated fixture host grants its synthetic form capability.
    let limits = WorldLimits {
        grant_on_use: true,
        ..WorldLimits::default()
    };
    let world = WorldHandle::spawn_with_device_manifest(
        WorldCore::new("lobby", limits).unwrap(),
        Box::<EmptyWorldProgram>::default(),
        Some(WorldHandle::host_device_manifest()),
    );
    let service = WorldService::new(world.clone(), Some("admin".to_owned()))
        .with_blob_store(MemStore::new().into());
    service
        .install_wasm(
            Some("admin"),
            TIC_TAC_TOE.to_vec(),
            7,
            &module_hash(TIC_TAC_TOE),
        )
        .await
        .unwrap();
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();

    let host = loopback_endpoint().await;
    let router = Router::builder(host.clone())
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
    let client_endpoint = loopback_endpoint().await;
    let (mut session, _view) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client_endpoint, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("Android bridge joins before the deadline")
    .expect("the capability-authorized Iroh session succeeds");
    // Column 4 of row 0 is the board's centre cell in tic-tac-toe's
    // view, so the tap is a move and the answering view shows it
    // (#18751): a tap must visibly change the live host view.
    session
        .send_tap(4, 0, 100)
        .await
        .expect("tap relayed to the host");
    let answered = tokio::time::timeout(TIMEOUT, session.next_view())
        .await
        .expect("the host answers the tap before the deadline")
        .expect("the answering view is contract-valid");
    assert_eq!(
        answered.data, "----X----  plays=1 next=O",
        "the tapped cell is played on the live host"
    );
    // #29615: the phone reports its grid and types into the app, and the
    // host's next update (a fresh view of the same board) is recorded.
    session
        .send_text_input_frame(&text_input::resize_frame(40, 12).unwrap())
        .await
        .expect("grid relayed to the host");
    session
        .send_text_input_frame(&text_input::text_frame("b2").unwrap())
        .await
        .expect("text relayed to the host");
    let typed = tokio::time::timeout(TIMEOUT, session.next_update())
        .await
        .expect("the host answers the paste before the deadline")
        .expect("the answer is contract-valid");
    assert!(
        matches!(&typed, id_android_remote::RemoteSessionUpdate::View(view) if view.data == answered.data),
        "the host answers with a view of the same board, got {typed:?}"
    );
    // The phone chats (#30232) and asks for the world's records (#30665);
    // the host's event and records reply are recorded.
    session
        .send_queued_frame(&id_android_remote::chat::chat_frame("hello from android").unwrap())
        .await
        .expect("chat relayed to the host");
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if let id_android_remote::RemoteSessionUpdate::Event(frame) =
                session.next_update().await.unwrap()
                && frame["event"]["kind"]["kind"] == "chat"
            {
                return;
            }
        }
    })
    .await
    .expect("the chat line comes back as an event before the deadline");
    session
        .send_records_query(capability.expose(), None, None)
        .await
        .expect("records query relayed to the host");
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if let id_android_remote::RemoteSessionUpdate::Records(_) =
                session.next_update().await.unwrap()
            {
                return;
            }
        }
    })
    .await
    .expect("the host answers the records query before the deadline");
    // Keep the same joined bridge and its earlier tap, resize, paste, chat
    // and records frames. Change only the local fixture's program.
    world
        .install_program(
            module_hash(b"android-suite-form"),
            7,
            Box::<SuiteForm>::default(),
        )
        .await
        .expect("install the synthetic form program");
    session
        .send_text_input_frame(&text_input::text_frame(FORM_TRIGGER).unwrap())
        .await
        .expect("request the fixture form");
    let tracker = FormTracker::default();
    let active = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let RemoteSessionUpdate::View(view) = session.next_update().await.unwrap()
                && let Some(active) = tracker.active(view.surface.as_ref())
            {
                return active;
            }
        }
    })
    .await
    .expect("the bridge receives the presented form before the deadline");
    let token = active
        .form
        .presentation_token
        .clone()
        .expect("live form token");
    let values = json!({"name": "Synthetic tester"})
        .as_object()
        .unwrap()
        .clone();
    let answer = form_result_frame(&active.form, "send", values).expect("valid synthetic answer");
    assert_eq!(
        session.send_queued_frame(&answer).await.unwrap(),
        "form_result"
    );
    let status = tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::FormStatus(status) => return status,
                RemoteSessionUpdate::InputRefused(_) => panic!("synthetic form was refused"),
                _ => {}
            }
        }
    })
    .await
    .expect("the host acknowledges the synthetic form before the deadline");
    assert!(status.ok, "synthetic form was not accepted");

    // Retain the structurally valid fixture link between presentation and
    // answer, but never publish the live ephemeral token or join capability.
    // The trigger's redundant input echo can arrive before or after form
    // status. Keep the client paste, presented form, answer and status;
    // exclude only the synthetic echo whose timing is not part of this
    // workflow (the first 18 frames already exercise input events).
    let trigger_data = json!(FORM_TRIGGER.as_bytes());
    let mut recorded = String::new();
    for entry in session.recorded_frames() {
        let frame = &entry["frame"];
        let kind = &frame["event"]["kind"];
        if entry["from"] == "server"
            && frame["type"] == "event"
            && kind["kind"] == "input"
            && kind["data"] == trigger_data
        {
            continue;
        }
        recorded.push_str(&entry.to_string());
        recorded.push('\n');
    }
    let recorded = recorded.replace(&token, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert!(
        !recorded.contains(capability.expose()),
        "live join capability was not redacted"
    );
    assert!(
        !recorded.contains(&token),
        "live form token was not redacted"
    );
    if let Some(path) = std::env::var_os("ID_ANDROID_SESSION_WRITE") {
        // Regenerate the committed session after a deliberate change.
        std::fs::write(path, &recorded).unwrap();
    }
    router.shutdown().await.unwrap();
    recorded
}

#[tokio::test]
async fn recorded_session_matches_the_live_join_and_view_path() {
    let committed = std::fs::read_to_string(contract_dir().join("sessions/android.jsonl")).unwrap();
    let recorded = record_live_session().await;
    assert_eq!(
        recorded, committed,
        "the committed Android session must be exactly what the live join/view path records"
    );
}

#[tokio::test]
async fn suite_passes_on_the_android_entry() {
    let statement = statement();
    let suite_text = std::fs::read_to_string(contract_dir().join("shell-suite.v1.json")).unwrap();
    let suite = ShellSuite::parse(&suite_text).unwrap();
    let shell = suite
        .shells
        .iter()
        .find(|shell| shell.name == "android")
        .expect("the suite manifest carries an android entry");
    assert_eq!(shell.session.as_deref(), Some("sessions/android.jsonl"));
    assert_eq!(
        shell.statement.as_ref(),
        Some(&statement),
        "the manifest statement must say what this crate's statement says"
    );

    let committed = std::fs::read_to_string(contract_dir().join("sessions/android.jsonl")).unwrap();
    let contract = ShellContract::embedded().unwrap();
    let verdicts = check_suite(
        contract,
        &[SuiteEntry {
            name: "android",
            statement: Some(&statement),
            session: SessionSource::Recorded(&committed),
        }],
    );
    assert_eq!(verdicts.len(), 1);
    assert!(
        verdicts[0].passed(),
        "android suite verdict: {:?}",
        verdicts[0].failures
    );
    assert_eq!(verdicts[0].frames, 24);
}

#[tokio::test]
async fn suite_fails_when_the_statement_claims_a_message_the_session_lacks() {
    let mut statement = statement();
    statement.sends.insert("document".to_owned());
    statement.workflow.push("document".to_owned());
    let committed = std::fs::read_to_string(contract_dir().join("sessions/android.jsonl")).unwrap();
    let contract = ShellContract::embedded().unwrap();
    let verdicts = check_suite(
        contract,
        &[SuiteEntry {
            name: "android",
            statement: Some(&statement),
            session: SessionSource::Recorded(&committed),
        }],
    );
    assert!(
        !verdicts[0].passed(),
        "a statement claiming `document` must fail: the recorded session never sends it"
    );
    assert!(
        verdicts[0]
            .failures
            .iter()
            .any(|failure| failure.contains("document")),
        "the failure names the unexercised claim: {:?}",
        verdicts[0].failures
    );
}
