//! The join frame `id world join` and `id world logs` send, bound to both
//! the world's verified release (#19253, #20452) and its live synthesized
//! pre-flight capability agreement (`IDEA-0536`, `IDEA-0579`).
//!
//! Over iroh, `bound_module` asks the host which module it runs (`info`) and
//! checks that module's signed release with [`verify_active_release`], then
//! issues a read-only query-phase `preflight_query` on the same open stream,
//! verifies the returned [`WorldPreflightManifest`] digest, synthesizes the
//! exact minimal granted capability set against
//! [`cli_terminal_platform_declaration`], prints the deterministic Track D
//! §2.5 Parity Card to `stderr`, refuses fail-closed with actionable
//! bounded shortfall hints on any shortfall or widening consent gate,
//! and echoes `expected_agreement_digest` and `preflight_surface` on `join`.
//! `--module-hash` preserves explicit manual release binding.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use anyhow::{Context, Result, bail};
use id_caps::cap_agreement::{SessionCapabilityAgreement, SilentNarrowingPolicy};
use id_caps::preflight_text::render_refusal;
use id_caps::session_synth::{
    ApprovalDecisionWire, BuiltinSurface, SessionSynthOutcome, SessionSynthRequest, SynthVerdict,
    WorldPreflightManifest, cli_terminal_platform_declaration, ct_eq_32, default_surface_identity,
    hex_decode_32, synthesize_session_caps,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_worlds::release_preflight::verify_active_release;
use id_worlds::world_net::WorldClient;
use serde_json::{Value, json};

/// Canonical built-in surface name reported by CLI joins.
pub(crate) const CLI_PREFLIGHT_SURFACE: &str = "cli_terminal";

/// The module and pre-flight agreement a join is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct JoinModule {
    pub(super) module_hash: Option<String>,
    pub(super) release_identity: Option<String>,
    pub(super) publisher: Option<String>,
    pub(super) expected_agreement_digest: Option<String>,
    pub(super) preflight_surface: Option<String>,
}

/// A module identity pinned by a signed world invitation.
pub(super) const fn invited_module(
    module_hash: String,
    release_identity: String,
    publisher: String,
) -> JoinModule {
    JoinModule {
        module_hash: Some(module_hash),
        release_identity: Some(release_identity),
        publisher: Some(publisher),
        expected_agreement_digest: None,
        preflight_surface: None,
    }
}

pub(super) fn is_invitation_join_refusal(body: &[u8]) -> bool {
    let Ok(frame) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    frame["type"] == "error" && frame["message"] == "join denied"
}

pub(super) fn invitation_matches_release(
    invitation: &super::invitation::WorldInvitation,
    release: &JoinModule,
) -> bool {
    release.module_hash.as_deref() == Some(invitation.module_hash.as_str())
        && release.release_identity.as_deref() == Some(invitation.release_identity.as_str())
        && release.publisher.as_deref() == Some(invitation.publisher.as_str())
}

pub(super) fn check_invitation_world(
    invitation: &super::invitation::WorldInvitation,
    requested_world: Option<&str>,
) -> Result<()> {
    if let Some(requested_world) = requested_world {
        anyhow::ensure!(
            requested_world == invitation.world,
            "invitation names world {}; --world requested {requested_world}",
            invitation.world
        );
    }
    Ok(())
}

/// The `join` frame: `capability`, `after`, optional verified module identity,
/// and optional pre-flight agreement confirmation digest.
pub(super) fn join_frame(
    capability: &str,
    after: Option<u64>,
    module: Option<&JoinModule>,
) -> Value {
    let mut join = json!({
        "type": "join",
        "capability": capability,
        "after": after,
    });
    if let Some(module) = module {
        if let Some(module_hash) = &module.module_hash {
            join["expected_module_hash"] = json!(module_hash);
        }
        if let Some(release_identity) = &module.release_identity {
            join["expected_release_identity"] = json!(release_identity);
        }
        if let Some(agreement_digest) = &module.expected_agreement_digest {
            join["expected_agreement_digest"] = json!(agreement_digest);
        }
        if let Some(surface) = &module.preflight_surface {
            join["preflight_surface"] = json!(surface);
        }
    }
    join
}

/// Build a read-only query-phase `preflight_query` client frame (`IDEA-0579`).
#[must_use]
pub(crate) fn preflight_query_frame(capability: &str, surface: &str) -> Value {
    json!({
        "type": "preflight_query",
        "capability": capability,
        "surface": surface,
    })
}

/// The module given on the command line, if any.
pub(super) fn given_module(
    module_hash: Option<String>,
    release_identity: Option<String>,
) -> Option<JoinModule> {
    let module_hash = module_hash?;
    Some(JoinModule {
        module_hash: Some(module_hash),
        release_identity,
        publisher: None,
        expected_agreement_digest: None,
        preflight_surface: None,
    })
}

/// Build a join module binding from a host `module_info` reply without
/// requiring a signed release bundle. Used by the SSH frame transport to
/// match the interactive SSH gateway's `active_module` binding (#19253),
/// keeping admission's `require_expected_module: true` check intact.
pub(super) fn module_from_info(info: &id_worlds::world_net::WorldModuleInfo) -> Option<JoinModule> {
    let module_hash = info.active_module_hash.clone()?;
    let release_identity = match info.active_module_provenance.as_ref() {
        Some(id_worlds::world::ModuleProvenance::Bundle(bundle)) => bundle
            .release_manifest
            .as_deref()
            .map(id_worlds::program_bundle::release_manifest_identity),
        _ => None,
    };
    Some(JoinModule {
        module_hash: Some(module_hash),
        release_identity,
        publisher: None,
        expected_agreement_digest: None,
        preflight_surface: None,
    })
}

/// The module and pre-flight capability agreement a join on `client` is bound
/// to: the module `given` on the command line, or else the world's verified
/// release plus live pre-flight synthesis against `cli_terminal`.
///
/// # Errors
///
/// Fails closed if the release verification fails, if the host's pre-flight
/// manifest digest is invalid, if the CLI surface cannot satisfy the world's
/// capability requirements (reporting actionable shortfall remediation hints),
/// or if a widening consent gate triggers.
pub(super) async fn bound_module(
    client: &mut WorldClient,
    capability: &str,
    given: Option<JoinModule>,
) -> Result<Option<JoinModule>> {
    match given {
        Some(module) => Ok(Some(module)),
        None => verified_and_preflight_module(client, capability).await,
    }
}

/// Evaluate a verified [`WorldPreflightManifest`] against the CLI terminal
/// surface declaration (`IDEA-0536`), enforcing silent-narrowing auto-approval
/// vs widening consent gating (`IDEA-0651`) and failing closed with actionable
/// bounded shortfall hints on refusal.
pub(crate) fn evaluate_cli_preflight_manifest(
    manifest: &WorldPreflightManifest,
    previous_agreement: Option<&SessionCapabilityAgreement>,
    user_denied: &BTreeSet<String>,
) -> Result<SessionSynthOutcome> {
    manifest
        .validate(&PROVIDER_REGISTRY)
        .context("world preflight manifest failed integrity validation")?;
    let client_decl = cli_terminal_platform_declaration(
        default_surface_identity(BuiltinSurface::CliTerminal),
        1,
        0,
    );
    let outcome = synthesize_session_caps(&SessionSynthRequest {
        manifest,
        client_platform: &client_decl,
        operator_ceiling: None,
        client_param_ceilings: None,
        user_denied,
        scanned: None,
        storage_scope_override: None,
        agreed_at_seq: 0,
        previous_agreement,
        approval_policy: Some(SilentNarrowingPolicy::default()),
        workspace_purity: None,
        previous_parity_snapshot: None,
        registry: &PROVIDER_REGISTRY,
    })
    .context("session capability synthesis failed")?;

    match outcome.verdict {
        SynthVerdict::Start | SynthVerdict::StartDegraded => Ok(outcome),
        SynthVerdict::RequiresConsent => {
            let mut msg = format!(
                "preflight requires explicit consent before joining world `{}` on `{CLI_PREFLIGHT_SURFACE}`",
                manifest.world_id
            );
            if let Some(ApprovalDecisionWire::RequireExplicitConsent { triggers, .. }) =
                &outcome.approval_decision
            {
                let _ = write!(
                    msg,
                    " ({} consent trigger(s): {triggers:?})",
                    triggers.len()
                );
            }
            bail!("{msg}");
        }
        SynthVerdict::Refused => {
            let mut msg = format!(
                "preflight refused joining world `{}` on `{CLI_PREFLIGHT_SURFACE}`",
                manifest.world_id
            );
            if let Some(refusal) = &outcome.refusal {
                msg.push('\n');
                msg.push_str(render_refusal(refusal).trim_end());
            }
            bail!("{msg}");
        }
    }
}

/// Parse, verify, and synthesize a wire `preflight_manifest` server frame for
/// the CLI surface, enforcing exact client/server `agreement_digest` symmetry
/// when the server supplied one.
pub(crate) fn negotiate_cli_preflight_frame(
    reply: &Value,
    previous_agreement: Option<&SessionCapabilityAgreement>,
    user_denied: &BTreeSet<String>,
) -> Result<SessionSynthOutcome> {
    let frame_type = reply
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if frame_type == "error" {
        let message = reply
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("preflight query refused by host");
        bail!("host refused preflight_query: {message}");
    }
    if frame_type != "preflight_manifest" {
        bail!("expected `preflight_manifest` reply, received `{frame_type}`");
    }

    let manifest_val = reply
        .get("manifest")
        .context("preflight_manifest frame missing `manifest` object")?;
    let manifest_raw =
        serde_json::to_string(manifest_val).context("encode preflight manifest JSON")?;
    let manifest = WorldPreflightManifest::from_canonical_json(&manifest_raw, &PROVIDER_REGISTRY)
        .context("verify wire preflight manifest")?;

    let claimed_digest = reply
        .get("manifest_digest")
        .and_then(Value::as_str)
        .context("preflight_manifest frame missing `manifest_digest`")?;
    let claimed_bytes =
        hex_decode_32(claimed_digest, "manifest_digest").context("invalid manifest_digest hex")?;
    let verified_bytes = manifest
        .manifest_digest_bytes()
        .context("invalid verified manifest digest")?;
    if !ct_eq_32(&claimed_bytes, &verified_bytes) {
        bail!(
            "preflight_manifest digest mismatch: frame claimed {claimed_digest}, manifest hashed to {}",
            manifest.manifest_digest_hex()
        );
    }

    let outcome = evaluate_cli_preflight_manifest(&manifest, previous_agreement, user_denied)?;

    if let Some(server_agreement_hex) = reply.get("agreement_digest").and_then(Value::as_str)
        && let Some(local_agreement) = &outcome.agreement
    {
        let server_bytes = hex_decode_32(server_agreement_hex, "agreement_digest")
            .context("invalid server agreement_digest hex")?;
        if !ct_eq_32(&server_bytes, &local_agreement.agreement_hash) {
            bail!(
                "preflight symmetry violation: server agreement {} != local CLI agreement {}",
                server_agreement_hex,
                local_agreement.agreement_hash_hex()
            );
        }
    }

    Ok(outcome)
}

async fn verified_and_preflight_module(
    client: &mut WorldClient,
    capability: &str,
) -> Result<Option<JoinModule>> {
    let release_bound = verified_module(client, capability).await?;

    let query = preflight_query_frame(capability, CLI_PREFLIGHT_SURFACE);
    client
        .send_json(&query)
        .await
        .context("send preflight_query frame to world host")?;
    let reply = client
        .recv_json()
        .await
        .context("receive preflight_manifest frame from world host")?
        .context("world host closed stream during preflight_query")?;

    let outcome = negotiate_cli_preflight_frame(&reply, None, &BTreeSet::new())?;
    eprint!("{}", outcome.parity_card);

    let agreement_digest = outcome
        .agreement
        .as_ref()
        .map(SessionCapabilityAgreement::agreement_hash_hex);

    let mut bound = release_bound.unwrap_or(JoinModule {
        module_hash: None,
        release_identity: None,
        publisher: None,
        expected_agreement_digest: None,
        preflight_surface: None,
    });
    bound.expected_agreement_digest = agreement_digest;
    bound.preflight_surface = Some(CLI_PREFLIGHT_SURFACE.to_owned());
    Ok(Some(bound))
}

/// Ask the host which module the world runs and verify its signed
/// release: `None` for a world with no active module.
///
/// # Errors
///
/// The query fails, or the active module has no verifiable signed
/// release; the message names `--module-hash` as the way to trust one.
pub(super) async fn verified_module(
    client: &mut WorldClient,
    capability: &str,
) -> Result<Option<JoinModule>> {
    let info = client
        .info_details(capability)
        .await
        .context("ask the host which module the world runs")?;
    let Some(module_hash) = info.active_module_hash else {
        return Ok(None);
    };
    let release = verify_active_release(&module_hash, info.active_module_provenance.as_ref())
        .with_context(|| {
            format!(
                "cannot verify the world's module {module_hash}; pass --module-hash to join a module you trust"
            )
        })?;
    Ok(Some(JoinModule {
        module_hash: Some(release.module_hash),
        release_identity: Some(release.release_identity),
        publisher: Some(release.publisher),
        expected_agreement_digest: None,
        preflight_surface: None,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
    use id_caps::session_synth::WorldPreflightManifest;
    use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
    use serde_json::json;

    use super::{
        CLI_PREFLIGHT_SURFACE, JoinModule, evaluate_cli_preflight_manifest, given_module,
        join_frame, module_from_info, negotiate_cli_preflight_frame, preflight_query_frame,
    };

    #[test]
    fn an_unbound_join_names_no_module() {
        assert_eq!(
            join_frame("cap", Some(3), None),
            json!({"type": "join", "capability": "cap", "after": 3})
        );
    }

    #[test]
    fn a_bound_join_names_the_module_and_its_release() {
        let module = JoinModule {
            module_hash: Some("m1".to_owned()),
            release_identity: Some("r1".to_owned()),
            publisher: Some("p1".to_owned()),
            expected_agreement_digest: None,
            preflight_surface: None,
        };
        let join = join_frame("cap", None, Some(&module));
        assert_eq!(join["expected_module_hash"], json!("m1"));
        assert_eq!(join["expected_release_identity"], json!("r1"));
        assert!(join.get("expected_agreement_digest").is_none());
        assert!(join.get("preflight_surface").is_none());
        assert!(join["after"].is_null());

        let bare = given_module(Some("m2".to_owned()), None).unwrap();
        let join = join_frame("cap", None, Some(&bare));
        assert_eq!(join["expected_module_hash"], json!("m2"));
        assert!(join.get("expected_release_identity").is_none());
        assert_eq!(given_module(None, Some("r".to_owned())), None);
    }

    #[test]
    fn module_from_info_binds_active_hash_and_release_identity() {
        let empty = id_worlds::world_net::WorldModuleInfo {
            world_id: "w".to_owned(),
            active_module_hash: None,
            active_module_provenance: None,
            current_sequence: 0,
        };
        assert_eq!(module_from_info(&empty), None);

        let bare = id_worlds::world_net::WorldModuleInfo {
            world_id: "w".to_owned(),
            active_module_hash: Some("m1".to_owned()),
            active_module_provenance: None,
            current_sequence: 1,
        };
        let bound = module_from_info(&bare).unwrap();
        assert_eq!(bound.module_hash.as_deref(), Some("m1"));
        assert_eq!(bound.release_identity, None);
        assert_eq!(bound.publisher, None);
        assert_eq!(
            join_frame("cap", None, Some(&bound)),
            json!({
                "type": "join",
                "capability": "cap",
                "after": null,
                "expected_module_hash": "m1",
            })
        );

        let manifest = r#"{"author":"aa","name":"demo","version":1}"#;
        let expected_release_identity =
            id_worlds::program_bundle::release_manifest_identity(manifest);
        let bundled = id_worlds::world_net::WorldModuleInfo {
            world_id: "w".to_owned(),
            active_module_hash: Some("m2".to_owned()),
            active_module_provenance: Some(id_worlds::world::ModuleProvenance::Bundle(
                id_worlds::world::BundleProvenance {
                    schema_version: 1,
                    program: id_worlds::program_bundle::ProgramIdentity {
                        author: "aa".to_owned(),
                        name: "demo".to_owned(),
                        version: 1,
                        content_hash: "m2".to_owned(),
                    },
                    abi: id_worlds::program_bundle::AbiDescriptor::plaza_v1(),
                    lineage: Vec::new(),
                    licence: None,
                    bundle_signature: "00".to_owned(),
                    release_manifest: Some(manifest.to_owned()),
                    release_proof_signature: None,
                    module_signature: None,
                    publisher_trust: None,
                    capability_audit: None,
                    policy: id_worlds::world::InstallPolicy::Pinned,
                },
            )),
            current_sequence: 2,
        };
        let bound_bundle = module_from_info(&bundled).unwrap();
        assert_eq!(bound_bundle.module_hash.as_deref(), Some("m2"));
        assert_eq!(
            bound_bundle.release_identity.as_deref(),
            Some(expected_release_identity.as_str())
        );
        assert_eq!(bound_bundle.publisher, None);
        assert_eq!(
            join_frame("cap", None, Some(&bound_bundle)),
            json!({
                "type": "join",
                "capability": "cap",
                "after": null,
                "expected_module_hash": "m2",
                "expected_release_identity": expected_release_identity,
            })
        );
    }

    #[test]
    fn join_frame_emits_expected_agreement_digest_and_surface_when_present() {
        let digest = "ab".repeat(32);
        let module = JoinModule {
            module_hash: None,
            release_identity: None,
            publisher: None,
            expected_agreement_digest: Some(digest.clone()),
            preflight_surface: Some(CLI_PREFLIGHT_SURFACE.to_owned()),
        };
        let join = join_frame("cap", Some(5), Some(&module));
        assert!(join.get("expected_module_hash").is_none());
        assert_eq!(join["expected_agreement_digest"], json!(digest));
        assert_eq!(join["preflight_surface"], json!(CLI_PREFLIGHT_SURFACE));
        assert_eq!(
            preflight_query_frame("cap", CLI_PREFLIGHT_SURFACE),
            json!({
                "type": "preflight_query",
                "capability": "cap",
                "surface": "cli_terminal",
            })
        );
    }

    #[test]
    fn m_s10_cli_preflight_refuses_unsatisfied_requirements_with_remediation_and_gates_widening() {
        // 1. World requires `clipboard.read`, which `cli_terminal` does NOT offer -> MUST refuse!
        let doc_unoffered = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("clipboard.read"),
            optional: vec![],
        };
        let ceiling_clip = CapOfferSet::from_names(["clipboard.read"]);
        let manifest_refuse = WorldPreflightManifest::build(
            "clip-world",
            "rel-1",
            PurityLevel::UnscopedImpure,
            vec!["roc-web-wasm".to_owned()],
            &doc_unoffered,
            &ceiling_clip,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        let err =
            evaluate_cli_preflight_manifest(&manifest_refuse, None, &BTreeSet::new()).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("preflight refused"), "{msg}");
        assert!(msg.contains(r#"Capability "clipboard.read""#), "{msg}");
        assert!(msg.contains("not offered by client platform"), "{msg}");
        assert!(
            msg.contains("Choose a client platform that offers it."),
            "{msg}"
        );

        // 2. Satisfied baseline (`Ui`) -> Start; widening to (`Ui`, `chat.say`) -> RequiresConsent;
        //    narrowing back (`Ui` from `Ui + chat.say`) -> auto-approved silently!
        let doc_narrow = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("Ui"),
            optional: vec![],
        };
        let doc_wide = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![CapExpr::atom("Ui"), CapExpr::atom("chat.say")]),
            optional: vec![],
        };
        let ceiling = CapOfferSet::from_names(["Ui", "chat.say"]);
        let m_narrow = WorldPreflightManifest::build(
            "arena",
            "rel-1",
            PurityLevel::L4GraphContained,
            vec!["roc-world".to_owned()],
            &doc_narrow,
            &ceiling,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        let m_wide = WorldPreflightManifest::build(
            "arena",
            "rel-2",
            PurityLevel::L4GraphContained,
            vec!["roc-world".to_owned()],
            &doc_wide,
            &ceiling,
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .unwrap();

        let narrow_out =
            evaluate_cli_preflight_manifest(&m_narrow, None, &BTreeSet::new()).unwrap();
        let narrow_ag = narrow_out.agreement.unwrap();

        // Widening requires explicit consent
        let widen_err =
            evaluate_cli_preflight_manifest(&m_wide, Some(&narrow_ag), &BTreeSet::new())
                .unwrap_err();
        assert!(format!("{widen_err:#}").contains("explicit consent"));

        // Narrowing auto-approves silently
        let wide_out = evaluate_cli_preflight_manifest(&m_wide, None, &BTreeSet::new()).unwrap();
        let wide_ag = wide_out.agreement.unwrap();
        let re_narrow =
            evaluate_cli_preflight_manifest(&m_narrow, Some(&wide_ag), &BTreeSet::new()).unwrap();
        assert!(re_narrow.agreement.is_some());

        // Wire frame digest tamper fails closed
        let manifest_json: serde_json::Value =
            serde_json::from_str(&m_narrow.to_canonical_json().unwrap()).unwrap();
        let tampered_frame = json!({
            "type": "preflight_manifest",
            "manifest": manifest_json,
            "manifest_digest": "00".repeat(32),
            "etag": format!("\"{}\"", "00".repeat(32)),
        });
        assert!(negotiate_cli_preflight_frame(&tampered_frame, None, &BTreeSet::new()).is_err());
    }

    #[test]
    fn negotiate_cli_preflight_frame_rejects_error_reply_unexpected_frame_and_symmetry_mismatch() {
        let denied = BTreeSet::new();

        // 1. Host error reply fails closed with message
        let err_reply = json!({ "type": "error", "message": "join denied" });
        let err_msg = format!(
            "{:#}",
            negotiate_cli_preflight_frame(&err_reply, None, &denied).unwrap_err()
        );
        assert!(
            err_msg.contains("host refused preflight_query: join denied"),
            "{err_msg}"
        );

        // 2. Unexpected frame type fails closed
        let unexpected = json!({ "type": "snapshot" });
        let unexp_msg = format!(
            "{:#}",
            negotiate_cli_preflight_frame(&unexpected, None, &denied).unwrap_err()
        );
        assert!(
            unexp_msg.contains("expected `preflight_manifest` reply"),
            "{unexp_msg}"
        );

        // 3. Valid preflight_manifest with matching agreement_digest passes; mismatched digest fails
        let manifest = WorldPreflightManifest::build(
            "arena",
            "rel-1",
            PurityLevel::L1Pure,
            vec!["roc-world".to_owned()],
            &CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("Ui"),
                optional: vec![],
            },
            &CapOfferSet::from_names(["Ui"]),
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        let expected_out = evaluate_cli_preflight_manifest(&manifest, None, &denied).unwrap();
        let expected_ag = expected_out
            .agreement
            .as_ref()
            .unwrap()
            .agreement_hash_hex();
        let manifest_json: serde_json::Value =
            serde_json::from_str(&manifest.to_canonical_json().unwrap()).unwrap();

        let valid_frame = json!({
            "type": "preflight_manifest",
            "manifest": manifest_json,
            "manifest_digest": manifest.manifest_digest_hex(),
            "etag": manifest.etag(),
            "agreement_digest": expected_ag,
        });
        let ok_out = negotiate_cli_preflight_frame(&valid_frame, None, &denied).unwrap();
        assert_eq!(
            ok_out.agreement.as_ref().unwrap().agreement_hash_hex(),
            expected_ag
        );

        let mismatch_frame = json!({
            "type": "preflight_manifest",
            "manifest": manifest_json,
            "manifest_digest": manifest.manifest_digest_hex(),
            "etag": manifest.etag(),
            "agreement_digest": "ee".repeat(32),
        });
        let sym_msg = format!(
            "{:#}",
            negotiate_cli_preflight_frame(&mismatch_frame, None, &denied).unwrap_err()
        );
        assert!(
            sym_msg.contains("preflight symmetry violation"),
            "{sym_msg}"
        );
    }
}
