//! Read-only `/id-world/1` pre-flight manifest synthesis and join agreement
//! confirmation (`IDEA-0535`, `IDEA-0536`, `IDEA-0579`).
//!
//! [`WorldService::preflight_manifest`] is shared directly between `/id-world/1`
//! (`ClientFrame::PreflightQuery` -> `ServerFrame::PreflightManifest`) and
//! `id-web` (`GET /.well-known/id/world/{world_id}/preflight`) so both
//! transports emit the exact same canonical JSON bytes, BLAKE3
//! `manifest_digest`, and RFC 9110 `ETag`.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use anyhow::Context as _;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::session_synth::{
    BuiltinSurface, SessionSynthRequest, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    SynthVerdict, WorldPreflightManifest, ct_eq_32, default_surface_identity, hex_decode_32,
    synthesize_session_caps,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};

use crate::world::{FileMode, FileScope, JoinCapability};

use super::types::{MAX_CAPABILITY_BYTES, ServerFrame, SessionIo, WorldService};
use super::{send_error, send_json};

const SUPPORTED_WORLD_PLATFORMS: &[&str] = &[
    "roc-gemini",
    "roc-gopher",
    "roc-html",
    "roc-ssh",
    "roc-stdio",
    "roc-telnet",
    "roc-web-wasm",
    "roc-world",
];

fn is_valid_registered_cap(cap: &str) -> bool {
    cap != "*"
        && cap != UNKNOWN_CAP_USAGE_KEY
        && cap != "RegistryProbe"
        && PROVIDER_REGISTRY.get(cap).is_some()
}

impl WorldService {
    /// Build a live, read-only, content-addressed [`WorldPreflightManifest`]
    /// directly from this world's active capability report, file policy, and
    /// active module hash.
    ///
    /// Shared by both `/id-world/1` `preflight_query` and HTTP
    /// `GET /.well-known/id/world/{world_id}/preflight` for exact byte and
    /// digest parity.
    pub async fn preflight_manifest(
        &self,
        world_id: &str,
    ) -> anyhow::Result<WorldPreflightManifest> {
        let caps_report = self
            .world
            .caps_report()
            .await
            .context("read world capability report for preflight")?;
        let policy = self
            .world
            .policy()
            .await
            .context("read world policy for preflight")?;
        let release_digest = self
            .active_module_hash()
            .await
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(|| "world:no-module".to_owned());

        let required_names: BTreeSet<String> = caps_report
            .requested
            .iter()
            .filter(|cap| is_valid_registered_cap(cap))
            .cloned()
            .collect();
        let required_expr =
            CapExpr::AllOf(required_names.iter().cloned().map(CapExpr::atom).collect());
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: required_expr,
            optional: Vec::new(),
        };

        let raw_ceiling: Vec<String> = if !caps_report.ceiling.is_empty() {
            caps_report.ceiling
        } else if !caps_report.catalog.is_empty() {
            caps_report.catalog
        } else {
            PROVIDER_REGISTRY
                .default_ceiling_names()
                .into_iter()
                .collect()
        };
        let ceiling_names: BTreeSet<String> = raw_ceiling
            .into_iter()
            .filter(|cap| is_valid_registered_cap(cap))
            .collect();
        let host_ceiling = CapOfferSet::from_owned_names(ceiling_names);

        let scope_kind = match policy.file_scope {
            FileScope::Confined => StorageScopeKind::PerWorldUser,
            FileScope::Unrestricted => StorageScopeKind::PerWorld,
        };
        let access_mode = if policy.file_allowed(FileMode::Write, true) {
            StorageAccessMode::Rw
        } else {
            StorageAccessMode::Ro
        };
        let storage_scope = StorageScopePolicy::new(scope_kind, access_mode, None, None);

        let req_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &required_names);
        let purity_level = profile_purity_level(&req_profile, &PROVIDER_REGISTRY);

        let supported_platforms: Vec<String> = SUPPORTED_WORLD_PLATFORMS
            .iter()
            .map(|p| (*p).to_owned())
            .collect();

        WorldPreflightManifest::build(
            world_id,
            release_digest,
            purity_level,
            supported_platforms,
            &doc,
            &host_ceiling,
            None,
            Vec::new(),
            Some(storage_scope),
            &PROVIDER_REGISTRY,
        )
        .context("build WorldPreflightManifest from live WorldService")
    }
}

/// Serve one query-phase `ClientFrame::PreflightQuery` without writing to the
/// journal or closing the session (caller keeps `Phase::Query` open).
pub(crate) async fn handle_preflight_query<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    world_name: &str,
    capability: String,
    surface: Option<String>,
) -> bool {
    if capability.len() > MAX_CAPABILITY_BYTES {
        let _ = send_error(service.frame_meter(), io, "invalid join capability").await;
        return false;
    }
    let token = JoinCapability::from_wire(capability);
    if service.world().participant_id(token).await.is_err() {
        let _ = send_error(service.frame_meter(), io, "join denied").await;
        return false;
    }
    io.mark_authorized();

    let resolved_surface = if let Some(raw) = surface.as_deref() {
        let Some(parsed) = BuiltinSurface::parse(raw) else {
            let _ = send_error(service.frame_meter(), io, "unknown preflight surface").await;
            return false;
        };
        parsed
    } else {
        BuiltinSurface::WorldSession
    };

    let Ok(manifest) = service.preflight_manifest(world_name).await else {
        let _ = send_error(service.frame_meter(), io, "preflight manifest unavailable").await;
        return false;
    };

    let client_decl =
        resolved_surface.declaration(default_surface_identity(resolved_surface), 1, 0);
    let empty_denied = BTreeSet::new();
    let synth_req = SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client_decl,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &empty_denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 0,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };

    let (agreement_digest, parity_card) = match synthesize_session_caps(&synth_req) {
        Ok(outcome) => (
            outcome
                .agreement
                .as_ref()
                .map(id_caps::cap_agreement::SessionCapabilityAgreement::agreement_hash_hex),
            Some(outcome.parity_card),
        ),
        Err(_) => (None, None),
    };

    let Ok(canonical_json) = manifest.to_canonical_json() else {
        let _ = send_error(
            service.frame_meter(),
            io,
            "preflight manifest encoding failed",
        )
        .await;
        return false;
    };
    let Ok(manifest_value) = serde_json::from_str::<serde_json::Value>(&canonical_json) else {
        let _ = send_error(
            service.frame_meter(),
            io,
            "preflight manifest encoding failed",
        )
        .await;
        return false;
    };

    send_json(
        service.frame_meter(),
        io,
        &ServerFrame::PreflightManifest {
            manifest: manifest_value,
            manifest_digest: manifest.manifest_digest_hex().to_owned(),
            etag: manifest.etag(),
            agreement_digest,
            parity_card,
        },
    )
    .await
}

/// Verify optional `expected_agreement_digest` during `ClientFrame::Join`
/// before any snapshot or event-replay frame is emitted.
///
/// Returns `Some(None)` for legacy joins without `expected_agreement_digest`,
/// `Some(Some(hex))` when confirmed, or `None` after sending a fail-closed
/// `ServerFrame::Error`.
pub(crate) async fn verify_join_or_send<I: SessionIo>(
    service: &WorldService,
    io: &mut I,
    world_name: &str,
    join_preflight: &super::types::JoinPreflight,
) -> Option<Option<String>> {
    match verify_join_agreement(
        service,
        world_name,
        join_preflight.expected_agreement_digest.as_deref(),
        join_preflight.preflight_surface.as_deref(),
    )
    .await
    {
        Ok(confirmed) => Some(confirmed),
        Err(message) => {
            let _ = send_error(service.frame_meter(), io, message).await;
            None
        }
    }
}

/// Pure fail-closed verification of `expected_agreement_digest` against the
/// live world's synthesized [`WorldPreflightManifest`] for `preflight_surface`.
pub(crate) async fn verify_join_agreement(
    service: &WorldService,
    world_name: &str,
    expected_agreement_digest: Option<&str>,
    preflight_surface: Option<&str>,
) -> Result<Option<String>, &'static str> {
    let Some(expected_hex) = expected_agreement_digest else {
        return Ok(None);
    };
    let expected_bytes = hex_decode_32(expected_hex, "expected_agreement_digest")
        .map_err(|_err| "invalid expected_agreement_digest")?;
    let resolved_surface = match preflight_surface {
        Some(raw) => BuiltinSurface::parse(raw).ok_or("unknown preflight surface")?,
        None => BuiltinSurface::WorldSession,
    };

    let manifest = service
        .preflight_manifest(world_name)
        .await
        .map_err(|_err| "preflight manifest unavailable")?;
    let client_decl =
        resolved_surface.declaration(default_surface_identity(resolved_surface), 1, 0);
    let empty_denied = BTreeSet::new();
    let outcome = synthesize_session_caps(&SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client_decl,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied: &empty_denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 0,
        previous_agreement: None,
        approval_policy: None,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    })
    .map_err(|_err| "preflight synthesis failed")?;

    if outcome.verdict == SynthVerdict::Refused {
        return Err("preflight capability refusal");
    }
    let Some(agreement) = outcome.agreement else {
        return Err("preflight capability refusal");
    };
    if !ct_eq_32(&expected_bytes, &agreement.agreement_hash) {
        return Err("agreement digest mismatch");
    }
    Ok(Some(agreement.agreement_hash_hex()))
}
