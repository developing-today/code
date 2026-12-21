//! HTTP pre-connect capability pre-flight metadata endpoint
//! (`GET /.well-known/id/world/{world_id}/preflight`) and live Pass 1–2
//! capability API routes (`POST /api/caps/{preflight,agreement-diff,purity-regression,parity-drift}`)
//! (`IDEA-0535`, `IDEA-0536`, `IDEA-0579`, `IDEA-0583`, `IDEA-0651`,
//! `IDEA-0652`, `IDEA-0653`).

mod handlers;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause,
};
use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::session_synth::{PREFLIGHT_MEDIA_TYPE, WorldPreflightManifest};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use id_worlds::world_hub::{ResolveError, validate_world_name};
use serde_json::json;

use crate::AppState;
use crate::runs::RunManifest;

use super::apps_common::json_nosniff;

/// Build the Axum 0.8 router for the 5 live pre-flight and capability routes.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/.well-known/id/world/{world_id}/preflight",
            get(well_known_world_preflight),
        )
        .route("/api/caps/preflight", post(handlers::post_caps_preflight))
        .route(
            "/api/caps/agreement-diff",
            post(handlers::post_caps_agreement_diff),
        )
        .route(
            "/api/caps/purity-regression",
            post(handlers::post_caps_purity_regression),
        )
        .route(
            "/api/caps/parity-drift",
            post(handlers::post_caps_parity_drift),
        )
}

/// Resolution result for a live world/app [`WorldPreflightManifest`].
pub(super) enum LiveManifestLookup {
    Found(Box<WorldPreflightManifest>),
    InvalidWorldId(String),
    NotFound(String),
    Unavailable(String),
}

fn is_valid_registered_cap(cap: &str) -> bool {
    cap != "*"
        && cap != UNKNOWN_CAP_USAGE_KEY
        && cap != "RegistryProbe"
        && PROVIDER_REGISTRY.get(cap).is_some()
}

fn build_manifest_from_run_app(run: &RunManifest) -> Result<WorldPreflightManifest, String> {
    let required_names: BTreeSet<String> = run
        .capabilities
        .required
        .iter()
        .filter(|cap| is_valid_registered_cap(cap))
        .cloned()
        .collect();
    let optional_clauses: Vec<OptionalClause> = run
        .capabilities
        .optional
        .iter()
        .filter(|cap| is_valid_registered_cap(cap))
        .enumerate()
        .map(|(idx, cap)| OptionalClause {
            id: format!("opt-{idx}-{cap}"),
            expr: CapExpr::atom(cap.clone()),
            degrade_note: Some(format!("Optional capability `{cap}` unavailable")),
        })
        .collect();

    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(required_names.iter().cloned().map(CapExpr::atom).collect()),
        optional: optional_clauses,
    };

    let mut ceiling_names = PROVIDER_REGISTRY.default_ceiling_names();
    ceiling_names.extend(required_names.iter().cloned());
    for cap in &run.capabilities.optional {
        if is_valid_registered_cap(cap) {
            ceiling_names.insert(cap.clone());
        }
    }
    ceiling_names.retain(|cap| is_valid_registered_cap(cap));
    let host_ceiling = CapOfferSet::from_owned_names(ceiling_names);

    let profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &required_names);
    let purity = profile_purity_level(&profile, &PROVIDER_REGISTRY);
    let release_digest = format!("app:{}:{}", run.app, run.version);

    WorldPreflightManifest::build(
        &run.app,
        release_digest,
        purity,
        vec!["roc-html".to_owned(), "roc-web-wasm".to_owned()],
        &doc,
        &host_ceiling,
        None,
        Vec::new(),
        None,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| err.to_string())
}

/// Resolve a live [`WorldPreflightManifest`] strictly from genuine runtime
/// state (`state.world` read-only `WorldHub::lease(Some(world_id), None)` ->
/// `WorldService::preflight_manifest`, falling back to `state.run_apps`).
/// Never creates a world and never serves hardcoded/stubbed worlds.
pub(super) async fn resolve_live_world_manifest(
    state: &AppState,
    world_id: &str,
) -> LiveManifestLookup {
    if let Err(err) = validate_world_name(world_id) {
        return LiveManifestLookup::InvalidWorldId(err.to_string());
    }

    if let Some(hub) = state.world.as_ref() {
        match hub.lease(Some(world_id), None).await {
            Ok(lease) => match lease.service().preflight_manifest(world_id).await {
                Ok(manifest) => return LiveManifestLookup::Found(Box::new(manifest)),
                Err(err) => {
                    return LiveManifestLookup::Unavailable(format!(
                        "failed to build preflight manifest: {err:#}"
                    ));
                }
            },
            Err(ResolveError::InvalidName) => {
                return LiveManifestLookup::InvalidWorldId("invalid world name".to_owned());
            }
            Err(ResolveError::UnknownWorld) => {}
            Err(err) => {
                return LiveManifestLookup::Unavailable(format!("world unavailable: {err:?}"));
            }
        }
    }

    if let Some(run) = state.run_apps.get(world_id) {
        return match build_manifest_from_run_app(run) {
            Ok(manifest) => LiveManifestLookup::Found(Box::new(manifest)),
            Err(err) => LiveManifestLookup::Unavailable(err),
        };
    }

    LiveManifestLookup::NotFound(format!("unknown world `{world_id}`"))
}

fn preflight_headers_response(
    status: StatusCode,
    etag: &str,
    content_type: Option<&str>,
    body: Body,
) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-cache");
    if let Ok(etag_val) = HeaderValue::from_str(etag) {
        builder = builder.header(header::ETAG, etag_val);
    }
    if let Some(ct) = content_type
        && let Ok(ct_val) = HeaderValue::from_str(ct)
    {
        builder = builder.header(header::CONTENT_TYPE, ct_val);
    }
    builder.body(body).unwrap_or_else(|_err| {
        json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": "failed to build preflight response"}),
        )
    })
}

async fn well_known_world_preflight(
    State(state): State<AppState>,
    Path(world_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    // Check world validity & existence BEFORE evaluating If-None-Match so
    // `If-None-Match: *` on an unknown world fails closed with 404 (RFC 9110).
    let manifest = match resolve_live_world_manifest(&state, &world_id).await {
        LiveManifestLookup::Found(manifest) => manifest,
        LiveManifestLookup::InvalidWorldId(detail) => {
            return json_nosniff(
                StatusCode::BAD_REQUEST,
                json!({"error": "invalid_world_id", "detail": detail}),
            );
        }
        LiveManifestLookup::NotFound(detail) => {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({"error": "world_not_found", "detail": detail}),
            );
        }
        LiveManifestLookup::Unavailable(detail) => {
            return json_nosniff(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "world_unavailable", "detail": detail}),
            );
        }
    };

    let etag = manifest.etag();
    if let Some(if_none_match) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        && manifest.matches_if_none_match(if_none_match)
    {
        return preflight_headers_response(StatusCode::NOT_MODIFIED, &etag, None, Body::empty());
    }

    match manifest.to_canonical_json() {
        Ok(canonical) => preflight_headers_response(
            StatusCode::OK,
            &etag,
            Some(PREFLIGHT_MEDIA_TYPE),
            Body::from(canonical),
        ),
        Err(err) => json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": "preflight_encode_failed", "detail": err.to_string()}),
        ),
    }
}
