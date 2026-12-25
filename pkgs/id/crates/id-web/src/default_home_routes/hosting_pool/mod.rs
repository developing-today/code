//! Persisted HTTP state and router for LAN game hosting, multi-instance pool
//! scaling, local-first ↔ central hosted graph custody sync, and cross-host
//! multi-node sessions (`/api/hosting/*`).

use std::sync::{PoisonError, RwLock};

use axum::Router;
use axum::routing::{get, post};
use ed25519_dalek::SigningKey;
use id_sync::hosted_graph_sync::HostedGraphSyncCoordinator;
use id_worlds::instance_pool::{
    GameInstanceDescriptor, HostedLanGame, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration,
};
use id_worlds::multi_node_session::{
    CrossHostTrustPolicy, CrossHostTrustStore, HostAttestation, MultiNodeSessionRouter,
};
use id_worlds::world::overload::OverloadLevel;
use iroh_base::SecretKey;
use serde::{Deserialize, Serialize};

use crate::AppState;

mod handlers;
#[cfg(test)]
mod tests;

fn default_host_key_bytes() -> [u8; 32] {
    SecretKey::generate().to_bytes()
}

fn default_sync_coordinator() -> HostedGraphSyncCoordinator {
    HostedGraphSyncCoordinator::new("00000000000000000000000000000000", "https://hosted.local")
}

/// JSON-safe persisted pinned host entry (`host_key_hex` + label).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersistedPinnedHost {
    pub(crate) host_key_hex: String,
    pub(crate) label: String,
}

/// Persisted snapshot of hosting pool, LAN directory, custody sync, and
/// cross-host multi-node session state.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostingPoolInner {
    #[serde(default = "default_host_key_bytes")]
    pub(crate) host_key_bytes: [u8; 32],
    #[serde(default)]
    pub(crate) next_instance_seq: u64,
    #[serde(default)]
    pub(crate) overload: OverloadLevel,
    #[serde(default)]
    pub(crate) registrations: Vec<LanGameRegistration>,
    #[serde(default)]
    pub(crate) instances: Vec<GameInstanceDescriptor>,
    #[serde(default)]
    pub(crate) hosted_games: Vec<HostedLanGame>,
    #[serde(default = "default_sync_coordinator")]
    pub(crate) sync_coordinator: HostedGraphSyncCoordinator,
    #[serde(default)]
    pub(crate) pinned_hosts: Vec<PersistedPinnedHost>,
    #[serde(default)]
    pub(crate) verified_attestations: Vec<HostAttestation>,
    #[serde(skip)]
    pub(crate) multi_node_router: MultiNodeSessionRouter,
}

impl Default for HostingPoolInner {
    fn default() -> Self {
        Self {
            host_key_bytes: default_host_key_bytes(),
            next_instance_seq: 1,
            overload: OverloadLevel::Healthy,
            registrations: Vec::new(),
            instances: Vec::new(),
            hosted_games: Vec::new(),
            sync_coordinator: default_sync_coordinator(),
            pinned_hosts: Vec::new(),
            verified_attestations: Vec::new(),
            multi_node_router: MultiNodeSessionRouter::new(CrossHostTrustStore::new(
                CrossHostTrustPolicy::default(),
            )),
        }
    }
}

impl HostingPoolInner {
    pub(crate) fn signing_key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.host_key_bytes)
    }

    pub(crate) fn rebuild_multi_node_router(&mut self) {
        let mut policy = CrossHostTrustPolicy::default();
        for pinned in &self.pinned_hosts {
            if let Some(bytes) =
                crate::default_home_routes::apps_common::hex_decode(&pinned.host_key_hex)
                && let Ok(arr) = <[u8; 32]>::try_from(bytes)
            {
                let _ = policy.pin_host(arr, pinned.label.clone());
            }
        }
        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));
        for att in &self.verified_attestations {
            let _ = router
                .trust_store_mut()
                .verify_attestation(att, att.issued_at_ms);
            let _ = router.register_world_authority(
                att.world_id.clone(),
                att.host_key,
                att.cross_world_write_allowed,
                id_worlds::multi_transport::AsymmetricRoutePolicy {
                    min_carrier: id_worlds::multi_transport::CarrierKind::Https,
                    read_carrier: id_worlds::multi_transport::CarrierKind::Https,
                    write_carrier: id_worlds::multi_transport::CarrierKind::Https,
                },
            );
        }
        self.multi_node_router = router;
    }

    pub(crate) fn hydrate_pool(&self) -> InstancePoolOrchestrator {
        let mut pool =
            InstancePoolOrchestrator::new("web-local-node", InstancePoolConfig::default());
        pool.set_overload_level(self.overload);
        pool.set_next_instance_seq(self.next_instance_seq);
        for reg in &self.registrations {
            pool.register_game(reg.clone());
        }
        for inst in &self.instances {
            let _ = pool.restore_instance(inst.clone());
        }
        pool
    }

    pub(crate) fn hydrate_lan_controller(&self) -> id_worlds::instance_pool::LanGameHostController {
        let mut pool =
            InstancePoolOrchestrator::new("web-local-node", InstancePoolConfig::default());
        pool.set_overload_level(self.overload);
        for reg in &self.registrations {
            pool.register_game(reg.clone());
        }
        let mut ctrl = id_worlds::instance_pool::LanGameHostController::from_pool(pool);
        for hosted in &self.hosted_games {
            let Some(live) = self
                .instances
                .iter()
                .find(|inst| inst.instance_id == hosted.instance.instance_id)
            else {
                // Skip drained instances so telemetry/graduation cannot resurrect them.
                continue;
            };
            let mut merged = hosted.clone();
            merged.instance = live.clone();
            let _ = ctrl.restore_hosted_game(merged);
        }
        for inst in &self.instances {
            let _ = ctrl.pool_mut().restore_instance(inst.clone());
        }
        ctrl.set_next_instance_seq(self.next_instance_seq);
        ctrl
    }

    pub(crate) fn sync_instances_from_pool(&mut self, pool: &InstancePoolOrchestrator) {
        self.next_instance_seq = pool.next_instance_seq();
        self.overload = pool.overload_level();
        self.instances = pool.instances().into_iter().cloned().collect();
        for hosted in &mut self.hosted_games {
            if let Some(live) = pool.instance(&hosted.instance.instance_id) {
                hosted.instance = live.clone();
            }
        }
    }
}

/// Per-[`AppState`] ACID-persisted state for `/api/hosting/*` routes.
#[derive(Debug, Default)]
pub(crate) struct HostingPoolState {
    pub(crate) inner: RwLock<HostingPoolInner>,
}

impl HostingPoolState {
    /// Snapshot this state namespace as deterministic JSON bytes for ACID
    /// persistence in `DefaultHomeStore`.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let snap = self
            .inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        serde_json::to_vec(&snap)
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut inner: HostingPoolInner = serde_json::from_slice(bytes)?;
        inner.rebuild_multi_node_router();
        Ok(Self {
            inner: RwLock::new(inner),
        })
    }
}

/// Builds the `/api/hosting/*` Axum router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/hosting/lan/games", get(handlers::api_lan_games_get))
        .route("/api/hosting/lan/host", post(handlers::api_lan_host_post))
        .route(
            "/api/hosting/lan/telemetry",
            post(handlers::api_lan_telemetry_post),
        )
        .route(
            "/api/hosting/pool/instances",
            get(handlers::api_pool_instances_get),
        )
        .route(
            "/api/hosting/pool/route",
            post(handlers::api_pool_route_post),
        )
        .route(
            "/api/hosting/pool/scale",
            post(handlers::api_pool_scale_post),
        )
        .route("/api/hosting/pool/load", post(handlers::api_pool_load_post))
        .route(
            "/api/hosting/sync/custody",
            get(handlers::api_sync_custody_get),
        )
        .route(
            "/api/hosting/sync/trigger",
            post(handlers::api_sync_trigger_post),
        )
        .route(
            "/api/hosting/multi-node/attest",
            post(handlers::api_multi_node_attest_post),
        )
        .route(
            "/api/hosting/multi-node/sessions",
            get(handlers::api_multi_node_sessions_get),
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn persisted_hosting_pool_types_reject_unknown_fields() {
        let pinned_extra = r#"{"host_key_hex":"abcd","label":"primary","injected":true}"#;
        assert!(serde_json::from_str::<PersistedPinnedHost>(pinned_extra).is_err());

        let inner_extra = r#"{"next_instance_seq":2,"unauthorized_cap":"all"}"#;
        assert!(serde_json::from_str::<HostingPoolInner>(inner_extra).is_err());
    }
}
