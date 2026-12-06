//! Disposable signed world fixture for the opt-in browser release test.
//! This is a Cargo example, not an `id serve` flag or a deployable binary.

use std::{collections::BTreeSet, net::Ipv4Addr, sync::Arc};

use anyhow::{Context as _, Result};
use ed25519_dalek::SigningKey;
use id_store::tags::TagStore;
use id_web::{WebSecurity, web_router};
use id_worlds::{
    program_bundle::{CapabilityReleaseInputs, ProgramSpec, export_with_capability_release},
    world::{WorldCore, WorldHandle, WorldLimits},
    world_hub::WorldHub,
    world_session::WorldService,
};
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh_blobs::{api::Store, store::mem::MemStore};
use iroh_docs::protocol::Docs;
use iroh_gossip::net::Gossip;
use tokio::net::TcpListener;

#[path = "support/signed_world_args.rs"]
mod signed_world_args;

const ADMIN: &str = "signed-world-e2e-local-only";
const SCREEN_WASM: &[u8] = include_bytes!("../../../e2e/fixtures/roc-screen.wasm");
const TEXT_COUNTER_WASM: &[u8] =
    include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");

#[tokio::main]
async fn main() -> Result<()> {
    // Parse the entire declared command line before any network or filesystem effects.
    let args = signed_world_args::parse(std::env::args().skip(1))
        .map_err(anyhow::Error::msg)
        .context("usage: signed_world_e2e PORT [screen|text-counter] [--bind IPV4 --allowed-host HOST]; isolated test networks only")?;
    let (program_name, wasm) = match args.program.as_str() {
        "screen" => ("roc-screen-e2e", SCREEN_WASM),
        "text-counter" => ("text-counter-e2e", TEXT_COUNTER_WASM),
        _ => anyhow::bail!("unknown signed world test fixture"),
    };
    let listener = TcpListener::bind((args.bind, args.port)).await?;
    let temp = tempfile::tempdir()?;
    let endpoint = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?;
    let blobs: Store = MemStore::new().into();
    let gossip = Gossip::builder().spawn(endpoint.clone());
    let docs = Docs::memory()
        .spawn(endpoint.clone(), blobs.clone(), gossip)
        .await?;
    let node_id = endpoint.id().to_string();
    let tags = Arc::new(TagStore::init_in(&docs, &node_id, temp.path().join("meta")).await?);

    // A fresh publisher only exists in this disposable fixture process.
    let signer = SigningKey::from_bytes(&rand::random::<[u8; 32]>());
    let bundle = export_with_capability_release(
        wasm.to_vec(),
        ProgramSpec {
            name: program_name,
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        CapabilityReleaseInputs {
            requested: BTreeSet::new(),
            optional: BTreeSet::new(),
        },
        &signer,
    )?;
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default())?);
    let service = WorldService::new(world, Some(ADMIN.to_owned()))
        .with_blob_store(blobs.clone())
        .with_module_trust_keys(vec![signer.verifying_key().to_bytes()]);
    service
        .install_bundle(Some(ADMIN), &bundle.to_bytes(), 1)
        .await?;

    let router = web_router(
        blobs,
        None,
        node_id,
        tags,
        rand::random::<[u8; 32]>(),
        temp.path().join("identity.redb"),
        WebSecurity {
            token: None,
            allowed_hosts: vec![args.allowed_host],
            cookie_secure: false,
        },
        Some(WorldHub::single(service)),
        false,
        None,
    )
    .await?;
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
