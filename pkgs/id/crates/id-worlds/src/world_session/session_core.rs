//! Session core loop (split from the parent module, #8594): the
//! joined-session driver and the one-shot query path. Frame handlers,
//! session glue for the satellite surfaces (records, documents,
//! modules), and the view machinery stay in the parent and sibling
//! modules; everything here resolves them through `super::` exactly
//! as it did inline. No behavior or public-path change.

use super::*;

/// Serve one session against its resolved world, starting from its first frame.
pub(crate) async fn run_world_session<I: SessionIo>(
    hub: &WorldHub,
    service: &WorldService,
    io: &mut I,
    frame: ClientFrame,
    world_name: &str,
    documents_store: Option<Store>,
    caller_account: Option<String>,
) {
    match frame {
        ClientFrame::Join {
            capability,
            expected_module_hash,
            expected_release_identity,
            expected_agreement_digest,
            preflight_surface,
            after,
            screen_patches,
            screen_msgpack,
            screen_compress,
            resume_token,
            agent_profile,
            device_input,
        } => {
            if capability.len() > MAX_CAPABILITY_BYTES {
                let _ = send_error(service.frame_meter(), io, "invalid join capability").await;
                return;
            }
            joined(
                hub,
                service,
                io,
                world_name,
                JoinCapability::from_wire(capability),
                expected_module_hash,
                expected_release_identity,
                types::JoinPreflight {
                    expected_agreement_digest,
                    preflight_surface,
                },
                after,
                screen_patches,
                screen_msgpack,
                screen_compress,
                resume_token,
                agent_profile,
                device_input,
                documents_store,
                caller_account,
            )
            .await;
        }
        ClientFrame::BlobPut { .. } | ClientFrame::FormResult { .. } => {
            let _ = send_error(
                service.frame_meter(),
                io,
                "this frame needs a joined session",
            )
            .await;
        }
        ClientFrame::Invite {
            admin_token,
            display_name,
            expires_in_secs,
            uses,
            role,
        } => match role.as_deref().map(WorldScopes::from_role) {
            Some(None) => {
                let _ = send_error(service.frame_meter(),
                    io,
                    "unknown invite role; use spectator, observer, player, guest, delegator, builder, or moderator",
                )
                .await;
                audit_admin_frame(world_name, "Invite", "refused", serde_json::json!({}));
            }
            role_scopes => match service
                .invite_scoped(
                    Some(&admin_token),
                    display_name,
                    expires_in_secs,
                    uses,
                    role_scopes.flatten().unwrap_or(WorldScopes::GUEST),
                )
                .await
            {
                Ok(invite) => {
                    let _ =
                        send_json(service.frame_meter(), io, &ServerFrame::Invite(&invite)).await;
                    audit_admin_frame(world_name, "Invite", "accepted", serde_json::json!({}));
                }
                Err(InviteError::InvalidBounds(message)) => {
                    let _ = send_error(service.frame_meter(), io, message).await;
                    audit_admin_frame(world_name, "Invite", "refused", serde_json::json!({}));
                }
                Err(InviteError::Disabled) => {
                    let _ = send_error(service.frame_meter(), io, "invites are not enabled").await;
                    audit_admin_frame(world_name, "Invite", "refused", serde_json::json!({}));
                }
                Err(InviteError::Unauthorized) => {
                    let _ = send_error(service.frame_meter(), io, "invite denied").await;
                    audit_admin_frame(world_name, "Invite", "refused", serde_json::json!({}));
                }
                Err(InviteError::Unavailable) => {
                    let _ = send_error(
                        service.frame_meter(),
                        io,
                        "world cannot issue another invite",
                    )
                    .await;
                    audit_admin_frame(world_name, "Invite", "refused", serde_json::json!({}));
                }
            },
        },
        // Query frames keep the session open for further queries: a client
        // can page through records, and may still join later on.
        ClientFrame::Info { .. }
        | ClientFrame::PreflightQuery { .. }
        | ClientFrame::Metrics { .. }
        | ClientFrame::Records { .. }
        | ClientFrame::SelectedRecords { .. }
        | ClientFrame::RecordsTicket { .. }
        | ClientFrame::Documents { .. }
        | ClientFrame::Document { .. }
        | ClientFrame::DownloadModule { .. } => {
            query_session(
                hub,
                service,
                io,
                frame,
                world_name,
                documents_store,
                caller_account,
            )
            .await;
        }
        ClientFrame::InstallBegin {
            admin_token,
            total_bytes,
            module_hash,
            signature,
            seed,
        } => {
            // The pre-join path is admin-only (design #835 phase 3):
            // joined builder sessions are already past this point, so
            // an omitted token here names no authority at all.
            let Some(admin_token) = admin_token else {
                let _ = send_error(service.frame_meter(), io, "module install denied").await;
                return;
            };
            if service.source_only() {
                if service.authorize_admin(Some(&admin_token)).is_err() {
                    audit_admin_frame(world_name, "InstallBegin", "refused", serde_json::json!({}));
                    let _ = send_error(service.frame_meter(), io, "module install denied").await;
                    return;
                }
                audit_admin_frame(
                    world_name,
                    "InstallBegin",
                    "refused",
                    serde_json::json!({"reason": "source_only"}),
                );
                let _ = send_error(
                    service.frame_meter(),
                    io,
                    "raw module uploads are disabled by source-only policy",
                )
                .await;
                return;
            }
            let install_result = install_module_session(
                service,
                io,
                &admin_token,
                total_bytes,
                module_hash.as_deref(),
                signature.as_ref(),
                seed,
            )
            .await;
            audit_admin_frame(
                world_name,
                "InstallBegin",
                if install_result.is_ok() {
                    "accepted"
                } else {
                    "refused"
                },
                serde_json::json!({"total_bytes": total_bytes}),
            );
            if let Err(message) = install_result {
                let _ = send_error(service.frame_meter(), io, message).await;
            }
        }
        ClientFrame::Caps { capability } => {
            let token = JoinCapability::from_wire(capability);
            if service.world().participant_id(token).await.is_err() {
                let _ = send_error(service.frame_meter(), io, "join denied").await;
            } else {
                io.mark_authorized();
                match service.world().caps_report().await {
                    Ok(report) => {
                        let _ = send_json(service.frame_meter(), io, &ServerFrame::Caps { report })
                            .await;
                    }
                    Err(_) => {
                        let _ =
                            send_error(service.frame_meter(), io, "capability report unavailable")
                                .await;
                    }
                }
            }
        }
        ClientFrame::UpdateCaps {
            admin_token,
            grant,
            revoke,
        } => match service.authorize_admin(Some(&admin_token)) {
            Ok(()) => match service.world().update_caps(grant, revoke).await {
                Ok(report) => {
                    let _ =
                        send_json(service.frame_meter(), io, &ServerFrame::Caps { report }).await;
                }
                Err(error) => {
                    let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            },
            Err(_) => {
                let _ = send_error(service.frame_meter(), io, "admin denied").await;
            }
        },
        ClientFrame::SetCapsCeiling {
            admin_token,
            ceiling,
        } => match service.set_caps_ceiling(Some(&admin_token), ceiling).await {
            Ok(report) => {
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::CapsCeiling {
                        report,
                        message: CAPS_CEILING_NOTICE,
                    },
                )
                .await;
            }
            Err(error) => {
                let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
            }
        },
        ClientFrame::SetExecutionProfile {
            admin_token,
            profile,
        } => match service
            .set_execution_profile(Some(&admin_token), profile)
            .await
        {
            Ok(update) => {
                let _ = send_json(service.frame_meter(),
                    io,
                    &ServerFrame::ExecutionProfile {
                        update,
                        message: "profile saved; it applies on the next program install or process restart, not to the running instance",
                    },
                )
                .await;
                audit_admin_frame(
                    world_name,
                    "SetExecutionProfile",
                    "accepted",
                    serde_json::json!({}),
                );
            }
            Err(error) => {
                audit_admin_frame(
                    world_name,
                    "SetExecutionProfile",
                    "refused",
                    serde_json::json!({}),
                );
                let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
            }
        },
        ClientFrame::SetPresentationPolicy {
            admin_token,
            policy,
        } => match service
            .set_presentation_policy(Some(&admin_token), policy)
            .await
        {
            Ok(policy) => {
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::PresentationPolicy {
                        policy,
                        message: PRESENTATION_POLICY_SAVED,
                    },
                )
                .await;
                audit_admin_frame(
                    world_name,
                    "SetPresentationPolicy",
                    "accepted",
                    serde_json::json!({}),
                );
            }
            Err(error) => {
                audit_admin_frame(
                    world_name,
                    "SetPresentationPolicy",
                    "refused",
                    serde_json::json!({}),
                );
                let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
            }
        },
        ClientFrame::PresentationPolicyInfo {} => match service.presentation_policy().await {
            Ok(policy) => {
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::PresentationPolicy {
                        policy,
                        message: PRESENTATION_POLICY_CURRENT,
                    },
                )
                .await;
            }
            Err(error) => {
                let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
            }
        },
        ClientFrame::SetSchedule {
            admin_token,
            id,
            at_ms,
        } => match service.set_schedule(Some(&admin_token), id, at_ms).await {
            Ok(schedules) => {
                let _ = send_json(
                    service.frame_meter(),
                    io,
                    &ServerFrame::Schedules { schedules },
                )
                .await;
            }
            Err(error) => {
                let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
            }
        },
        ClientFrame::CancelSchedule { admin_token, id } => {
            match service.cancel_schedule(Some(&admin_token), id).await {
                Ok(schedules) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::Schedules { schedules },
                    )
                    .await;
                }
                Err(error) => {
                    let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                }
            }
        }
        ClientFrame::DownloadModuleAdmin {
            admin_token,
            module_hash,
        } => {
            if let Err(message) =
                download_module_admin_session(service, io, &admin_token, &module_hash).await
            {
                let _ = send_error(service.frame_meter(), io, message).await;
            }
        }
        ClientFrame::DiscoverUpdates {
            admin_token,
            offered,
        } => {
            // Also gate here: direct world sessions must not reveal whether
            // an active bundle exists before checking admin authority.
            if service.authorize_admin(admin_token.as_deref()).is_err() {
                audit_admin_frame(
                    world_name,
                    "DiscoverUpdates",
                    "refused",
                    serde_json::json!({}),
                );
                let _ = send_error(service.frame_meter(), io, "admin denied").await;
                return;
            }
            io.mark_authorized();
            let result = service.discover_updates(&offered).await;
            audit_admin_frame(
                world_name,
                "DiscoverUpdates",
                if result.is_ok() {
                    "accepted"
                } else {
                    "refused"
                },
                serde_json::json!({}),
            );
            match result {
                Ok(discovery) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::UpdatesDiscovered {
                            candidates: discovery.candidates,
                            unverified: discovery
                                .unverified
                                .into_iter()
                                .map(|(index, error)| (index, error.to_string()))
                                .collect(),
                        },
                    )
                    .await;
                }
                Err(error) => {
                    let _ = send_error(service.frame_meter(), io, &error.to_string()).await;
                }
            }
        }
        ClientFrame::ApplyUpdate {
            admin_token,
            bundle_hex,
            seed,
            approved,
        } => {
            // Also gate here: direct world sessions must not reveal whether
            // an active bundle exists before checking admin authority.
            if admin_token
                .as_deref()
                .is_some_and(|token| token.len() > MAX_ADMIN_TOKEN_BYTES)
                || service.authorize_admin(admin_token.as_deref()).is_err()
            {
                audit_admin_frame(world_name, "ApplyUpdate", "refused", serde_json::json!({}));
                let _ = send_error(service.frame_meter(), io, "admin denied").await;
                return;
            }
            io.mark_authorized();
            #[cfg(not(feature = "sandbox-exec"))]
            {
                let _ = (bundle_hex, seed, approved, caller_account);
                audit_admin_frame(
                    world_name,
                    "ApplyUpdate",
                    "refused",
                    serde_json::json!({"reason": "sandbox_disabled"}),
                );
                let _ = send_error_with_code(
                    service.frame_meter(),
                    io,
                    Some("update_install_failed"),
                    "program updates require the sandbox feature",
                )
                .await;
            }
            #[cfg(feature = "sandbox-exec")]
            {
                use crate::program_update::{
                    BundleUpdate, BundleUpdateError, EnvelopeBreach, UpdateRefusal,
                };

                let Some(bundle_bytes) = decode_hex(&bundle_hex).filter(|bytes| !bytes.is_empty())
                else {
                    audit_admin_frame(
                        world_name,
                        "ApplyUpdate",
                        "refused",
                        serde_json::json!({"reason": "invalid_bundle"}),
                    );
                    let _ = send_error_with_code(
                        service.frame_meter(),
                        io,
                        Some("invalid_bundle"),
                        "bundle_hex must be valid hexadecimal",
                    )
                    .await;
                    return;
                };
                let result = service
                    .update_bundle_as(
                        admin_token.as_deref(),
                        &bundle_bytes,
                        seed.unwrap_or(0),
                        approved,
                        caller_account.as_deref(),
                    )
                    .await;
                let outcome = match &result {
                    Ok(BundleUpdate::Applied { .. }) => "accepted",
                    Ok(BundleUpdate::ApprovalRequired(_)) => "approval_required",
                    Err(_) => "refused",
                };
                // Never record admin_token or seed (seed is in redacted_keys).
                audit_admin_frame(
                    world_name,
                    "ApplyUpdate",
                    outcome,
                    serde_json::json!({"approved": approved}),
                );
                match result {
                    Ok(BundleUpdate::Applied {
                        module_hash,
                        sequence,
                        summary,
                    }) => {
                        let _ = send_json(
                            service.frame_meter(),
                            io,
                            &ServerFrame::UpdateApplied {
                                module_hash,
                                sequence,
                                summary,
                            },
                        )
                        .await;
                    }
                    Ok(BundleUpdate::ApprovalRequired(summary)) => {
                        let _ = send_json(
                            service.frame_meter(),
                            io,
                            &ServerFrame::UpdateApprovalRequired { summary },
                        )
                        .await;
                    }
                    Err(error) => {
                        let message = match &error {
                            BundleUpdateError::RolledBack(summary) => {
                                let reasons: Vec<String> = summary
                                    .breaches
                                    .iter()
                                    .map(|breach| match breach {
                                        EnvelopeBreach::MigrationFailed { reason } => {
                                            format!("{}: {reason}", breach.term())
                                        }
                                        other => other.term().to_owned(),
                                    })
                                    .collect();
                                if reasons.is_empty() {
                                    error.to_string()
                                } else {
                                    format!("{error} ({})", reasons.join("; "))
                                }
                            }
                            _ => error.to_string(),
                        };
                        match &error {
                            BundleUpdateError::Install(InstallError::Unauthorized) => {
                                let _ = send_error(service.frame_meter(), io, "admin denied").await;
                            }
                            BundleUpdateError::Refused(UpdateRefusal::WrongLine { .. }) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_wrong_line"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::Refused(UpdateRefusal::NotNewer { .. }) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_not_newer"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::QuotaExceeded(_) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_quota_exceeded"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::RolledBack(_) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_rolled_back"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::NotABundleInstall => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("not_a_bundle_install"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::Bundle(_) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("invalid_bundle"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::Tombstoned(_) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_tombstoned"),
                                    &message,
                                )
                                .await;
                            }
                            BundleUpdateError::Install(_) => {
                                let _ = send_error_with_code(
                                    service.frame_meter(),
                                    io,
                                    Some("update_install_failed"),
                                    &message,
                                )
                                .await;
                            }
                        }
                    }
                }
            }
        }
        ClientFrame::EventHistoryAdmin { admin_token } => {
            let result = event_history_admin_session(service, io, &admin_token).await;
            audit_admin_frame(
                world_name,
                "EventHistoryAdmin",
                if result.is_ok() {
                    "accepted"
                } else {
                    "refused"
                },
                serde_json::json!({}),
            );
            if let Err(message) = result {
                let _ = send_error(service.frame_meter(), io, message).await;
            }
        }
        ClientFrame::WorldState {
            admin_token,
            capability,
        } => {
            let admin_ok = admin_token
                .as_deref()
                .is_some_and(|token| service.authorize_admin(Some(token)).is_ok());
            let cap_ok = if admin_ok {
                true
            } else if let Some(cap) = capability.as_deref() {
                let token = JoinCapability::from_wire(cap.to_string());
                service.world().participant_id(token).await.is_ok()
            } else {
                false
            };
            if !admin_ok && !cap_ok {
                let _ = send_error(service.frame_meter(), io, "access denied").await;
            } else {
                match service.world().manifest_state().await {
                    Ok((seed, schedules)) => {
                        let _ = send_json(
                            service.frame_meter(),
                            io,
                            &ServerFrame::WorldState {
                                seed: admin_ok.then_some(seed),
                                schedules,
                            },
                        )
                        .await;
                    }
                    Err(error) => {
                        let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                    }
                }
            }
        }
        ClientFrame::ExecutionProfileInfo {
            admin_token,
            capability,
        } => {
            let auth_ok = if let Some(admin) = admin_token.as_deref() {
                service.authorize_admin(Some(admin)).is_ok()
            } else if let Some(cap) = capability.as_deref() {
                let token = JoinCapability::from_wire(cap.to_string());
                service.world().participant_id(token).await.is_ok()
            } else {
                false
            };
            if !auth_ok {
                let _ = send_error(service.frame_meter(), io, "access denied").await;
            } else {
                match service.world().execution_profile().await {
                    Ok(profile) => {
                        let _ = send_json(
                            service.frame_meter(),
                            io,
                            &ServerFrame::ExecutionProfile {
                                update: crate::world::ExecutionProfileUpdate {
                                    requested: profile,
                                    applies_on_next_program_install_or_process_restart: false,
                                },
                                message: "current persisted execution profile",
                            },
                        )
                        .await;
                    }
                    Err(error) => {
                        let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                    }
                }
            }
        }
        #[cfg(feature = "sandbox-exec")]
        ClientFrame::Compile {
            admin_token,
            files,
            seed,
            native,
        } => {
            let seed = seed.unwrap_or_else(|| rand::rng().random::<u64>());
            let spec = CompileSpec {
                files: files
                    .into_iter()
                    .map(|file| (file.name, file.content))
                    .collect(),
                seed,
                native,
            };
            match service.compile_and_install(Some(&admin_token), &spec).await {
                Ok((module_hash, sequence, diagnostics)) => {
                    let _ = send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::Compiled {
                            module_hash,
                            sequence,
                            diagnostics,
                        },
                    )
                    .await;
                    audit_admin_frame(world_name, "Compile", "accepted", serde_json::json!({}));
                }
                Err(message) => {
                    audit_admin_frame(world_name, "Compile", "refused", serde_json::json!({}));
                    let _ = send_error(service.frame_meter(), io, &message).await;
                }
            }
        }
        #[cfg(not(feature = "sandbox-exec"))]
        ClientFrame::Compile { .. } => {
            audit_admin_frame(world_name, "Compile", "refused", serde_json::json!({}));
            let _ = send_error(
                service.frame_meter(),
                io,
                "compilation is not enabled on this server",
            )
            .await;
        }
        ClientFrame::InstallChunk { .. }
        | ClientFrame::InstallEnd
        | ClientFrame::Directory { .. }
        | ClientFrame::ListWorlds { .. }
        | ClientFrame::CreateWorld { .. }
        | ClientFrame::SetIsolation { .. }
        | ClientFrame::SetCrossWorldWrite { .. }
        | ClientFrame::ForceCrossWorldWrite { .. }
        | ClientFrame::SetFileScope { .. }
        | ClientFrame::SetWorldLock { .. }
        | ClientFrame::ClearWorldLock { .. }
        | ClientFrame::GetWorldLocks { .. }
        | ClientFrame::TestWorldLock { .. }
        | ClientFrame::AddTag { .. }
        | ClientFrame::RemoveTag { .. }
        | ClientFrame::Chat { .. }
        | ClientFrame::Attenuate { .. }
        | ClientFrame::DelegateToFriend { .. }
        | ClientFrame::Input { .. }
        | ClientFrame::Resize { .. }
        | ClientFrame::Revoke { .. }
        | ClientFrame::Paste { .. }
        | ClientFrame::Pointer { .. }
        | ClientFrame::Hover { .. }
        | ClientFrame::ProviderOffer { .. }
        | ClientFrame::ProviderReply { .. }
        | ClientFrame::ScreenSubscribe { .. }
        | ClientFrame::Pointer { .. }
        | ClientFrame::Hover { .. }
        | ClientFrame::FormResult { .. } => {
            let _ = send_error(
                service.frame_meter(),
                io,
                "first frame must be join, invite or install_begin",
            )
            .await;
        }
    }
}

/// Serve query frames (`info`, `caps`, `execution_profile`, `metrics`,
/// `records`, `records_ticket`, `download_module`) until the peer closes,
/// denies, or sends a frame that
/// ends the session. A `join` frame switches to the joined session.
async fn query_session<I: SessionIo>(
    hub: &WorldHub,
    service: &WorldService,
    io: &mut I,
    first: ClientFrame,
    world_name: &str,
    documents_store: Option<Store>,
    caller_account: Option<String>,
) {
    let mut next = Some(first);
    loop {
        let frame = match next.take() {
            Some(frame) => frame,
            None => match io.recv().await {
                Inbound::Text(text) => {
                    if let Ok(frame) = parse_json_without_duplicate_keys(&text)
                        .and_then(|value| serde_json::from_value::<ClientFrame>(value))
                    {
                        frame
                    } else {
                        let _ = send_error(service.frame_meter(), io, "invalid world frame").await;
                        return;
                    }
                }
                Inbound::Oversized => {
                    let _ = send_error(service.frame_meter(), io, "world frame is too large").await;
                    return;
                }
                Inbound::Unsupported | Inbound::Bytes(_) => {
                    let _ =
                        send_error(service.frame_meter(), io, "frames must be UTF-8 text").await;
                    return;
                }
                Inbound::Closed => return,
            },
        };
        match frame {
            ClientFrame::Join {
                capability,
                expected_module_hash,
                expected_release_identity,
                expected_agreement_digest,
                preflight_surface,
                after,
                screen_patches,
                screen_msgpack,
                screen_compress,
                resume_token,
                agent_profile,
                device_input,
            } => {
                if capability.len() > MAX_CAPABILITY_BYTES {
                    let _ = send_error(service.frame_meter(), io, "invalid join capability").await;
                    return;
                }
                joined(
                    hub,
                    service,
                    io,
                    world_name,
                    JoinCapability::from_wire(capability),
                    expected_module_hash,
                    expected_release_identity,
                    types::JoinPreflight {
                        expected_agreement_digest,
                        preflight_surface,
                    },
                    after,
                    screen_patches,
                    screen_msgpack,
                    screen_compress,
                    resume_token,
                    agent_profile,
                    device_input,
                    documents_store.clone(),
                    caller_account.clone(),
                )
                .await;
                return;
            }
            ClientFrame::PreflightQuery {
                capability,
                surface,
            } => {
                if !preflight::handle_preflight_query(service, io, world_name, capability, surface)
                    .await
                {
                    return;
                }
            }
            ClientFrame::Info { capability } => {
                let token = JoinCapability::from_wire(capability);
                if let Ok(snapshot) = service.world().snapshot(token).await {
                    io.mark_authorized();
                    if !send_json(
                        service.frame_meter(),
                        io,
                        &ServerFrame::ModuleInfo {
                            world_id: snapshot.world_id,
                            active_module_hash: snapshot.active_module_hash,
                            active_module_provenance: snapshot.active_module_provenance,
                            current_sequence: snapshot.current_sequence,
                        },
                    )
                    .await
                    {
                        return;
                    }
                } else {
                    let _ = send_error(service.frame_meter(), io, "join denied").await;
                    return;
                }
            }
            ClientFrame::Metrics { capability } => {
                // Authorized exactly like `info`: holding a capability
                // that snapshots the world is enough to read its metrics.
                let token = JoinCapability::from_wire(capability);
                match service.world().snapshot(token).await {
                    Ok(_) => {
                        io.mark_authorized();
                        match service.world().metrics().await {
                            Ok(mut metrics) => {
                                metrics.host_capacity = Some(hub.capacity_metrics());
                                metrics.overload = Some(hub.overload_report());
                                if !send_json(
                                    service.frame_meter(),
                                    io,
                                    &ServerFrame::Metrics { metrics },
                                )
                                .await
                                {
                                    return;
                                }
                            }
                            Err(error) => {
                                let _ =
                                    send_error(service.frame_meter(), io, &format!("{error:#}"))
                                        .await;
                                return;
                            }
                        }
                    }
                    Err(_) => {
                        let _ = send_error(service.frame_meter(), io, "join denied").await;
                        return;
                    }
                }
            }
            ClientFrame::Records {
                capability,
                prefix,
                after,
            } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token.clone()).await.is_ok() {
                    io.mark_authorized();
                }
                if let Err(message) = records_session(
                    service.frame_meter(),
                    service.world(),
                    io,
                    token,
                    prefix.as_deref(),
                    after.as_deref(),
                )
                .await
                {
                    let _ = send_error_with_code(
                        service.frame_meter(),
                        io,
                        Some(RECORDS_FETCH_FAILED_CODE),
                        message,
                    )
                    .await;
                    return;
                }
            }
            ClientFrame::SelectedRecords {
                capability,
                ids,
                max_objects,
                max_bytes,
                request_id,
            } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token.clone()).await.is_ok() {
                    io.mark_authorized();
                }
                if let Err(message) = selected_records_session(
                    service.frame_meter(),
                    service.world(),
                    io,
                    token,
                    &ids,
                    max_objects,
                    max_bytes,
                    request_id,
                )
                .await
                {
                    let _ = send_error(service.frame_meter(), io, message).await;
                    return;
                }
            }
            ClientFrame::RecordsTicket { capability } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token).await.is_err() {
                    let _ = send_error(service.frame_meter(), io, "join denied").await;
                    return;
                }
                io.mark_authorized();
                match records_ticket_session(service, io).await {
                    Ok(()) => {}
                    Err(message) => {
                        let _ = send_error(service.frame_meter(), io, message).await;
                        return;
                    }
                }
            }
            ClientFrame::Documents {
                capability,
                prefix,
                after,
            } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token.clone()).await.is_ok() {
                    io.mark_authorized();
                }
                let store = documents_store.as_ref().or(service.blobs.as_ref());
                if let Err(message) = documents_session(
                    service.frame_meter(),
                    service.world(),
                    io,
                    token,
                    store,
                    prefix.as_deref(),
                    after.as_deref(),
                )
                .await
                {
                    let _ = send_error(service.frame_meter(), io, message).await;
                    return;
                }
            }
            ClientFrame::Document { capability, name } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token.clone()).await.is_ok() {
                    io.mark_authorized();
                }
                let store = documents_store.as_ref().or(service.blobs.as_ref());
                if let Err(message) = document_session(
                    service.frame_meter(),
                    service.world(),
                    io,
                    token,
                    store,
                    &name,
                )
                .await
                {
                    let _ = send_error(service.frame_meter(), io, message).await;
                    return;
                }
            }
            ClientFrame::DownloadModule {
                capability,
                module_hash,
            } => {
                let token = JoinCapability::from_wire(capability);
                if service.world().snapshot(token).await.is_err() {
                    let _ = send_error(service.frame_meter(), io, "join denied").await;
                    return;
                }
                io.mark_authorized();
                if let Err(message) = download_module_session(service, io, &module_hash).await {
                    let _ = send_error(service.frame_meter(), io, message).await;
                    return;
                }
            }
            ClientFrame::Caps { capability } => {
                // Read-only like `info`/`metrics` (#6802): the stats
                // verb chains info -> caps -> profile -> metrics over
                // one connection, so the query session serves caps
                // with the first-frame authorization (a participant
                // capability) instead of refusing the frame.
                let token = JoinCapability::from_wire(capability);
                if service.world().participant_id(token).await.is_err() {
                    let _ = send_error(service.frame_meter(), io, "join denied").await;
                    return;
                }
                io.mark_authorized();
                match service.world().caps_report().await {
                    Ok(report) => {
                        if !send_json(service.frame_meter(), io, &ServerFrame::Caps { report })
                            .await
                        {
                            return;
                        }
                    }
                    Err(_) => {
                        let _ =
                            send_error(service.frame_meter(), io, "capability report unavailable")
                                .await;
                        return;
                    }
                }
            }
            ClientFrame::ExecutionProfileInfo {
                admin_token,
                capability,
            } => {
                // Same authorization as the first-frame handler: an
                // admin token, or a participant capability (the stats
                // verb sends the latter). (#6802)
                let auth_ok = if let Some(admin) = admin_token.as_deref() {
                    service.authorize_admin(Some(admin)).is_ok()
                } else if let Some(cap) = capability.as_deref() {
                    let token = JoinCapability::from_wire(cap.to_string());
                    service.world().participant_id(token).await.is_ok()
                } else {
                    false
                };
                if !auth_ok {
                    let _ = send_error(service.frame_meter(), io, "access denied").await;
                    return;
                }
                match service.world().execution_profile().await {
                    Ok(profile) => {
                        if !send_json(
                            service.frame_meter(),
                            io,
                            &ServerFrame::ExecutionProfile {
                                update: crate::world::ExecutionProfileUpdate {
                                    requested: profile,
                                    applies_on_next_program_install_or_process_restart: false,
                                },
                                message: "current persisted execution profile",
                            },
                        )
                        .await
                        {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = send_error(service.frame_meter(), io, &format!("{error:#}")).await;
                        return;
                    }
                }
            }
            _ => {
                let _ = send_error(service.frame_meter(), io, "expected a query frame").await;
                return;
            }
        }
    }
}
