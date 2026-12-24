//! Modular multi-app, viewers, media, knowledge, interchange, talk-page, collab, layout, and
//! capabilities HTTP route submodules wired into [`crate::default_home::default_home_routes`].

use std::collections::BTreeMap;

use axum::Router;

use crate::AppState;

pub(crate) mod apps_common;
pub(crate) mod apps_games_social;
pub(crate) mod apps_interchange;
pub(crate) mod apps_knowledge;
pub(crate) mod apps_knowledge_io;
pub(crate) mod apps_social_feed;
pub(crate) mod apps_talk_collab;
pub(crate) mod caps_preflight;
pub(crate) mod hosting_console;
pub(crate) mod hosting_pool;
pub(crate) mod layout_caps;
pub(crate) mod persistence_backup;
pub(crate) mod viewers_docs;
pub(crate) mod viewers_html;
pub(crate) mod viewers_image;
pub(crate) mod viewers_media;

pub(crate) const NS_VIEWERS_MEDIA: &str = "viewers_media";
pub(crate) const NS_GAMES_SOCIAL: &str = "games_social";
pub(crate) const NS_SOCIAL_FEED: &str = "social_feed";
pub(crate) const NS_KNOWLEDGE: &str = "knowledge";
pub(crate) const NS_INTERCHANGE: &str = "interchange";
pub(crate) const NS_TALK_COLLAB: &str = "talk_collab";
pub(crate) const NS_LAYOUT_CAPS: &str = "layout_caps";
pub(crate) const NS_D5_GRAPH: &str = "d5_graph";
pub(crate) const NS_HOSTING_POOL: &str = "hosting_pool";
pub(crate) const NS_PERSISTENCE_BACKUP: &str = "persistence_backup";

/// Aggregate per-[`AppState`] mutable state for all modular `default_home_routes`
/// submodules (strictly isolated per server instance; zero process-wide statics).
#[derive(Debug, Default)]
pub(crate) struct DefaultHomeRoutesState {
    /// Viewers, media streams, binary IDBUNDLE stores, and transport envelopes.
    pub(crate) viewers_media: viewers_media::ViewersMediaState,
    /// Playable board games, IRC chat channels, and phpBB forums state.
    pub(crate) games_social: apps_games_social::GamesSocialState,
    /// Twitter/ATProto, Instagram media/feed, Sticky-DidIt, and Proxy state.
    pub(crate) social_feed: apps_social_feed::SocialFeedState,
    /// Notion, Obsidian, and Core Graph state.
    pub(crate) knowledge: apps_knowledge::KnowledgeState,
    /// Interchange objects, signed events, and restored records state.
    pub(crate) interchange: apps_interchange::InterchangeState,
    /// Unified Talk Page engine, Collab DAG/tree, and D2 transclusion grant state.
    pub(crate) talk_collab: apps_talk_collab::TalkCollabState,
    /// Workspace presets, app manifest cache, synced drafts, and cross-app stream replies.
    pub(crate) layout_caps: layout_caps::LayoutCapsState,
    /// LAN game hosting, multi-instance scaling pool, custody sync, and cross-host sessions.
    pub(crate) hosting_pool: hosting_pool::HostingPoolState,
    /// Game/utility instance persistence, auto-saves, deterministic replays, and online backups.
    pub(crate) persistence_backup: persistence_backup::PersistenceBackupState,
}

impl DefaultHomeRoutesState {
    /// Hydrate all modular route-state namespaces from persisted `dh_route_state_v1` bytes.
    ///
    /// Bit-level tamper has already been rejected fail-closed by `DefaultHomeStore` via BLAKE3
    /// verification before this function is called; JSON schema evolution mismatches log a
    /// warning and fall back cleanly to an empty default namespace without panicking.
    pub(crate) fn from_persisted_map(map: &BTreeMap<String, Vec<u8>>) -> Self {
        fn hydrate<T: Default>(
            map: &BTreeMap<String, Vec<u8>>,
            ns: &str,
            decode: impl FnOnce(&[u8]) -> Result<T, serde_json::Error>,
        ) -> T {
            let Some(bytes) = map.get(ns) else {
                return T::default();
            };
            match decode(bytes) {
                Ok(val) => val,
                Err(err) => {
                    tracing::warn!(
                        namespace = ns,
                        error = %err,
                        "route state snapshot schema mismatch; falling back to empty default"
                    );
                    T::default()
                }
            }
        }

        Self {
            viewers_media: hydrate(
                map,
                NS_VIEWERS_MEDIA,
                viewers_media::ViewersMediaState::from_persisted_bytes,
            ),
            games_social: hydrate(
                map,
                NS_GAMES_SOCIAL,
                apps_games_social::GamesSocialState::from_persisted_bytes,
            ),
            social_feed: hydrate(
                map,
                NS_SOCIAL_FEED,
                apps_social_feed::SocialFeedState::from_persisted_bytes,
            ),
            knowledge: hydrate(
                map,
                NS_KNOWLEDGE,
                apps_knowledge::KnowledgeState::from_persisted_bytes,
            ),
            interchange: hydrate(
                map,
                NS_INTERCHANGE,
                apps_interchange::InterchangeState::from_persisted_bytes,
            ),
            talk_collab: hydrate(
                map,
                NS_TALK_COLLAB,
                apps_talk_collab::TalkCollabState::from_persisted_bytes,
            ),
            layout_caps: hydrate(
                map,
                NS_LAYOUT_CAPS,
                layout_caps::LayoutCapsState::from_persisted_bytes,
            ),
            hosting_pool: hydrate(
                map,
                NS_HOSTING_POOL,
                hosting_pool::HostingPoolState::from_persisted_bytes,
            ),
            persistence_backup: hydrate(
                map,
                NS_PERSISTENCE_BACKUP,
                persistence_backup::PersistenceBackupState::from_persisted_bytes,
            ),
        }
    }

    /// Snapshot a single route-state namespace to JSON bytes without holding any lock across `.await`.
    pub(crate) fn snapshot_namespace_bytes(
        &self,
        namespace: &str,
    ) -> Result<Vec<u8>, serde_json::Error> {
        match namespace {
            NS_VIEWERS_MEDIA => self.viewers_media.snapshot_json_bytes(),
            NS_GAMES_SOCIAL => self.games_social.snapshot_json_bytes(),
            NS_SOCIAL_FEED => self.social_feed.snapshot_json_bytes(),
            NS_KNOWLEDGE => self.knowledge.snapshot_json_bytes(),
            NS_INTERCHANGE => self.interchange.snapshot_json_bytes(),
            NS_TALK_COLLAB => self.talk_collab.snapshot_json_bytes(),
            NS_LAYOUT_CAPS => self.layout_caps.snapshot_json_bytes(),
            NS_HOSTING_POOL => self.hosting_pool.snapshot_json_bytes(),
            NS_PERSISTENCE_BACKUP => self.persistence_backup.snapshot_json_bytes(),
            _ => Ok(Vec::new()),
        }
    }
}

/// Build the merged Axum router for all modular `default_home_routes` submodules.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .merge(viewers_docs::router())
        .merge(viewers_image::router())
        .merge(viewers_html::router())
        .merge(viewers_media::router())
        .merge(apps_games_social::router())
        .merge(apps_social_feed::router())
        .merge(apps_knowledge::router())
        .merge(apps_interchange::router())
        .merge(apps_talk_collab::router())
        .merge(caps_preflight::router())
        .merge(layout_caps::router())
        .merge(hosting_pool::router())
        .merge(hosting_console::router())
        .merge(persistence_backup::router())
}
