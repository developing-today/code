//! Strict JSON handlers for the four live Pass 1–2 `id-caps` POST endpoints:
//! - `POST /api/caps/preflight`
//! - `POST /api/caps/agreement-diff`
//! - `POST /api/caps/purity-regression`
//! - `POST /api/caps/parity-drift`

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use id_caps::cap_agreement::{
    SessionCapabilityAgreement, SilentNarrowingPolicy, evaluate_approval_policy,
};
use id_caps::cap_expr::{CapOfferSet, parse_requirements_toml};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, PinnedPurityEnvelope, SlotCompositionSpec,
    evaluate_purity_regression_gate,
};
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::preflight::ScannedSide;
use id_caps::session_synth::{
    ApprovalDecisionWire, BuiltinSurface, CapOfferSetWire, PlatformDeclarationWire,
    SessionSynthError, SessionSynthRequest, StorageScopePolicy, SynthVerdict,
    WorldPreflightManifest, capture_parity_snapshot_with_aliases, default_surface_identity,
    synthesize_session_caps,
};
use id_caps::specialization::{
    PlatformParitySnapshot, SpecializationManifest, detect_parity_drift,
    parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;

use super::super::apps_common::json_nosniff;
use super::{LiveManifestLookup, resolve_live_world_manifest};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScannedSideInput {
    #[serde(default)]
    capabilities: BTreeSet<String>,
    certified: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CapsPreflightRequest {
    #[serde(default)]
    world_id: Option<String>,
    #[serde(default)]
    manifest: Option<WorldPreflightManifest>,
    #[serde(default)]
    requirements_toml: Option<String>,
    #[serde(default)]
    specializations_toml: Option<String>,
    #[serde(default)]
    specializations: Option<SpecializationManifest>,
    #[serde(default)]
    release_digest: Option<String>,
    #[serde(default)]
    purity_level: Option<PurityLevel>,
    #[serde(default)]
    supported_platforms: Vec<String>,
    #[serde(default)]
    host_ceiling: Option<CapOfferSetWire>,
    #[serde(default)]
    storage_scope: Option<StorageScopePolicy>,
    #[serde(default)]
    client_surface: Option<String>,
    #[serde(default)]
    client_platform: Option<PlatformDeclarationWire>,
    #[serde(default)]
    operator_ceiling: Option<CapOfferSetWire>,
    #[serde(default)]
    client_param_ceilings: Option<CapOfferSetWire>,
    #[serde(default)]
    user_denied: BTreeSet<String>,
    #[serde(default)]
    scanned: Option<ScannedSideInput>,
    #[serde(default)]
    storage_scope_override: Option<StorageScopePolicy>,
    #[serde(default)]
    agreed_at_seq: u64,
    #[serde(default)]
    previous_agreement: Option<SessionCapabilityAgreement>,
    #[serde(default)]
    approval_policy: Option<SilentNarrowingPolicy>,
}

fn bad_request(code: &str, detail: impl Into<String>) -> Response {
    json_nosniff(
        StatusCode::BAD_REQUEST,
        json!({"error": code, "detail": detail.into()}),
    )
}

fn serialize_json_nosniff<T: serde::Serialize>(status: StatusCode, payload: &T) -> Response {
    match serde_json::to_value(payload) {
        Ok(val) => json_nosniff(status, val),
        Err(err) => json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": "serialization_failed", "detail": err.to_string()}),
        ),
    }
}

pub(super) async fn post_caps_preflight(
    State(state): State<AppState>,
    Json(req): Json<CapsPreflightRequest>,
) -> Response {
    let source_count = usize::from(req.world_id.is_some())
        + usize::from(req.manifest.is_some())
        + usize::from(req.requirements_toml.is_some());
    if source_count != 1 {
        return bad_request(
            "ambiguous_preflight_source",
            "specify exactly one of `world_id`, `manifest`, or `requirements_toml`",
        );
    }

    let manifest = if let Some(world_id) = req.world_id.as_deref() {
        match resolve_live_world_manifest(&state, world_id).await {
            LiveManifestLookup::Found(m) => *m,
            LiveManifestLookup::InvalidWorldId(detail) => {
                return bad_request("invalid_world_id", detail);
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
        }
    } else if let Some(manifest) = req.manifest {
        if let Err(err) = manifest.validate(&PROVIDER_REGISTRY) {
            return bad_request("invalid_manifest", err.to_string());
        }
        manifest
    } else if let Some(raw_toml) = req.requirements_toml.as_deref() {
        let doc = match parse_requirements_toml(raw_toml) {
            Ok(doc) => doc,
            Err(err) => return bad_request("invalid_requirements_toml", err.to_string()),
        };
        if req.specializations.is_some() && req.specializations_toml.is_some() {
            return bad_request(
                "ambiguous_specializations",
                "specify at most one of `specializations` or `specializations_toml`",
            );
        }
        let specializations = match (&req.specializations, req.specializations_toml.as_deref()) {
            (Some(spec), None) => Some(spec.clone()),
            (None, Some(raw_spec)) => match parse_specializations_toml(raw_spec) {
                Ok(parsed) => Some(parsed),
                Err(err) => return bad_request("invalid_specializations_toml", err.to_string()),
            },
            _ => None,
        };
        let host_ceiling = req.host_ceiling.as_ref().map_or_else(
            || CapOfferSet::from_owned_names(PROVIDER_REGISTRY.default_ceiling_names()),
            CapOfferSetWire::to_offer_set,
        );
        let release_digest = req
            .release_digest
            .unwrap_or_else(|| "inline:preflight".to_owned());
        let purity = req.purity_level.unwrap_or(PurityLevel::UnscopedImpure);
        match WorldPreflightManifest::build(
            "inline-preflight",
            release_digest,
            purity,
            req.supported_platforms,
            &doc,
            &host_ceiling,
            specializations,
            Vec::new(),
            req.storage_scope,
            &PROVIDER_REGISTRY,
        ) {
            Ok(m) => m,
            Err(err) => return bad_request("invalid_manifest", err.to_string()),
        }
    } else {
        return bad_request("missing_preflight_source", "no preflight source supplied");
    };

    if req.client_surface.is_some() && req.client_platform.is_some() {
        return bad_request(
            "ambiguous_client_platform",
            "specify at most one of `client_surface` or `client_platform`",
        );
    }

    let client_decl = if let Some(wire) = &req.client_platform {
        let decl = match wire.to_declaration() {
            Ok(decl) => decl,
            Err(err) => return bad_request("invalid_client_platform", err.to_string()),
        };
        if let Err(err) = validate_platform_declaration(&decl, None) {
            return bad_request("invalid_client_platform", format!("{err:?}"));
        }
        decl
    } else if let Some(surface_raw) = req.client_surface.as_deref() {
        let Some(surface) = BuiltinSurface::parse(surface_raw) else {
            return bad_request(
                "unknown_client_surface",
                format!("unknown client surface `{surface_raw}`"),
            );
        };
        surface.declaration(default_surface_identity(surface), 1, 0)
    } else {
        BuiltinSurface::WebWasm.declaration(default_surface_identity(BuiltinSurface::WebWasm), 1, 0)
    };

    let operator_ceiling = req
        .operator_ceiling
        .as_ref()
        .map(CapOfferSetWire::to_offer_set);
    let client_param_ceilings = req
        .client_param_ceilings
        .as_ref()
        .map(CapOfferSetWire::to_offer_set);
    let scanned = req.scanned.map(|s| ScannedSide {
        capabilities: s.capabilities,
        certified: s.certified,
    });

    let synth_req = SessionSynthRequest {
        manifest: &manifest,
        client_platform: &client_decl,
        operator_ceiling: operator_ceiling.as_ref(),
        client_param_ceilings: client_param_ceilings.as_ref(),
        user_denied: &req.user_denied,
        scanned: scanned.as_ref(),
        storage_scope_override: req.storage_scope_override,
        agreed_at_seq: req.agreed_at_seq,
        previous_agreement: req.previous_agreement.as_ref(),
        approval_policy: req.approval_policy,
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    };

    match synthesize_session_caps(&synth_req) {
        Ok(outcome) => {
            let status = if outcome.verdict == SynthVerdict::Refused {
                StatusCode::UNPROCESSABLE_ENTITY
            } else {
                StatusCode::OK
            };
            serialize_json_nosniff(status, &outcome)
        }
        Err(err @ SessionSynthError::PurityCeilingExceeded { .. }) => json_nosniff(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({"error": "purity_ceiling_exceeded", "detail": err.to_string()}),
        ),
        Err(err) => bad_request("preflight_synthesis_error", err.to_string()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AgreementDiffRequest {
    baseline: SessionCapabilityAgreement,
    candidate: SessionCapabilityAgreement,
    #[serde(default)]
    baseline_requirements_toml: Option<String>,
    #[serde(default)]
    candidate_requirements_toml: Option<String>,
    #[serde(default)]
    policy: Option<SilentNarrowingPolicy>,
}

pub(super) async fn post_caps_agreement_diff(Json(req): Json<AgreementDiffRequest>) -> Response {
    let base_doc = match req.baseline_requirements_toml.as_deref() {
        Some(raw) => match parse_requirements_toml(raw) {
            Ok(doc) => Some(doc),
            Err(err) => return bad_request("invalid_baseline_requirements_toml", err.to_string()),
        },
        None => None,
    };
    let cand_doc = match req.candidate_requirements_toml.as_deref() {
        Some(raw) => match parse_requirements_toml(raw) {
            Ok(doc) => Some(doc),
            Err(err) => return bad_request("invalid_candidate_requirements_toml", err.to_string()),
        },
        None => None,
    };
    let policy = req.policy.unwrap_or_default();
    let decision = evaluate_approval_policy(
        &req.baseline,
        &req.candidate,
        base_doc.as_ref(),
        cand_doc.as_ref(),
        Some(&PROVIDER_REGISTRY),
        &policy,
    );
    let wire = ApprovalDecisionWire::from(&decision);
    serialize_json_nosniff(StatusCode::OK, &wire)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SlotPurityInput {
    slot_id: String,
    app_id: String,
    mode: CompositionMode,
    #[serde(default)]
    child_capabilities: Vec<String>,
    child_certified: bool,
    #[serde(default)]
    shared_writable_channels: BTreeSet<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PurityRegressionRequest {
    pinned: PinnedPurityEnvelope,
    #[serde(default)]
    host_capabilities: Vec<String>,
    host_certified: bool,
    #[serde(default)]
    candidate_slots: Vec<SlotPurityInput>,
}

/// Derive a [`CapabilityProfile`] strictly server-side via
/// [`CapabilityProfile::from_names`] so untrusted callers can never forge
/// impure capabilities inside the `pure` set or bypass `certified = false`.
pub(super) fn derive_server_profile(capabilities: &[String], certified: bool) -> CapabilityProfile {
    let names: BTreeSet<String> = capabilities.iter().cloned().collect();
    let mut profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
    profile.certified = profile.certified && certified;
    profile
}

pub(super) async fn post_caps_purity_regression(
    Json(req): Json<PurityRegressionRequest>,
) -> Response {
    let mut seen_slots = BTreeSet::new();
    let mut specs = Vec::with_capacity(req.candidate_slots.len());
    for slot in &req.candidate_slots {
        if slot.slot_id.trim().is_empty() {
            return bad_request("invalid_slot_id", "slot_id must not be empty");
        }
        if slot.app_id.trim().is_empty() {
            return bad_request("invalid_app_id", "app_id must not be empty");
        }
        if !seen_slots.insert(slot.slot_id.as_str()) {
            return bad_request(
                "duplicate_slot_id",
                format!("duplicate slot_id `{}`", slot.slot_id),
            );
        }
        specs.push(SlotCompositionSpec {
            slot_id: slot.slot_id.clone(),
            app_id: slot.app_id.clone(),
            mode: slot.mode,
            child_profile: derive_server_profile(&slot.child_capabilities, slot.child_certified),
            shared_writable_channels: slot.shared_writable_channels.clone(),
        });
    }

    let host_profile = derive_server_profile(&req.host_capabilities, req.host_certified);
    let verdict =
        evaluate_purity_regression_gate(&req.pinned, &host_profile, &specs, &PROVIDER_REGISTRY);
    serialize_json_nosniff(StatusCode::OK, &verdict)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ParityDriftRequest {
    #[serde(default)]
    baseline_snapshot: Option<PlatformParitySnapshot>,
    #[serde(default)]
    candidate_snapshot: Option<PlatformParitySnapshot>,
    #[serde(default)]
    baseline_specializations_toml: Option<String>,
    #[serde(default)]
    baseline_specializations: Option<SpecializationManifest>,
    #[serde(default)]
    baseline_platform: Option<PlatformDeclarationWire>,
    #[serde(default)]
    candidate_specializations_toml: Option<String>,
    #[serde(default)]
    candidate_specializations: Option<SpecializationManifest>,
    #[serde(default)]
    candidate_platform: Option<PlatformDeclarationWire>,
}

fn parse_spec_input(
    direct: Option<SpecializationManifest>,
    raw_toml: Option<&str>,
    label: &str,
) -> Result<SpecializationManifest, String> {
    match (direct, raw_toml) {
        (Some(_), Some(_)) => Err(format!(
            "specify at most one of `{label}_specializations` or `{label}_specializations_toml`"
        )),
        (Some(spec), None) => Ok(spec),
        (None, Some(toml_str)) => parse_specializations_toml(toml_str).map_err(|e| e.to_string()),
        (None, None) => Err(format!("missing `{label}` specializations manifest")),
    }
}

pub(super) async fn post_caps_parity_drift(Json(req): Json<ParityDriftRequest>) -> Response {
    let has_snapshot_mode = req.baseline_snapshot.is_some() || req.candidate_snapshot.is_some();
    let has_upgrade_mode = req.baseline_specializations.is_some()
        || req.baseline_specializations_toml.is_some()
        || req.baseline_platform.is_some()
        || req.candidate_specializations.is_some()
        || req.candidate_specializations_toml.is_some()
        || req.candidate_platform.is_some();

    if has_snapshot_mode == has_upgrade_mode {
        return bad_request(
            "ambiguous_parity_drift_mode",
            "specify either snapshot pair OR manifest+platform declaration pair, never both or neither",
        );
    }

    let report = if has_snapshot_mode {
        let (Some(baseline), Some(candidate)) = (req.baseline_snapshot, req.candidate_snapshot)
        else {
            return bad_request(
                "incomplete_snapshots",
                "both `baseline_snapshot` and `candidate_snapshot` are required",
            );
        };
        detect_parity_drift(&baseline, &candidate)
    } else {
        let base_spec = match parse_spec_input(
            req.baseline_specializations,
            req.baseline_specializations_toml.as_deref(),
            "baseline",
        ) {
            Ok(spec) => spec,
            Err(detail) => return bad_request("invalid_baseline_specializations", detail),
        };
        let cand_spec = match parse_spec_input(
            req.candidate_specializations,
            req.candidate_specializations_toml.as_deref(),
            "candidate",
        ) {
            Ok(spec) => spec,
            Err(detail) => return bad_request("invalid_candidate_specializations", detail),
        };
        if let Err(err) = validate_specializations(&base_spec, None, &PROVIDER_REGISTRY) {
            return bad_request("invalid_baseline_specializations", err.to_string());
        }
        if let Err(err) = validate_specializations(&cand_spec, None, &PROVIDER_REGISTRY) {
            return bad_request("invalid_candidate_specializations", err.to_string());
        }
        let Some(base_wire) = req.baseline_platform else {
            return bad_request("missing_baseline_platform", "baseline_platform is required");
        };
        let Some(cand_wire) = req.candidate_platform else {
            return bad_request(
                "missing_candidate_platform",
                "candidate_platform is required",
            );
        };
        let base_decl = match base_wire.to_declaration() {
            Ok(d) => d,
            Err(err) => return bad_request("invalid_baseline_platform", err.to_string()),
        };
        let cand_decl = match cand_wire.to_declaration() {
            Ok(d) => d,
            Err(err) => return bad_request("invalid_candidate_platform", err.to_string()),
        };
        if let Err(err) = validate_platform_declaration(&base_decl, None) {
            return bad_request("invalid_baseline_platform", format!("{err:?}"));
        }
        if let Err(err) = validate_platform_declaration(&cand_decl, None) {
            return bad_request("invalid_candidate_platform", format!("{err:?}"));
        }
        let base_snap = capture_parity_snapshot_with_aliases(&base_spec, &base_decl);
        let cand_snap = capture_parity_snapshot_with_aliases(&cand_spec, &cand_decl);
        detect_parity_drift(&base_snap, &cand_snap)
    };

    let summary = report.render_summary();
    let has_drift = report.has_drift();
    let has_regressions = report.has_regressions();
    let requires_blocking_action = report.requires_blocking_action();
    json_nosniff(
        StatusCode::OK,
        json!({
            "report": report,
            "summary": summary,
            "has_drift": has_drift,
            "has_regressions": has_regressions,
            "requires_blocking_action": requires_blocking_action,
        }),
    )
}
