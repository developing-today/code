//! Shared fixtures for the `default_home_routes*` integration tests:
//! signing helpers, sample bytes and router builders.

#![allow(dead_code, unused_imports)]

pub use std::sync::Arc;

pub use axum::Router;
pub use axum::body::{Body, to_bytes};
pub use axum::http::{HeaderMap, Request, StatusCode, header};
pub use base64::Engine as _;
pub use base64::engine::general_purpose::STANDARD as BASE64_STD;
pub use ed25519_dalek::{Signer as _, SigningKey};
pub use id_web::default_home::DefaultHomeState;
pub use id_web::{AppState, WebSecurity, create_router};
pub use iroh_blobs::store::mem::MemStore;
pub use serde_json::{Value, json};
pub use sha2::{Digest as _, Sha256};
pub use tower::ServiceExt as _;

pub const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

// Minimal valid 1x1 PNG (67 bytes, valid IHDR + IDAT + IEND)
pub const SAMPLE_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

pub fn spki_pem(sk: &SigningKey) -> String {
    let mut der = Vec::with_capacity(44);
    der.extend_from_slice(&ED25519_SPKI_PREFIX);
    der.extend_from_slice(sk.verifying_key().as_bytes());
    let b64 = BASE64_STD.encode(&der);
    format!("-----BEGIN PUBLIC KEY-----\n{b64}\n-----END PUBLIC KEY-----\n")
}

pub fn canonical_json(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap(),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(canonical_json).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical_json(&map[k])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

pub fn sign_canonical_b64(sk: &SigningKey, v: &Value) -> String {
    let sig = sk.sign(canonical_json(v).as_bytes());
    BASE64_STD.encode(sig.to_bytes())
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let dig = h.finalize();
    let mut s = String::with_capacity(64);
    for b in dig {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub async fn make_router() -> (Router, tempfile::TempDir) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "routes-integ-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [7u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    (create_router(state, WebSecurity::default()), dir)
}

pub async fn make_router_with_scoped_fs(
    scoped_root: std::path::PathBuf,
) -> (Router, tempfile::TempDir) {
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .bind()
        .await
        .unwrap();
    let store: iroh_blobs::api::Store = MemStore::new().into();
    let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
    let docs = iroh_docs::protocol::Docs::memory()
        .spawn(endpoint, store.clone(), gossip)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tag_store = Arc::new(
        id_store::tags::TagStore::init_in(&docs, "routes-scoped-test", dir.path().join("meta"))
            .await
            .unwrap(),
    );
    let mut state = AppState::new(
        store,
        None,
        "test-node".to_owned(),
        tag_store,
        [7u8; 32],
        dir.path().join("identities.redb"),
    )
    .await
    .unwrap();
    state.set_default_home(Arc::new(
        DefaultHomeState::new().with_scoped_fs_root(scoped_root),
    ));
    (create_router(state, WebSecurity::default()), dir)
}

pub async fn send(router: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

pub async fn get_req(router: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    send(
        router,
        Request::builder().uri(uri).body(Body::empty()).unwrap(),
    )
    .await
}

pub async fn post_json(router: &Router, uri: &str, body: Value) -> (StatusCode, Value, String) {
    let (status, _, bytes) = send(
        router,
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
    )
    .await;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let val = serde_json::from_str(&text).unwrap_or(Value::Null);
    (status, val, text)
}

/// Provisions, through the public REST API, the core-graph objects and the
/// `col-mixed` collection that used to be built-in demo seeds. Tests that
/// exercise D5 frames or collection authority start from this fixture.
pub async fn provision_core_graph_fixture(router: &Router) {
    let plain = |id: &str, title: &str, body: &str, owner: &str, area: &str, policy: &str| {
        json!({
            "id": id,
            "title": title,
            "body": body,
            "owner": owner,
            "area": area,
            "object_policy": policy,
            "managers": [owner],
            "nests": ["nest-research", "nest-inbox"],
            "actor": owner
        })
    };
    let mut outer = plain(
        "priv-outer-with-inner",
        "Outer Granted Doc",
        "Outer granted content",
        "bob",
        "area:vault-7",
        "private",
    );
    outer["inner_embeds"] =
        json!([{ "link_id": "inner-link-1", "target_id": "priv-inner", "kind": "snapshot" }]);
    let mut note = plain(
        "public-note-1",
        "Public Note 1",
        "Public note embedding [[jira-priv-42]]",
        "alice",
        "area:public",
        "public",
    );
    note["inner_embeds"] =
        json!([{ "link_id": "d2-embed-1", "target_id": "jira-priv-42", "kind": "snapshot" }]);
    let objects = [
        plain(
            "pub-post",
            "Public Post",
            "Public body",
            "alice",
            "area:public",
            "public",
        ),
        plain(
            "priv-doc",
            "SECRET-PROJECT-OMEGA",
            "TOP-SECRET-TOKEN-99421",
            "bob",
            "area:vault-7",
            "private",
        ),
        plain(
            "priv-inner",
            "INNER-SECRET-DELTA",
            "INNER-SECRET-VALUE-777",
            "carol",
            "area:vault-9",
            "private",
        ),
        outer,
        plain(
            "pub-item",
            "Public Item",
            "Visible member",
            "alice",
            "area:public",
            "public",
        ),
        plain(
            "priv-member-new",
            "POST-GRANT-SECRET-MEMBER",
            "ADDED-LATER-SECRET",
            "bob",
            "area:vault-7",
            "private",
        ),
        plain(
            "doc-1",
            "Core Graph Document 1",
            "Initial Cobweb source paragraph",
            "alice",
            "area:public",
            "public",
        ),
        json!({
            "id": "jira-priv-42",
            "title": "Private Security Incident #42",
            "body": "Rotate keys.",
            "owner": "security-ops",
            "area": "area:security-ops",
            "object_policy": ["authorized-member"],
            "managers": ["security-ops"],
            "inner_embeds": [
                { "link_id": "d2-nested-priv", "target_id": "priv-inner", "kind": "snapshot" }
            ],
            "nests": ["nest-security"],
            "actor": "security-ops"
        }),
        note,
        plain(
            "pub-focus",
            "Root Note",
            "Public graph focus note",
            "alice",
            "area:public",
            "public",
        ),
    ];
    for obj in objects {
        let (s, j, _) = post_json(router, "/api/core-graph/object", obj).await;
        assert_eq!(s, StatusCode::OK, "{j}");
    }
    let (s, j, _) = post_json(
        router,
        "/api/core-graph/collection",
        json!({
            "id": "col-mixed",
            "owner": "bob",
            "actor": "bob",
            "area": "area:vault-7",
            "managers": ["bob"],
            "members": ["pub-item", "priv-doc"]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
}
