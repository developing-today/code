//! Peer/IP/topic block-list routes (#2245): create, remove and list blocks.
//! Split out of `routes.rs` to keep it under the F11.10 production-line
//! limit (#1411).

use super::*;

/// Which block rows a list/unblock form addresses (#2245).
pub(super) fn parse_block_kind(raw: Option<&str>) -> Result<BlockKind, String> {
    match raw.unwrap_or("peer_key") {
        "peer_key" => Ok(BlockKind::PeerKey),
        "ip" => Ok(BlockKind::Ip),
        "topic_tag" => Ok(BlockKind::TopicTag),
        other => Err(format!(
            "unknown block kind {other:?}; want peer_key, ip, or topic_tag"
        )),
    }
}

/// Raw row value for `kind` from the operator's text: a peer key parses
/// as an endpoint ID (its 32 key bytes are the row, matching
/// [`BlockList::peer_blocked`](id_events::event_store::BlockList::peer_blocked)),
/// an IP parses and stores in text form (the form
/// [`BlockList::ip_blocked`](id_events::event_store::BlockList::ip_blocked)
/// checks), a topic tag stores verbatim.
pub(super) fn parse_block_value(kind: BlockKind, raw: &str) -> Result<Vec<u8>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("block value must not be empty".to_owned());
    }
    match kind {
        BlockKind::PeerKey => raw
            .parse::<EndpointId>()
            .map(|id| id.as_bytes().to_vec())
            .map_err(|_| "peer key must be an endpoint ID (64 hex characters)".to_owned()),
        BlockKind::Ip => raw
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.to_string().into_bytes())
            .map_err(|_| "IP must parse as an IP address".to_owned()),
        BlockKind::TopicTag => Ok(raw.as_bytes().to_vec()),
    }
}

/// Only a local path on this host is a valid post-action destination;
/// anything else falls back to the Blocks page (no open redirects).
pub(super) fn sanitize_return_to(raw: Option<&str>) -> String {
    match raw {
        Some(path) if path.starts_with('/') && !path.starts_with("//") => path.to_owned(),
        _ => "/blocks".to_owned(),
    }
}

/// One operator block form, from a peer row or the Blocks page (#2245).
#[derive(Debug, Deserialize)]
pub(super) struct BlockForm {
    /// Peer endpoint ID, IP text, or topic tag (per `kind`).
    value: String,
    /// `peer_key` (default), `ip`, or `topic_tag`.
    kind: Option<String>,
    /// Operator's reason; stored on the row.
    reason: Option<String>,
    /// Optional expiry as unix milliseconds.
    expires_at_ms: Option<String>,
    /// Where to land after the write.
    return_to: Option<String>,
}

/// Refusal page for a bad block form: the reason plus a way back. The
/// message carries operator input, so it renders escaped.
pub(super) fn bad_block_request(message: &str, return_to: &str, assets: &AssetUrls) -> Response {
    let content = format!(
        "<h1>Blocks</h1><p>Could not write the block: {}</p><p><a href=\"{}\">Back</a></p>",
        crate::templates::html_escape(message),
        crate::templates::html_escape(return_to),
    );
    (
        StatusCode::BAD_REQUEST,
        Html(render_page("Blocks", &content, "", assets)),
    )
        .into_response()
}

/// Handler to write one operator block row (`POST /api/blocks`, #2245).
pub(super) async fn block_create_handler(
    State(state): State<AppState>,
    Form(form): Form<BlockForm>,
) -> Response {
    let return_to = sanitize_return_to(form.return_to.as_deref());
    let kind = match parse_block_kind(form.kind.as_deref()) {
        Ok(kind) => kind,
        Err(message) => return bad_block_request(&message, &return_to, &state.assets),
    };
    let value = match parse_block_value(kind, &form.value) {
        Ok(value) => value,
        Err(message) => return bad_block_request(&message, &return_to, &state.assets),
    };
    let expires_at_ms = match form.expires_at_ms.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => match raw.parse::<u64>() {
            Ok(ts) => Some(ts),
            Err(_) => {
                return bad_block_request(
                    "expiry must be unix milliseconds, or left blank for a permanent block",
                    &return_to,
                    &state.assets,
                );
            }
        },
    };
    let block = Block {
        kind,
        value,
        added_at_ms: id_core::time::unix_ms(),
        reason: form.reason.as_deref().unwrap_or("").trim().to_owned(),
        expires_at_ms,
    };
    match state.local_events.lock().await.add_block(&block) {
        Ok(()) => {
            tracing::info!("[routes] Operator block written: {kind:?}");
            Redirect::to(&return_to).into_response()
        }
        Err(err) => {
            tracing::error!("[routes] Could not write the operator block: {err:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html(format!(
                    "<h1>Blocks</h1><p>Could not write the block: {}</p>",
                    crate::templates::html_escape(&format!("{err:#}")),
                )),
            )
                .into_response()
        }
    }
}

/// Form that names the row an unblock removes (`POST /api/blocks/remove`).
#[derive(Debug, Deserialize)]
pub(super) struct UnblockForm {
    /// The blocked value exactly as the Blocks page rendered it.
    value: String,
    /// `peer_key` (default), `ip`, or `topic_tag`.
    kind: Option<String>,
    /// Where to land after the removal.
    return_to: Option<String>,
}

/// Handler to remove one operator block row (`POST /api/blocks/remove`,
/// #2245). Removing a row that is not there still lands back on the page.
pub(super) async fn block_remove_handler(
    State(state): State<AppState>,
    Form(form): Form<UnblockForm>,
) -> Response {
    let return_to = sanitize_return_to(form.return_to.as_deref());
    let kind = match parse_block_kind(form.kind.as_deref()) {
        Ok(kind) => kind,
        Err(message) => return bad_block_request(&message, &return_to, &state.assets),
    };
    let value = match parse_block_value(kind, &form.value) {
        Ok(value) => value,
        Err(message) => return bad_block_request(&message, &return_to, &state.assets),
    };
    match state.local_events.lock().await.remove_block(kind, &value) {
        Ok(removed) => {
            tracing::info!("[routes] Operator block removed: {kind:?} (row present: {removed})");
            Redirect::to(&return_to).into_response()
        }
        Err(err) => {
            tracing::error!("[routes] Could not remove the operator block: {err:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html(format!(
                    "<h1>Blocks</h1><p>Could not remove the block: {}</p>",
                    crate::templates::html_escape(&format!("{err:#}")),
                )),
            )
                .into_response()
        }
    }
}

/// Blocks page handler - every operator block row with unblock actions.
pub(super) async fn blocks_page_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let blocks = match state.local_events.lock().await.blocks() {
        Ok(blocks) => blocks,
        Err(err) => {
            let content = format!(
                "<h1>Blocks</h1><p>Could not read the block list: {}</p>",
                crate::templates::html_escape(&format!("{err:#}")),
            );
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html(render_page("Blocks", &content, "", &state.assets)),
            )
                .into_response();
        }
    };
    let content = render_blocks(&blocks);
    if is_partial_request(&headers) {
        Html(render_main_page_wrapper(&content)).into_response()
    } else {
        Html(render_page("Blocks", &content, "", &state.assets)).into_response()
    }
}

/// API handler for the blocks partial (the Blocks page fragment).
pub(super) async fn blocks_partial_handler(State(state): State<AppState>) -> Response {
    match state.local_events.lock().await.blocks() {
        Ok(blocks) => Html(render_blocks(&blocks)).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Could not read the block list: {err:#}"),
        )
            .into_response(),
    }
}
