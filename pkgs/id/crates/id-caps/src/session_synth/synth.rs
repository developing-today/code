//! Exact session capability synthesis and strict non-widening intersection.
//!
//! Implements `synthesize_session_caps`, `intersect_offer_sets`,
//! `narrow_client_offers`, client/server symmetry verification, and Pass 1–2
//! gate integration (`IDEA-0535`, `IDEA-0536`, `IDEA-0583`, `IDEA-0651`,
//! `IDEA-0652`, `IDEA-0653`).

use std::collections::{BTreeMap, BTreeSet};

use id_core::canonical_cbor::{Value as CborValue, encode_canonical};
use serde::{Deserialize, Serialize};

use crate::cap_agreement::{
    PreflightRefusal, SessionCapabilityAgreement, SilentNarrowingPolicy, evaluate_approval_policy,
    remediate_shortfall,
};
use crate::cap_expr::{
    CapOfferSet, EvalContext, EvalOutcome, NarrowedCapGrant, ParamVal, collect_referenced_caps,
};
use crate::composition_purity::{
    CapabilityProfile, PinnedPurityEnvelope, PurityRegressionGateVerdict, SlotCompositionSpec,
    evaluate_purity_regression_gate, profile_purity_level,
};
use crate::http_fetch_url::validate_http_fetch_entry;
use crate::platform_declaration::{PlatformDeclaration, validate_platform_declaration};
use crate::preflight::{ScannedSide, negotiate_preflight, preflight_with_expr};
use crate::specialization::{
    ParityDriftReport, PlatformParitySnapshot, SpecializationManifest, SpecializationPreflight,
    detect_parity_drift, evaluate_specializations,
};
use crate::world_caps::{ProviderRegistry, PurityLevel, UNKNOWN_CAP_USAGE_KEY};

use super::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy, WorldPreflightManifest,
};
use super::platforms::platform_aliases_match;
use super::wire_serde::{ApprovalDecisionWire, params_map_to_cbor};
use super::{
    COMPOUND_EXFIL_USER_FS_PLUS_HTTP, SESSION_BUNDLE_DIGEST_DOMAIN, SESSION_RECEIPT_DIGEST_DOMAIN,
    SessionSynthError, TEST_PROBE_NAME, ct_eq_32, hex_decode_32, hex_encode,
};

/// Synthesis decision returned by [`synthesize_session_caps`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SynthVerdict {
    /// Required and all optional clauses satisfied with zero consent blockers.
    Start,
    /// Required clauses satisfied, one or more optional clauses degraded.
    StartDegraded,
    /// Synthesized agreement requires explicit user consent (widening, purity
    /// regression, or blocking parity drift).
    RequiresConsent,
    /// Requirements or specializations failed closed; connection must be refused.
    Refused,
}

/// Optional multi-slot workspace purity check input (`IDEA-0653`) evaluated
/// alongside session synthesis.
#[derive(Clone, Debug)]
pub struct WorkspacePurityCheckInput<'a> {
    /// Pinned workspace purity baseline.
    pub pinned: &'a PinnedPurityEnvelope,
    /// Host workspace capability profile (derived via `CapabilityProfile::from_names`).
    pub host_profile: &'a CapabilityProfile,
    /// Candidate embedded/integrated workspace slots.
    pub candidate_slots: &'a [SlotCompositionSpec],
}

/// All inputs to [`synthesize_session_caps`].
#[derive(Clone, Debug)]
pub struct SessionSynthRequest<'a> {
    /// Validated world pre-flight manifest.
    pub manifest: &'a WorldPreflightManifest,
    /// Validated client platform declaration.
    pub client_platform: &'a PlatformDeclaration,
    /// Optional operator ceiling further narrowing `manifest.host_ceiling`.
    pub operator_ceiling: Option<&'a CapOfferSet>,
    /// Optional client-side parameter ceilings strictly narrowing
    /// `client_platform.offered_capabilities` (never widening).
    pub client_param_ceilings: Option<&'a CapOfferSet>,
    /// Capabilities explicitly denied by user policy.
    pub user_denied: &'a BTreeSet<String>,
    /// Optional static used-capability scan (`None` performs pre-connect
    /// dry-run synthesis assuming certified declared capabilities).
    pub scanned: Option<&'a ScannedSide>,
    /// Optional operator storage-scope override narrowing `manifest.storage_scope`.
    pub storage_scope_override: Option<StorageScopePolicy>,
    /// Journal/session sequence number bound into the agreement.
    pub agreed_at_seq: u64,
    /// Optional prior baseline agreement for `IDEA-0651` silent-narrowing policy check.
    pub previous_agreement: Option<&'a SessionCapabilityAgreement>,
    /// Optional approval policy (defaults to [`SilentNarrowingPolicy::default`]
    /// when `previous_agreement` is `Some`).
    pub approval_policy: Option<SilentNarrowingPolicy>,
    /// Optional workspace purity regression gate inputs (`IDEA-0653`).
    pub workspace_purity: Option<WorkspacePurityCheckInput<'a>>,
    /// Optional prior platform parity snapshot (`IDEA-0652`). Callers evaluating
    /// canonical surface declarations against `app.toml` platform aliases should
    /// capture baselines via [`capture_parity_snapshot_with_aliases`].
    pub previous_parity_snapshot: Option<&'a PlatformParitySnapshot>,
    /// Authoritative provider registry.
    pub registry: &'a ProviderRegistry,
}

/// Auditable, BLAKE3-hashed receipt produced by [`synthesize_session_caps`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSynthesisReceipt {
    /// Target world identifier.
    pub world_id: String,
    /// Release digest bound into the synthesis.
    pub release_digest: String,
    /// Evaluated client platform name.
    pub client_platform: String,
    /// Hex BLAKE3 digest of the evaluated [`WorldPreflightManifest`].
    pub manifest_digest: String,
    /// Synthesis verdict.
    pub verdict: SynthVerdict,
    /// Hex BLAKE3 digest of the [`SessionCapabilityAgreement`], when synthesized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreement_hash: Option<String>,
    /// Hex BLAKE3 digest of the synthesized server capability bundle, when synthesized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_bundle_hash: Option<String>,
    /// Derived purity level of the granted capability set, when synthesized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_purity_level: Option<PurityLevel>,
    /// Optional clause IDs that degraded (were not granted).
    pub degraded_clauses: Vec<String>,
    /// Compound risk warnings emitted for the granted capability combination.
    pub compound_warnings: Vec<String>,
    /// Explicit storage scope disclosures.
    pub storage_disclosures: Vec<String>,
    /// 64-character lowercase hex BLAKE3 digest over
    /// `SESSION_RECEIPT_DIGEST_DOMAIN || canonical_cbor`.
    pub receipt_digest: String,
}

/// Complete deterministic outcome returned by [`synthesize_session_caps`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSynthOutcome {
    /// Final synthesis verdict.
    pub verdict: SynthVerdict,
    /// Synthesized capability agreement (`Some` unless [`SynthVerdict::Refused`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreement: Option<SessionCapabilityAgreement>,
    /// Structured pre-flight refusal with remediation hints (`Some` on `Refused`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<PreflightRefusal>,
    /// Specialization parity evaluation when the manifest declared specializations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialization_preflight: Option<SpecializationPreflight>,
    /// Deterministic Track D §2.5 Pre-Connect Parity Card.
    pub parity_card: String,
    /// Derived purity level of the granted capability set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_purity_level: Option<PurityLevel>,
    /// Optional clause IDs that degraded.
    pub degraded_clauses: Vec<String>,
    /// Compound exfiltration / escalation warnings.
    pub compound_warnings: Vec<String>,
    /// Explicit storage scope disclosures.
    pub storage_disclosures: Vec<String>,
    /// Optional Pass 2 silent-narrowing / re-consent decision (`IDEA-0651`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_decision: Option<ApprovalDecisionWire>,
    /// Optional Pass 2 workspace purity regression gate verdict (`IDEA-0653`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purity_gate: Option<PurityRegressionGateVerdict>,
    /// Optional Pass 2 platform parity drift report (`IDEA-0652`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parity_drift: Option<ParityDriftReport>,
    /// Auditable receipt binding all synthesis outputs.
    pub receipt: SessionSynthesisReceipt,
}

/// Evaluate a [`SpecializationManifest`] for `client_platform` with aliases.
///
/// Bridges canonical surface names and `app.toml` aliases (`gemini` <->
/// `roc-gemini`, `web_html` <-> `roc-html`, etc.) while preserving the original
/// manifest's canonical SHA-256 digest.
#[must_use]
pub fn evaluate_specializations_with_aliases(
    manifest: &SpecializationManifest,
    client_platform: &str,
    offered_caps: &BTreeSet<String>,
) -> SpecializationPreflight {
    let original_digest = manifest.digest();
    let mut normalized = manifest.clone();
    for entry in &mut normalized.entries {
        if platform_aliases_match(client_platform, &entry.platform) {
            client_platform.clone_into(&mut entry.platform);
        }
    }
    let mut result = evaluate_specializations(&normalized, client_platform, offered_caps);
    result.manifest_digest = original_digest;
    result
}

/// Capture a deterministic [`PlatformParitySnapshot`] with platform alias bridging.
///
/// Bridges canonical surface names and `app.toml` aliases (`"world_session"`
/// <-> `"roc-world"`, `"gemini"` <-> `"roc-gemini"`, etc.) while preserving
/// `manifest.digest()` and `declaration.digest()`.
#[must_use]
pub fn capture_parity_snapshot_with_aliases(
    manifest: &SpecializationManifest,
    declaration: &PlatformDeclaration,
) -> PlatformParitySnapshot {
    let offered: BTreeSet<String> = declaration.offered_capabilities.iter().cloned().collect();
    let preflight =
        evaluate_specializations_with_aliases(manifest, &declaration.platform, &offered);
    PlatformParitySnapshot {
        platform: declaration.platform.clone(),
        declaration_epoch: declaration.epoch,
        declaration_digest: declaration.digest(),
        manifest_digest: manifest.digest(),
        preflight,
    }
}

/// Compute the strict non-widening meet of two [`CapOfferSet`]s (plus an
/// optional [`StorageScopePolicy`] narrowing override).
///
/// Enforces exact Track D §3.3 parameter narrowing lattices:
/// - `time.tick.min_interval_ms`: lower bound (`max(a, b)` — slower tick floor).
/// - `http.fetch.allow`: canonical host set intersection (fail-closed if empty
///   or if one side omits `allow`).
/// - `http.fetch.methods`: HTTP method set intersection (defaulting omitted side
///   to `GET`/`HEAD`, fail-closed if empty).
/// - `fs.sandbox.read`/`fs.sandbox.write`/`fs.scoped`: lattice meet on `scope`
///   (`per-world-user < per-world < per-user`) and `mode` (`ro < rw`), plus
///   upper-bound `min` on `max_bytes`/`max_files`.
/// - Numeric upper bounds (`max_bytes`, `max_redirects`, `timeout_ms`,
///   `max_timers`, `max_keys`, `max_item_bytes`): `min(a, b)`.
pub fn intersect_offer_sets(
    a: &CapOfferSet,
    b: &CapOfferSet,
    storage_scope_override: Option<&StorageScopePolicy>,
    registry: &ProviderRegistry,
) -> Result<CapOfferSet, SessionSynthError> {
    for cap in a.caps.keys() {
        validate_offer_cap(cap, "offer_set_a", registry)?;
    }
    for cap in b.caps.keys() {
        validate_offer_cap(cap, "offer_set_b", registry)?;
    }

    let mut out = BTreeMap::new();
    for (cap, params_a) in &a.caps {
        let Some(params_b) = b.caps.get(cap) else {
            continue;
        };
        let intersected = intersect_cap_params(cap, params_a, params_b, storage_scope_override)?;
        out.insert(cap.clone(), intersected);
    }
    Ok(CapOfferSet { caps: out })
}

/// Narrow a [`PlatformDeclaration`]'s offered capabilities using optional
/// client parameter ceilings.
///
/// Fails closed with [`SessionSynthError::ClientOfferWidening`] if
/// `client_param_ceilings` names **any** capability absent from
/// `client_platform.offered_capabilities` — parameter ceilings may only narrow,
/// never inject unoffered capabilities.
pub fn narrow_client_offers(
    client_platform: &PlatformDeclaration,
    client_param_ceilings: Option<&CapOfferSet>,
    registry: &ProviderRegistry,
) -> Result<CapOfferSet, SessionSynthError> {
    validate_platform_declaration(client_platform, None)
        .map_err(|err| SessionSynthError::InvalidClientPlatform(format!("{err:?}")))?;
    let mut base = CapOfferSet::from(client_platform);
    for cap in base.caps.keys() {
        validate_offer_cap(cap, "client_platform", registry)?;
    }
    let Some(ceilings) = client_param_ceilings else {
        return Ok(base);
    };
    for (cap, ceiling_params) in &ceilings.caps {
        validate_offer_cap(cap, "client_param_ceilings", registry)?;
        if !base.caps.contains_key(cap) {
            return Err(SessionSynthError::ClientOfferWidening { cap: cap.clone() });
        }
        let validated = intersect_cap_params(cap, ceiling_params, ceiling_params, None)?;
        base.caps.insert(cap.clone(), validated);
    }
    Ok(base)
}

/// Run exact, deterministic session capability synthesis.
///
/// Combines [`WorldPreflightManifest`], [`PlatformDeclaration`], operator and
/// client ceilings, [`preflight_with_expr`], [`negotiate_preflight`],
/// [`remediate_shortfall`], derived purity ceiling verification, compound
/// exfiltration detection, and optional Pass 2 checks (`IDEA-0651`,
/// `IDEA-0652`, `IDEA-0653`).
pub fn synthesize_session_caps(
    req: &SessionSynthRequest<'_>,
) -> Result<SessionSynthOutcome, SessionSynthError> {
    req.manifest.validate(req.registry)?;
    validate_platform_declaration(req.client_platform, None)
        .map_err(|err| SessionSynthError::InvalidClientPlatform(format!("{err:?}")))?;

    let effective_storage_scope = match (&req.manifest.storage_scope, &req.storage_scope_override) {
        (Some(m), Some(o)) => Some(m.narrow(o)),
        (Some(m), None) => Some(m.clone()),
        (None, Some(o)) => Some(o.clone()),
        (None, None) => None,
    };

    let manifest_ceiling = req.manifest.host_ceiling.to_offer_set();
    let effective_host_ceiling = match req.operator_ceiling {
        Some(op) => intersect_offer_sets(
            &manifest_ceiling,
            op,
            effective_storage_scope.as_ref(),
            req.registry,
        )?,
        None => intersect_offer_sets(
            &manifest_ceiling,
            &manifest_ceiling,
            effective_storage_scope.as_ref(),
            req.registry,
        )?,
    };

    let effective_client_offers =
        narrow_client_offers(req.client_platform, req.client_param_ceilings, req.registry)?;

    let doc = req
        .manifest
        .requirements
        .to_requirements_doc()
        .map_err(|err| {
            SessionSynthError::InvalidManifest(super::PreflightManifestError::InvalidRequirements(
                err.to_string(),
            ))
        })?;

    let offered_intersection: BTreeSet<String> = effective_host_ceiling
        .caps
        .keys()
        .filter(|cap| {
            effective_client_offers.caps.contains_key(*cap) && !req.user_denied.contains(*cap)
        })
        .cloned()
        .collect();

    let spec_preflight = req.manifest.specializations.as_ref().map(|spec| {
        evaluate_specializations_with_aliases(
            spec,
            &req.client_platform.platform,
            &offered_intersection,
        )
    });
    let parity_card = req
        .manifest
        .render_parity_card(&req.client_platform.platform, &offered_intersection);

    let default_scan = ScannedSide {
        capabilities: collect_referenced_caps(&doc.required),
        certified: true,
    };
    let effective_scan = req.scanned.unwrap_or(&default_scan);

    let eval_ctx = EvalContext {
        registry: req.registry,
        host_ceiling: &effective_host_ceiling,
        client_offers: &effective_client_offers,
        user_denied: req.user_denied,
        release_digest: &req.manifest.release_digest,
    };

    let expr_report = preflight_with_expr(&doc, effective_scan, &eval_ctx);
    let spec_blocks = spec_preflight.as_ref().is_some_and(|sp| !sp.passes());
    if !expr_report.passes() || spec_blocks {
        let refusal = match expr_report.into_session_agreement(
            &req.manifest.world_id,
            &req.manifest.release_digest,
            &req.client_platform.platform,
            spec_preflight.as_ref(),
            None,
            req.agreed_at_seq,
        ) {
            Err(mut refusal) => {
                if refusal.remediations.is_empty()
                    && let Some(ref shortfall) = refusal.shortfall
                {
                    refusal.remediations = remediate_shortfall(shortfall);
                }
                *refusal
            }
            Ok(_) => PreflightRefusal {
                world_id: req.manifest.world_id.clone(),
                release_digest: req.manifest.release_digest.clone(),
                client_platform: req.client_platform.platform.clone(),
                shortfall: None,
                remediations: Vec::new(),
                unsupported_specializations: Vec::new(),
                scanned_uncertified: !effective_scan.certified,
                scanned_exceeds_declared: BTreeSet::new(),
                scanned_not_granted: BTreeSet::new(),
            },
        };
        let receipt = build_receipt(
            req.manifest,
            &req.client_platform.platform,
            SynthVerdict::Refused,
            None,
            None,
            None,
            &[],
            &[],
            &[],
        )?;
        return Ok(SessionSynthOutcome {
            verdict: SynthVerdict::Refused,
            agreement: None,
            refusal: Some(refusal),
            specialization_preflight: spec_preflight,
            parity_card,
            granted_purity_level: None,
            degraded_clauses: Vec::new(),
            compound_warnings: Vec::new(),
            storage_disclosures: Vec::new(),
            approval_decision: None,
            purity_gate: None,
            parity_drift: None,
            receipt,
        });
    }

    let granted_map = match &expr_report.outcome {
        EvalOutcome::Satisfied { granted, .. } => granted.clone(),
        EvalOutcome::Unsatisfied { .. } => BTreeMap::new(),
    };
    let granted_names: BTreeSet<String> = granted_map.keys().cloned().collect();
    let mut granted_profile = CapabilityProfile::from_names(req.registry, &granted_names);
    granted_profile.certified = effective_scan.certified && granted_profile.certified;
    let derived_purity = profile_purity_level(&granted_profile, req.registry);

    if derived_purity > req.manifest.purity_level {
        return Err(SessionSynthError::PurityCeilingExceeded {
            declared: req.manifest.purity_level,
            derived: derived_purity,
        });
    }

    let manifest_digest = req.manifest.manifest_digest_bytes()?;
    let server_bundle_hash = compute_server_bundle_hash(
        &req.manifest.world_id,
        &req.manifest.release_digest,
        &manifest_digest,
        &granted_map,
        effective_storage_scope.as_ref(),
    )?;

    let agreement = match negotiate_preflight(
        &req.manifest.world_id,
        &req.client_platform.platform,
        &doc,
        effective_scan,
        spec_preflight.as_ref(),
        &eval_ctx,
        Some(server_bundle_hash),
        req.agreed_at_seq,
    ) {
        Ok(agreement) => agreement,
        Err(refusal) => {
            let receipt = build_receipt(
                req.manifest,
                &req.client_platform.platform,
                SynthVerdict::Refused,
                None,
                None,
                None,
                &[],
                &[],
                &[],
            )?;
            return Ok(SessionSynthOutcome {
                verdict: SynthVerdict::Refused,
                agreement: None,
                refusal: Some(*refusal),
                specialization_preflight: spec_preflight,
                parity_card,
                granted_purity_level: None,
                degraded_clauses: Vec::new(),
                compound_warnings: Vec::new(),
                storage_disclosures: Vec::new(),
                approval_decision: None,
                purity_gate: None,
                parity_drift: None,
                receipt,
            });
        }
    };

    let degraded_clauses: Vec<String> = agreement
        .optional_status
        .iter()
        .filter(|opt| !opt.granted)
        .map(|opt| opt.id.clone())
        .collect();

    let (compound_warnings, storage_disclosures) = compute_compound_and_storage_disclosures(
        &agreement.granted,
        effective_storage_scope.as_ref(),
    );

    let mut requires_consent = false;

    let approval_decision = req.previous_agreement.map(|prev| {
        let policy = req.approval_policy.unwrap_or_default();
        let decision =
            evaluate_approval_policy(prev, &agreement, None, None, Some(req.registry), &policy);
        if !decision.is_auto_approved() {
            requires_consent = true;
        }
        ApprovalDecisionWire::from(&decision)
    });

    let purity_gate = req.workspace_purity.as_ref().map(|wp| {
        let verdict = evaluate_purity_regression_gate(
            wp.pinned,
            wp.host_profile,
            wp.candidate_slots,
            req.registry,
        );
        if !verdict.passed || verdict.requires_confirmation {
            requires_consent = true;
        }
        verdict
    });

    let parity_drift = match (req.previous_parity_snapshot, &req.manifest.specializations) {
        (Some(prev_snap), Some(spec)) => {
            let curr_snap = capture_parity_snapshot_with_aliases(spec, req.client_platform);
            let report = detect_parity_drift(prev_snap, &curr_snap);
            if report.requires_blocking_action() {
                requires_consent = true;
            }
            Some(report)
        }
        _ => None,
    };

    let verdict = if requires_consent {
        SynthVerdict::RequiresConsent
    } else if !degraded_clauses.is_empty() {
        SynthVerdict::StartDegraded
    } else {
        SynthVerdict::Start
    };

    let agreement_hash_hex = agreement.agreement_hash_hex();
    let bundle_hash_hex = hex_encode(&server_bundle_hash);
    let receipt = build_receipt(
        req.manifest,
        &req.client_platform.platform,
        verdict,
        Some(&agreement_hash_hex),
        Some(&bundle_hash_hex),
        Some(derived_purity),
        &degraded_clauses,
        &compound_warnings,
        &storage_disclosures,
    )?;

    Ok(SessionSynthOutcome {
        verdict,
        agreement: Some(agreement),
        refusal: None,
        specialization_preflight: spec_preflight,
        parity_card,
        granted_purity_level: Some(derived_purity),
        degraded_clauses,
        compound_warnings,
        storage_disclosures,
        approval_decision,
        purity_gate,
        parity_drift,
        receipt,
    })
}

/// Verify exact `IDEA-0536` client/server pre-flight synthesis convergence:
/// matching verdict, agreement peer hash, bundle hash, granted capability set,
/// and constant-time `receipt_digest` equality.
pub fn verify_synthesis_symmetry(
    server: &SessionSynthOutcome,
    client: &SessionSynthOutcome,
) -> Result<(), SessionSynthError> {
    if server.verdict != client.verdict {
        return Err(SessionSynthError::SymmetryMismatch(format!(
            "verdict diverged: server={:?}, client={:?}",
            server.verdict, client.verdict
        )));
    }
    match (&server.agreement, &client.agreement) {
        (Some(s_ag), Some(c_ag)) => {
            s_ag.matches_peer(c_ag).map_err(|err| {
                SessionSynthError::SymmetryMismatch(format!("agreement mismatch: {err}"))
            })?;
            if s_ag.granted != c_ag.granted {
                return Err(SessionSynthError::SymmetryMismatch(
                    "granted capability maps diverged".to_owned(),
                ));
            }
        }
        (None, None) => {}
        _ => {
            return Err(SessionSynthError::SymmetryMismatch(
                "one side synthesized an agreement while the other did not".to_owned(),
            ));
        }
    }
    if server.receipt.server_bundle_hash != client.receipt.server_bundle_hash {
        return Err(SessionSynthError::SymmetryMismatch(
            "server_bundle_hash diverged".to_owned(),
        ));
    }
    let s_dig = hex_decode_32(&server.receipt.receipt_digest, "server.receipt_digest")?;
    let c_dig = hex_decode_32(&client.receipt.receipt_digest, "client.receipt_digest")?;
    if !ct_eq_32(&s_dig, &c_dig) {
        return Err(SessionSynthError::SymmetryMismatch(format!(
            "receipt_digest diverged: server={}, client={}",
            server.receipt.receipt_digest, client.receipt.receipt_digest
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Internal parameter intersection & receipt helpers
// ---------------------------------------------------------------------------

fn validate_offer_cap(
    cap: &str,
    context: &'static str,
    registry: &ProviderRegistry,
) -> Result<(), SessionSynthError> {
    if cap == "*" || cap == UNKNOWN_CAP_USAGE_KEY || cap == TEST_PROBE_NAME {
        return Err(SessionSynthError::DisallowedCapability {
            context,
            capability: cap.to_owned(),
        });
    }
    if registry.get(cap).is_none() {
        return Err(SessionSynthError::DisallowedCapability {
            context,
            capability: cap.to_owned(),
        });
    }
    Ok(())
}

fn param_err(cap: &str, param: &str, detail: impl Into<String>) -> SessionSynthError {
    SessionSynthError::ParameterIntersection {
        cap: cap.to_owned(),
        param: param.to_owned(),
        detail: detail.into(),
    }
}

fn intersect_cap_params(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
    storage_scope_override: Option<&StorageScopePolicy>,
) -> Result<BTreeMap<String, ParamVal>, SessionSynthError> {
    match cap {
        "time.tick" => intersect_time_tick(cap, params_a, params_b),
        "http.fetch" => intersect_http_fetch(cap, params_a, params_b),
        "fs.sandbox.read" | "fs.sandbox.write" | "fs.scoped" => {
            intersect_fs(cap, params_a, params_b, storage_scope_override)
        }
        "kv.get" | "kv.set" | "kv.delete" | "blob.get" | "blob.put" | "blob.delete" => {
            intersect_kv_or_blob(cap, params_a, params_b)
        }
        _ => {
            if let Some(unknown) = params_a.keys().chain(params_b.keys()).next() {
                return Err(param_err(
                    cap,
                    unknown,
                    format!("unrecognized parameter `{unknown}` for `{cap}`"),
                ));
            }
            Ok(BTreeMap::new())
        }
    }
}

fn ensure_known_keys(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
    allowed: &[&str],
) -> Result<(), SessionSynthError> {
    for key in params_a.keys().chain(params_b.keys()) {
        if !allowed.contains(&key.as_str()) {
            return Err(param_err(
                cap,
                key,
                format!("unknown parameter `{key}` on `{cap}`"),
            ));
        }
    }
    Ok(())
}

fn parse_int_param(
    cap: &str,
    key: &str,
    val: &ParamVal,
    min_allowed: i64,
) -> Result<i64, SessionSynthError> {
    let ParamVal::Int(n) = val else {
        return Err(param_err(cap, key, "expected integer parameter"));
    };
    if *n < min_allowed {
        return Err(param_err(
            cap,
            key,
            format!("integer value {n} is below minimum {min_allowed}"),
        ));
    }
    Ok(*n)
}

fn intersect_upper_int(
    cap: &str,
    key: &str,
    min_allowed: i64,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
    out: &mut BTreeMap<String, ParamVal>,
) -> Result<(), SessionSynthError> {
    let a = params_a
        .get(key)
        .map(|v| parse_int_param(cap, key, v, min_allowed))
        .transpose()?;
    let b = params_b
        .get(key)
        .map(|v| parse_int_param(cap, key, v, min_allowed))
        .transpose()?;
    let narrowed = match (a, b) {
        (Some(va), Some(vb)) => Some(va.min(vb)),
        (Some(va), None) => Some(va),
        (None, Some(vb)) => Some(vb),
        (None, None) => None,
    };
    if let Some(val) = narrowed {
        out.insert(key.to_owned(), ParamVal::Int(val));
    }
    Ok(())
}

fn intersect_time_tick(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, SessionSynthError> {
    ensure_known_keys(cap, params_a, params_b, &["min_interval_ms", "max_timers"])?;
    let mut out = BTreeMap::new();

    // `min_interval_ms` is a LOWER BOUND: narrowing means slower tick floor -> max(a, b)!
    let a_interval = params_a
        .get("min_interval_ms")
        .map(|v| parse_int_param(cap, "min_interval_ms", v, 1))
        .transpose()?;
    let b_interval = params_b
        .get("min_interval_ms")
        .map(|v| parse_int_param(cap, "min_interval_ms", v, 1))
        .transpose()?;
    let narrowed_interval = match (a_interval, b_interval) {
        (Some(va), Some(vb)) => Some(va.max(vb)),
        (Some(va), None) => Some(va),
        (None, Some(vb)) => Some(vb),
        (None, None) => None,
    };
    if let Some(val) = narrowed_interval {
        out.insert("min_interval_ms".to_owned(), ParamVal::Int(val));
    }

    intersect_upper_int(cap, "max_timers", 0, params_a, params_b, &mut out)?;
    Ok(out)
}

fn parse_allow_set(
    cap: &str,
    params: &BTreeMap<String, ParamVal>,
) -> Result<Option<BTreeSet<String>>, SessionSynthError> {
    let Some(val) = params.get("allow") else {
        return Ok(None);
    };
    let ParamVal::StrList(entries) = val else {
        return Err(param_err(cap, "allow", "expected list of host strings"));
    };
    let mut out = BTreeSet::new();
    for entry in entries {
        let canonical = validate_http_fetch_entry(entry).map_err(|err| {
            param_err(
                cap,
                "allow",
                format!("invalid http.fetch allow entry `{entry}`: {err}"),
            )
        })?;
        out.insert(canonical);
    }
    Ok(Some(out))
}

fn parse_methods_set(
    cap: &str,
    params: &BTreeMap<String, ParamVal>,
) -> Result<Option<BTreeSet<String>>, SessionSynthError> {
    let Some(val) = params.get("methods") else {
        return Ok(None);
    };
    let ParamVal::StrList(list) = val else {
        return Err(param_err(
            cap,
            "methods",
            "expected list of HTTP method strings",
        ));
    };
    let mut out = BTreeSet::new();
    for method in list {
        let upper = method.to_ascii_uppercase();
        if !matches!(
            upper.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "DELETE" | "PATCH" | "OPTIONS"
        ) {
            return Err(param_err(
                cap,
                "methods",
                format!("unsupported HTTP method `{method}`"),
            ));
        }
        out.insert(upper);
    }
    Ok(Some(out))
}

fn default_http_methods() -> BTreeSet<String> {
    ["GET".to_owned(), "HEAD".to_owned()].into_iter().collect()
}

fn intersect_http_fetch(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, SessionSynthError> {
    ensure_known_keys(
        cap,
        params_a,
        params_b,
        &[
            "allow",
            "methods",
            "max_bytes",
            "max_redirects",
            "timeout_ms",
        ],
    )?;
    let mut out = BTreeMap::new();

    match (
        parse_allow_set(cap, params_a)?,
        parse_allow_set(cap, params_b)?,
    ) {
        (Some(sa), Some(sb)) => {
            let inter: Vec<String> = sa.intersection(&sb).cloned().collect();
            if inter.is_empty() {
                return Err(param_err(
                    cap,
                    "allow",
                    "intersection of http.fetch allowlists is empty",
                ));
            }
            out.insert("allow".to_owned(), ParamVal::StrList(inter));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(param_err(
                cap,
                "allow",
                "one side omitted http.fetch allowlist; failing closed",
            ));
        }
        (None, None) => {}
    }

    let ma = parse_methods_set(cap, params_a)?;
    let mb = parse_methods_set(cap, params_b)?;
    if ma.is_some() || mb.is_some() {
        let eff_a = ma.unwrap_or_else(default_http_methods);
        let eff_b = mb.unwrap_or_else(default_http_methods);
        let inter: Vec<String> = eff_a.intersection(&eff_b).cloned().collect();
        if inter.is_empty() {
            return Err(param_err(
                cap,
                "methods",
                "intersection of http.fetch methods is empty",
            ));
        }
        out.insert("methods".to_owned(), ParamVal::StrList(inter));
    }

    intersect_upper_int(cap, "max_bytes", 0, params_a, params_b, &mut out)?;
    intersect_upper_int(cap, "max_redirects", 0, params_a, params_b, &mut out)?;
    intersect_upper_int(cap, "timeout_ms", 1, params_a, params_b, &mut out)?;
    Ok(out)
}

fn parse_fs_scope(
    cap: &str,
    params: &BTreeMap<String, ParamVal>,
) -> Result<Option<StorageScopeKind>, SessionSynthError> {
    let Some(val) = params.get("scope") else {
        return Ok(None);
    };
    let ParamVal::Str(raw) = val else {
        return Err(param_err(cap, "scope", "expected string storage scope"));
    };
    StorageScopeKind::from_wire_name(raw)
        .map(Some)
        .ok_or_else(|| param_err(cap, "scope", format!("invalid storage scope `{raw}`")))
}

fn parse_fs_mode(
    cap: &str,
    params: &BTreeMap<String, ParamVal>,
) -> Result<Option<StorageAccessMode>, SessionSynthError> {
    let Some(val) = params.get("mode") else {
        return Ok(None);
    };
    let ParamVal::Str(raw) = val else {
        return Err(param_err(cap, "mode", "expected string storage mode"));
    };
    StorageAccessMode::from_wire_name(raw)
        .map(Some)
        .ok_or_else(|| param_err(cap, "mode", format!("invalid storage mode `{raw}`")))
}

fn intersect_fs(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
    storage_scope_override: Option<&StorageScopePolicy>,
) -> Result<BTreeMap<String, ParamVal>, SessionSynthError> {
    ensure_known_keys(
        cap,
        params_a,
        params_b,
        &["scope", "mode", "max_bytes", "max_files"],
    )?;
    let mut out = BTreeMap::new();

    let mut scope = match (
        parse_fs_scope(cap, params_a)?,
        parse_fs_scope(cap, params_b)?,
    ) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(_), None) | (None, Some(_)) => Some(StorageScopeKind::PerWorldUser),
        (None, None) => None,
    };
    let mut mode = match (parse_fs_mode(cap, params_a)?, parse_fs_mode(cap, params_b)?) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(_), None) | (None, Some(_)) => Some(StorageAccessMode::Ro),
        (None, None) => None,
    };

    if let Some(ov) = storage_scope_override {
        scope = Some(scope.map_or(ov.scope, |s| s.min(ov.scope)));
        mode = Some(mode.map_or(ov.mode, |m| m.min(ov.mode)));
    }
    if cap == "fs.sandbox.read" {
        mode = mode.map(|_| StorageAccessMode::Ro);
    }
    if let Some(s) = scope {
        out.insert("scope".to_owned(), ParamVal::Str(s.wire_name().to_owned()));
    }
    if let Some(m) = mode {
        out.insert("mode".to_owned(), ParamVal::Str(m.wire_name().to_owned()));
    }

    intersect_upper_int(cap, "max_bytes", 0, params_a, params_b, &mut out)?;
    intersect_upper_int(cap, "max_files", 0, params_a, params_b, &mut out)?;

    if let Some(ov) = storage_scope_override {
        if let Some(ov_bytes) = ov.max_bytes {
            let ov_i64 = i64::try_from(ov_bytes)
                .map_err(|err| param_err(cap, "max_bytes", format!("overflow: {err}")))?;
            let final_bytes = match out.get("max_bytes") {
                Some(ParamVal::Int(cur)) => (*cur).min(ov_i64),
                _ => ov_i64,
            };
            out.insert("max_bytes".to_owned(), ParamVal::Int(final_bytes));
        }
        if let Some(ov_files) = ov.max_files {
            let ov_i64 = i64::try_from(ov_files)
                .map_err(|err| param_err(cap, "max_files", format!("overflow: {err}")))?;
            let final_files = match out.get("max_files") {
                Some(ParamVal::Int(cur)) => (*cur).min(ov_i64),
                _ => ov_i64,
            };
            out.insert("max_files".to_owned(), ParamVal::Int(final_files));
        }
    }

    Ok(out)
}

fn intersect_kv_or_blob(
    cap: &str,
    params_a: &BTreeMap<String, ParamVal>,
    params_b: &BTreeMap<String, ParamVal>,
) -> Result<BTreeMap<String, ParamVal>, SessionSynthError> {
    ensure_known_keys(
        cap,
        params_a,
        params_b,
        &["max_bytes", "max_keys", "max_item_bytes"],
    )?;
    let mut out = BTreeMap::new();
    intersect_upper_int(cap, "max_bytes", 0, params_a, params_b, &mut out)?;
    intersect_upper_int(cap, "max_keys", 0, params_a, params_b, &mut out)?;
    intersect_upper_int(cap, "max_item_bytes", 0, params_a, params_b, &mut out)?;
    Ok(out)
}

fn compute_compound_and_storage_disclosures(
    granted: &BTreeMap<String, NarrowedCapGrant>,
    effective_scope: Option<&StorageScopePolicy>,
) -> (Vec<String>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut disclosures = Vec::new();
    let has_http = granted.contains_key("http.fetch");
    let mut has_per_user_fs = false;

    for fs_cap in ["fs.sandbox.read", "fs.sandbox.write", "fs.scoped"] {
        if let Some(grant) = granted.get(fs_cap) {
            let scope_kind = grant
                .params
                .get("scope")
                .and_then(|v| match v {
                    ParamVal::Str(s) => StorageScopeKind::from_wire_name(s),
                    _ => None,
                })
                .or_else(|| effective_scope.map(|s| s.scope))
                .unwrap_or(StorageScopeKind::PerWorldUser);
            let mode_kind = if fs_cap == "fs.sandbox.read" {
                StorageAccessMode::Ro
            } else {
                grant
                    .params
                    .get("mode")
                    .and_then(|v| match v {
                        ParamVal::Str(s) => StorageAccessMode::from_wire_name(s),
                        _ => None,
                    })
                    .or_else(|| effective_scope.map(|s| s.mode))
                    .unwrap_or(StorageAccessMode::Rw)
            };
            if scope_kind == StorageScopeKind::PerUser {
                has_per_user_fs = true;
            }
            disclosures.push(format!(
                "{fs_cap}: scope={}, mode={}",
                scope_kind.wire_name(),
                mode_kind.wire_name()
            ));
        }
    }
    if disclosures.is_empty()
        && let Some(policy) = effective_scope
    {
        disclosures.push(policy.disclosure.clone());
    }
    if has_http && has_per_user_fs {
        warnings.push(COMPOUND_EXFIL_USER_FS_PLUS_HTTP.to_owned());
    }
    (warnings, disclosures)
}

fn compute_server_bundle_hash(
    world_id: &str,
    release_digest: &str,
    manifest_digest: &[u8; 32],
    granted: &BTreeMap<String, NarrowedCapGrant>,
    storage_scope: Option<&StorageScopePolicy>,
) -> Result<[u8; 32], SessionSynthError> {
    let grants_cbor = CborValue::Map(
        granted
            .iter()
            .map(|(cap, grant)| {
                (
                    CborValue::Text(cap.clone()),
                    params_map_to_cbor(&grant.params),
                )
            })
            .collect(),
    );
    let scope_cbor = match storage_scope {
        Some(policy) => CborValue::Text(format!(
            "{}:{}",
            policy.scope.wire_name(),
            policy.mode.wire_name()
        )),
        None => CborValue::Null,
    };
    let doc = CborValue::Map(vec![
        (
            CborValue::Text("world_id".to_owned()),
            CborValue::Text(world_id.to_owned()),
        ),
        (
            CborValue::Text("release_digest".to_owned()),
            CborValue::Text(release_digest.to_owned()),
        ),
        (
            CborValue::Text("manifest_digest".to_owned()),
            CborValue::Bytes(manifest_digest.to_vec()),
        ),
        (CborValue::Text("granted".to_owned()), grants_cbor),
        (CborValue::Text("storage_scope".to_owned()), scope_cbor),
    ]);
    let encoded = encode_canonical(&doc).map_err(|err| {
        SessionSynthError::InvalidManifest(super::PreflightManifestError::Cbor(err.to_string()))
    })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(SESSION_BUNDLE_DIGEST_DOMAIN);
    hasher.update(&encoded);
    Ok(*hasher.finalize().as_bytes())
}

fn build_receipt(
    manifest: &WorldPreflightManifest,
    client_platform: &str,
    verdict: SynthVerdict,
    agreement_hash: Option<&str>,
    server_bundle_hash: Option<&str>,
    granted_purity_level: Option<PurityLevel>,
    degraded_clauses: &[String],
    compound_warnings: &[String],
    storage_disclosures: &[String],
) -> Result<SessionSynthesisReceipt, SessionSynthError> {
    let verdict_str = match verdict {
        SynthVerdict::Start => "start",
        SynthVerdict::StartDegraded => "start_degraded",
        SynthVerdict::RequiresConsent => "requires_consent",
        SynthVerdict::Refused => "refused",
    };
    let cbor = CborValue::Map(vec![
        (
            CborValue::Text("world_id".to_owned()),
            CborValue::Text(manifest.world_id.clone()),
        ),
        (
            CborValue::Text("release_digest".to_owned()),
            CborValue::Text(manifest.release_digest.clone()),
        ),
        (
            CborValue::Text("client_platform".to_owned()),
            CborValue::Text(client_platform.to_owned()),
        ),
        (
            CborValue::Text("manifest_digest".to_owned()),
            CborValue::Text(manifest.manifest_digest.clone()),
        ),
        (
            CborValue::Text("verdict".to_owned()),
            CborValue::Text(verdict_str.to_owned()),
        ),
        (
            CborValue::Text("agreement_hash".to_owned()),
            match agreement_hash {
                Some(h) => CborValue::Text(h.to_owned()),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("server_bundle_hash".to_owned()),
            match server_bundle_hash {
                Some(h) => CborValue::Text(h.to_owned()),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("granted_purity_level".to_owned()),
            match granted_purity_level {
                Some(lvl) => CborValue::Text(lvl.wire_name().to_owned()),
                None => CborValue::Null,
            },
        ),
        (
            CborValue::Text("degraded_clauses".to_owned()),
            CborValue::Array(
                degraded_clauses
                    .iter()
                    .map(|s| CborValue::Text(s.clone()))
                    .collect(),
            ),
        ),
        (
            CborValue::Text("compound_warnings".to_owned()),
            CborValue::Array(
                compound_warnings
                    .iter()
                    .map(|s| CborValue::Text(s.clone()))
                    .collect(),
            ),
        ),
        (
            CborValue::Text("storage_disclosures".to_owned()),
            CborValue::Array(
                storage_disclosures
                    .iter()
                    .map(|s| CborValue::Text(s.clone()))
                    .collect(),
            ),
        ),
    ]);
    let encoded = encode_canonical(&cbor).map_err(|err| {
        SessionSynthError::InvalidManifest(super::PreflightManifestError::Cbor(err.to_string()))
    })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(SESSION_RECEIPT_DIGEST_DOMAIN);
    hasher.update(&encoded);
    let receipt_digest = hex_encode(hasher.finalize().as_bytes());
    Ok(SessionSynthesisReceipt {
        world_id: manifest.world_id.clone(),
        release_digest: manifest.release_digest.clone(),
        client_platform: client_platform.to_owned(),
        manifest_digest: manifest.manifest_digest.clone(),
        verdict,
        agreement_hash: agreement_hash.map(str::to_owned),
        server_bundle_hash: server_bundle_hash.map(str::to_owned),
        granted_purity_level,
        degraded_clauses: degraded_clauses.to_vec(),
        compound_warnings: compound_warnings.to_vec(),
        storage_disclosures: storage_disclosures.to_vec(),
        receipt_digest,
    })
}
