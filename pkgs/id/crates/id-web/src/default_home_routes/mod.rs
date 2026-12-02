//! Modular multi-app, viewers, media, knowledge, talk-page, collab, layout, and
//! capabilities HTTP route submodules wired into [`crate::default_home::default_home_routes`].

use axum::Router;

use crate::AppState;

pub(crate) mod apps_common;
pub(crate) mod apps_games_social;
pub(crate) mod apps_knowledge;
pub(crate) mod apps_knowledge_io;
pub(crate) mod apps_social_feed;
pub(crate) mod apps_talk_collab;
pub(crate) mod layout_caps;
pub(crate) mod viewers_docs;
pub(crate) mod viewers_html;
pub(crate) mod viewers_image;
pub(crate) mod viewers_media;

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
    /// Notion, Obsidian, Core Graph, and Interchange state.
    pub(crate) knowledge: apps_knowledge::KnowledgeState,
    /// Unified Talk Page engine, Collab DAG/tree, and D2 transclusion grant state.
    pub(crate) talk_collab: apps_talk_collab::TalkCollabState,
    /// Workspace presets, app manifest cache, synced drafts, and cross-app stream replies.
    pub(crate) layout_caps: layout_caps::LayoutCapsState,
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
        .merge(apps_talk_collab::router())
        .merge(layout_caps::router())
}
