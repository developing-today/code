//! The Android bridge reads a live world's documents (#30953): the host
//! lists its public text documents, a name prefix narrows the page, a
//! document opens as text, a missing one is refused while the session
//! stays up, and the recording redacts the capability.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::documents::{document_text, documents_page};
use id_android_remote::{
    RECORDED_CAPABILITY_PLACEHOLDER, RemoteInputRefusal, RemoteSessionUpdate, RemoteWorldSession,
    join_world_session,
};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use iroh_blobs::api::Store;
use iroh_blobs::store::mem::MemStore;
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(30);

/// A world that presents one line.
struct Library;

impl WorldProgram for Library {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("library".to_owned()))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// Plant a document in the host's store under its public name.
async fn put_document(store: &Store, name: &str, text: &str) {
    let outcome = store
        .blobs()
        .add_bytes(text.as_bytes().to_vec())
        .await
        .unwrap();
    store.tags().set(name, outcome.hash).await.unwrap();
}

/// The next documents-related update: a listing, a document or a refusal.
async fn next_document_update(session: &mut RemoteWorldSession) -> RemoteSessionUpdate {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                update @ (RemoteSessionUpdate::Documents(_)
                | RemoteSessionUpdate::Document(_)
                | RemoteSessionUpdate::InputRefused(_)) => return update,
                _ => {}
            }
        }
    })
    .await
    .expect("the host answers before the deadline")
}

#[tokio::test]
async fn the_bridge_reads_a_live_worlds_documents() {
    let store: Store = MemStore::new().into();
    put_document(&store, "guide.md", "# guide\nhello").await;
    put_document(&store, "notes.txt", "plain notes").await;
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", WorldLimits::default()).unwrap(),
        Box::new(Library),
    );
    let service = WorldService::new(world.clone(), None).with_blob_store(store.clone());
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
    let (mut session, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");

    // The full listing holds both documents, in order. The store may
    // also hold `auto-*` temp tags, so only the planted names are compared.
    session
        .send_documents_query(capability.expose(), None, None)
        .await
        .unwrap();
    let RemoteSessionUpdate::Documents(frame) = next_document_update(&mut session).await else {
        panic!("expected a documents listing");
    };
    let page = documents_page(&frame, None).unwrap();
    let planted: Vec<&str> = page
        .names
        .iter()
        .map(String::as_str)
        .filter(|name| !name.starts_with("auto-"))
        .collect();
    assert_eq!(planted, vec!["guide.md", "notes.txt"]);

    // A prefix narrows it.
    session
        .send_documents_query(capability.expose(), Some("no"), None)
        .await
        .unwrap();
    let RemoteSessionUpdate::Documents(frame) = next_document_update(&mut session).await else {
        panic!("expected a documents listing");
    };
    let page = documents_page(&frame, Some("no")).unwrap();
    assert_eq!(page.names, vec!["notes.txt"]);
    assert_eq!(page.prefix.as_deref(), Some("no"));

    // A document opens as text.
    session
        .send_document_read(capability.expose(), "guide.md")
        .await
        .unwrap();
    let RemoteSessionUpdate::Document(frame) = next_document_update(&mut session).await else {
        panic!("expected a document");
    };
    let doc = document_text(&frame).unwrap();
    assert_eq!(doc.name, "guide.md");
    assert_eq!(doc.size, 13);
    assert_eq!(doc.text, "# guide\nhello");

    // A missing one is refused in the shell's words; the session stays up.
    session
        .send_document_read(capability.expose(), "missing.md")
        .await
        .unwrap();
    assert_eq!(
        next_document_update(&mut session).await,
        RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "document".to_owned(),
            reason: "document not found".to_owned(),
        })
    );
    session
        .send_document_read(capability.expose(), "notes.txt")
        .await
        .unwrap();
    let RemoteSessionUpdate::Document(frame) = next_document_update(&mut session).await else {
        panic!("expected a document after the refusal");
    };
    assert_eq!(document_text(&frame).unwrap().text, "plain notes");

    // The recording never holds the capability, and the host's replies
    // are recorded as sent.
    let recorded: Vec<&Value> = session
        .recorded_frames()
        .iter()
        .filter(|entry| {
            matches!(
                entry["frame"]["type"].as_str(),
                Some("documents" | "document")
            )
        })
        .collect();
    assert!(recorded.iter().all(|entry| if entry["from"] == "client" {
        entry["frame"]["capability"] == RECORDED_CAPABILITY_PLACEHOLDER
    } else {
        entry["frame"].get("capability").is_none()
    }));
    assert_eq!(
        recorded
            .iter()
            .filter(|entry| entry["from"] == "client")
            .count(),
        5
    );
    assert!(
        !session
            .recorded_session_jsonl()
            .contains(capability.expose())
    );
}
