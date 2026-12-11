//! `id world`: invite to and join multiplayer worlds hosted over Iroh.
//!
//! Frames are the JSON protocol of [`id_worlds::world_session`]. `join` prints
//! every server frame as one JSON line, so a terminal, script, or other
//! presentation can consume the same stream a browser would.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, TransportAddr,
    endpoint::{RelayMode, presets},
};
use rand::RngExt as _;
use tokio::io::{AsyncBufReadExt, BufReader};

use id_core::frames::{read_frame_from, write_frame_to};
use id_worlds::world_net::WorldClient;
use id_worlds::world_store::ReplicaStatus;

use crate::{
    CLIENT_KEY_FILE,
    cli::{JournalCommand, WorldCommand, WorldVia},
    is_node_id, load_or_create_keypair,
};

mod announce;
mod invitation;
#[cfg(test)]
mod invitation_refusal_tests;
mod join;
mod journal;
mod locks;
mod manifest_apply;
mod owner;
#[cfg(feature = "sandbox-exec")]
mod program;
mod scaffold;
mod template;
#[cfg(test)]
use journal::check_journal_bytes;
use journal::{journal_backup, print_journal_check, print_world_provenance, world_provenance};
use manifest_apply::{apply_steps, current_world_state, parse_manifest_file};
use scaffold::scaffold_world;

/// Dial a world host and open one session.
async fn connect(
    node: &str,
    addrs: &[SocketAddr],
    no_relay: bool,
    world: Option<&str>,
) -> Result<(Endpoint, WorldClient)> {
    if !is_node_id(node) {
        bail!("`{node}` is not a node ID (expected 64 hex characters)");
    }
    let id: EndpointId = node.parse().context("parse node ID")?;
    let endpoint = client_endpoint(addrs, no_relay).await?;
    let addr = EndpointAddr::from_parts(id, addrs.iter().copied().map(TransportAddr::Ip));
    let client = WorldClient::connect(&endpoint, addr)
        .await?
        .with_world(world);
    Ok((endpoint, client))
}

/// A client endpoint for reaching a host: direct addresses need neither
/// relay nor discovery, so keep it off the public network in that case.
async fn client_endpoint(addrs: &[SocketAddr], no_relay: bool) -> Result<Endpoint> {
    let key = load_or_create_keypair(CLIENT_KEY_FILE).await?;
    let endpoint = if addrs.is_empty() {
        id_core::connectivity::public_builder(id_core::connectivity::RelayPolicy::from_no_relay(
            no_relay,
        ))
        .secret_key(key)
        .bind()
        .await?
    } else {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .secret_key(key)
            .bind()
            .await?
    };
    Ok(endpoint)
}

/// Renders one row of the plain (non-JSON) `id world list` output.
///
/// World names are host-supplied and reach this printer verbatim
/// (`WorldClient::list_worlds` copies them from the host reply with no
/// validation), so the name goes through [`plain_field`]: a name holding
/// LF/CR/TAB or another structure-breaking character is quoted and escaped
/// instead of forging a row or a column (#3089, Phase 3a of #3455). The
/// default marker is selected by comparing the RAW name to the raw
/// default name, before any rendering. Ordinary names render
/// byte-identically; `--json` output does not use this function and is
/// unchanged.
fn world_list_plain_row(name: &str, default: &str, open: bool) -> String {
    let default_marker = if name == default { " (default)" } else { "" };
    format!(
        "{}{default_marker}\t{}",
        super::text::plain_field(name),
        if open { "open" } else { "closed" }
    )
}

/// Run an `id world` subcommand.
///
/// # Errors
///
/// Fails if the host is unreachable, refuses the invite, or the stream breaks.
pub async fn cmd_world(command: WorldCommand) -> Result<()> {
    match command {
        WorldCommand::Invite(args) => {
            let crate::cli::WorldInviteArgs {
                node,
                admin_token,
                name,
                role,
                world,
                addrs,
                no_relay,
                expires_in,
                uses,
                share,
                qr_svg,
                ..
            } = args;
            id_worlds::world_session::check_invite_bounds(expires_in, uses)
                .map_err(anyhow::Error::msg)?;
            let share_world = if share {
                let named_world = world
                    .as_deref()
                    .filter(|world| !world.is_empty())
                    .context("--share requires --world so the invitation names one exact world")?;
                id_worlds::world_hub::validate_world_name(named_world)?;
                Some(named_world.to_owned())
            } else {
                None
            };
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let invite_uses = if share { Some(uses.unwrap_or(1)) } else { uses };
            let capability = client
                .invite_with_role(
                    &admin_token,
                    &name,
                    expires_in,
                    invite_uses,
                    role.as_deref(),
                )
                .await?;
            let (output, qr_invitation) = if share {
                // Admin invite ends its stream after replying. Release
                // preflight needs a fresh session on the same named world,
                // not another request on the finished admin stream.
                let mut verifier = client.fresh_session().await?;
                let verified = join::verified_module(&mut verifier, &capability)
                    .await?
                    .context("--share requires an active signed release the host can verify")?;
                let invitation = invitation::WorldInvitation::new(
                    node,
                    share_world.context("missing named invitation world")?,
                    capability,
                    verified.module_hash,
                    verified
                        .release_identity
                        .context("verified release did not include a release identity")?,
                    verified
                        .publisher
                        .context("verified release did not include a publisher")?,
                )
                .map_err(anyhow::Error::msg)?
                .encode()
                .map_err(anyhow::Error::msg)?;
                let output = if let Some(path) = &qr_svg {
                    format!(
                        "Invitation (pasteable text; QR SVG saved to {}):\n{invitation}",
                        path.display()
                    )
                } else {
                    format!("Invitation (pasteable text and QR payload):\n{invitation}")
                };
                (output, qr_svg.map(|path| (path, invitation)))
            } else {
                (capability, None)
            };
            client.close();
            endpoint.close().await;
            if let Some((path, invitation)) = qr_invitation {
                invitation::write_qr_svg(&path, &invitation)?;
            }
            // The default remains the raw capability for script compatibility;
            // --share explicitly prints the complete paste/QR payload.
            println!("{output}");
            Ok(())
        }
        WorldCommand::Install(args) => {
            let crate::cli::WorldInstallArgs {
                node,
                module,
                admin_token,
                seed,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let metadata = std::fs::metadata(&module)
                .with_context(|| format!("read module metadata {}", module.display()))?;
            anyhow::ensure!(
                metadata.len() <= id_worlds::world_session::MAX_WORLD_MODULE_BYTES as u64,
                "module exceeds {} bytes",
                id_worlds::world_session::MAX_WORLD_MODULE_BYTES
            );
            let wasm = std::fs::read(&module)
                .with_context(|| format!("read Wasm module {}", module.display()))?;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client.install_wasm(&admin_token, &wasm, seed).await;
            client.close();
            endpoint.close().await;
            println!("{}", result?);
            Ok(())
        }
        WorldCommand::Records(args) => {
            let crate::cli::WorldRecordsArgs {
                node,
                capability,
                prefix,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client.records(&capability, prefix.as_deref()).await;
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::Mirror(args) => {
            let crate::cli::WorldMirrorArgs {
                node,
                capability,
                follow,
                dir,
                timeout_secs,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let ticket = client.records_ticket(&capability).await?;
            client.close();
            // Replication runs over iroh-docs, not the world session: the
            // replica keeps syncing with any host node for as long as it runs.
            let replica = Replica::start(dir.as_deref(), no_relay).await?;
            let timeout = std::time::Duration::from_secs(timeout_secs.max(1));
            let (doc, records) = id_worlds::world_records::replicate(
                &replica.docs,
                &replica.blobs,
                &ticket,
                timeout,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&records)?);
            if follow {
                use futures_lite::StreamExt as _;
                let mut events = doc.subscribe().await?;
                while let Some(event) = events.next().await {
                    if let iroh_docs::engine::LiveEvent::InsertRemote { .. } = event? {
                        // Coalesce bursts, then re-read.
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        let records =
                            id_worlds::world_records::read_records(&doc, &replica.blobs).await?;
                        println!("{}", serde_json::to_string_pretty(&records)?);
                    }
                }
            }
            endpoint.close().await;
            replica.shutdown().await;
            Ok(())
        }
        WorldCommand::Replica(args) => {
            let crate::cli::WorldReplicaArgs {
                node,
                dir,
                admin_token,
                world,
                source,
                lease,
                once,
                follow,
                addrs,
                no_relay,
            } = args;
            cmd_replica(
                &node,
                &dir,
                &admin_token,
                &world,
                source.as_deref(),
                lease.as_deref(),
                once,
                follow,
                &addrs,
                no_relay,
            )
            .await
        }
        WorldCommand::Download(args) => {
            let crate::cli::WorldDownloadArgs {
                node,
                capability,
                output,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = async {
                let (_, active_module_hash, _) = client.info(&capability).await?;
                let module_hash =
                    active_module_hash.context("world has no installed module to download")?;
                let bytes = client.download_module(&capability, &module_hash).await?;
                tokio::fs::write(&output, &bytes)
                    .await
                    .with_context(|| format!("write module to {}", output.display()))?;
                println!("{module_hash}");
                Ok::<(), anyhow::Error>(())
            }
            .await;
            client.close();
            endpoint.close().await;
            result
        }
        WorldCommand::Compile(args) => {
            let crate::cli::WorldCompileArgs {
                node,
                main_file,
                files,
                seed,
                admin_token,
                native,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let mut paths = vec![("main.roc".to_owned(), main_file.clone())];
            for path in &files {
                let name = path
                    .file_name()
                    .context("a source file has no name")?
                    .to_string_lossy()
                    .into_owned();
                paths.push((name, path.clone()));
            }
            let mut sources = Vec::new();
            for (name, path) in paths {
                let content = tokio::fs::read_to_string(&path)
                    .await
                    .with_context(|| format!("read {}", path.display()))?;
                anyhow::ensure!(
                    content.len() <= id_worlds::world_compile::MAX_COMPILE_FILE_BYTES,
                    "{} exceeds {} bytes",
                    path.display(),
                    id_worlds::world_compile::MAX_COMPILE_FILE_BYTES
                );
                sources.push((name, content));
            }
            anyhow::ensure!(
                sources.iter().map(|(_, c)| c.len()).sum::<usize>()
                    <= id_worlds::world_compile::MAX_COMPILE_TOTAL_BYTES,
                "the sources exceed {} bytes",
                id_worlds::world_compile::MAX_COMPILE_TOTAL_BYTES
            );
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let seed = seed.unwrap_or_else(|| rand::rng().random::<u64>());
            let result = client.compile(&admin_token, sources, seed, native).await;
            client.close();
            endpoint.close().await;
            let (hash, _sequence, diagnostics) = result?;
            if !diagnostics.trim().is_empty() {
                eprintln!("{diagnostics}");
            }
            println!("{hash}");
            Ok(())
        }
        WorldCommand::Caps(args) => {
            let crate::cli::WorldCapsArgs {
                node,
                capability,
                admin_token,
                grant,
                revoke,
                ceiling,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = if let Some(ceiling) = ceiling {
                let admin_token = admin_token
                    .context("the admin token is needed to change the capability ceiling")?;
                let ceiling_res = client.set_caps_ceiling(&admin_token, &ceiling).await?;
                if !grant.is_empty() || !revoke.is_empty() {
                    let updated = client.update_caps(&admin_token, &grant, &revoke).await?;
                    serde_json::to_value(updated)?
                } else {
                    ceiling_res
                }
            } else if !grant.is_empty() || !revoke.is_empty() {
                let admin_token = admin_token
                    .context("the admin token is needed to change what the world may use")?;
                let updated = client.update_caps(&admin_token, &grant, &revoke).await?;
                serde_json::to_value(updated)?
            } else {
                let capability = capability
                    .context("a guest capability (--capability) is needed to read the report")?;
                let report = client.caps(&capability).await?;
                serde_json::to_value(report)?
            };
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        WorldCommand::Profile(args) => {
            let crate::cli::WorldProfileArgs {
                node,
                admin_token,
                capability,
                wasm_fuel,
                wasm_memory_bytes,
                wasm_message_bytes,
                native_memory_bytes,
                native_cpu_seconds,
                native_call_deadline_ms,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let has_updates = wasm_fuel.is_some()
                || wasm_memory_bytes.is_some()
                || wasm_message_bytes.is_some()
                || native_memory_bytes.is_some()
                || native_cpu_seconds.is_some()
                || native_call_deadline_ms.is_some();
            let result = if has_updates {
                let admin_token = admin_token.context(
                    "the admin token is needed to configure the world's execution profile",
                )?;
                let profile = id_caps::world_limits::WorldExecutionProfile {
                    wasm_fuel,
                    wasm_memory_bytes,
                    wasm_message_bytes,
                    native_memory_bytes,
                    native_cpu_seconds,
                    native_call_deadline_ms,
                    total_memory_bytes: None,
                };
                client.set_execution_profile(&admin_token, profile).await
            } else {
                client
                    .execution_profile(admin_token.as_deref(), capability.as_deref())
                    .await
            };
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::Presentation(args) => {
            let crate::cli::WorldPresentationArgs {
                node,
                set,
                admin_token,
                world,
                addrs,
                no_relay,
            } = args;
            // Read and check the file before connecting, so a bad file
            // never costs a round trip.
            let replacement = match set {
                Some(path) => {
                    let admin_token = admin_token.context(
                        "the admin token is needed to replace the world's presentation policy",
                    )?;
                    Some((admin_token, read_presentation_policy(&path)?))
                }
                None => None,
            };
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = match &replacement {
                Some((admin_token, policy)) => {
                    client.set_presentation_policy(admin_token, policy).await
                }
                None => client.presentation_policy().await,
            };
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::Isolation(args) => {
            let crate::cli::WorldIsolationArgs {
                node,
                mode,
                admin_token,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client.set_isolation(&admin_token, &mode).await;
            client.close();
            endpoint.close().await;
            println!("{}", result?);
            Ok(())
        }
        WorldCommand::Lock(args) => locks::lock(args).await,
        WorldCommand::Tag(args) => locks::tag(args).await,
        WorldCommand::CrossWorldWrite(args) => {
            let crate::cli::WorldCrossWorldWriteArgs {
                node,
                mode,
                admin_token,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client
                .set_cross_world_write(&admin_token, mode == "on")
                .await;
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::ForceCrossWorldWrite(args) => {
            let crate::cli::WorldForceCrossWorldWriteArgs {
                node,
                admin_token,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client.force_cross_world_write(&admin_token).await;
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::FileScope(args) => {
            let crate::cli::WorldFileScopeArgs {
                node,
                scope,
                write_override,
                admin_token,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = client
                .set_file_scope(
                    &admin_token,
                    &scope,
                    write_override.as_deref().map(|mode| mode == "on"),
                )
                .await;
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::New { dir, name } => scaffold_world(&dir, &name),
        WorldCommand::Doctor(args) => {
            let crate::cli::WorldDoctorArgs {
                roc_bin,
                platform,
                journal,
                ceiling,
                profile,
                json,
                ..
            } = args;
            let platform_dir = platform
                .or_else(|| std::env::var("ID_ROC_PLATFORM").ok().map(PathBuf::from))
                .or_else(|| {
                    [
                        PathBuf::from("examples/roc-world"),
                        PathBuf::from("../examples/roc-world"),
                    ]
                    .into_iter()
                    .find(|dir| dir.is_dir())
                });
            // The ceiling/profile checks take their values from the
            // --ceiling / --profile flags; without them the checks report
            // that none is configured (they are not silently passed off as
            // a live world's values).
            let profile = profile.as_deref().map(read_execution_profile).transpose()?;
            let inputs = id_worlds::world_doctor::DoctorInputs {
                roc_bin,
                roc_resolved: None,
                platform_dir,
                caps_ceiling: ceiling,
                profile,
                journal,
                now_ms: Some(id_core::time::unix_ms()),
            };
            let report = id_worlds::world_doctor::run(&inputs);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", report.render_text());
            }
            // Warn findings print but do not fail the command; only Fail
            // findings exit nonzero, counted by failure_count().
            report.exit_result()
        }
        WorldCommand::Diff(args) => {
            let crate::cli::WorldDiffArgs {
                node,
                file,
                capability,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let manifest = parse_manifest_file(&file)?;
            let (endpoint, client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let state = current_world_state(&client, &capability, None).await?;
            client.close();
            endpoint.close().await;
            print!("{}", id_caps::world_manifest::diff(&manifest, &state));
            // Diff stays informational: report drift an apply would refuse.
            if let Err(error) = id_caps::world_manifest::check_schedule_horizon(
                &id_caps::world_manifest::plan(&manifest, &state),
                id_core::time::unix_ms(),
            ) {
                eprintln!("warning: `world apply` would refuse this manifest: {error:#}");
            }
            Ok(())
        }
        WorldCommand::Apply(args) => {
            let crate::cli::WorldApplyArgs {
                node,
                file,
                admin_token,
                capability,
                dry_run,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let manifest = parse_manifest_file(&file)?;
            let (endpoint, client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let state = current_world_state(&client, &capability, Some(&admin_token)).await?;
            let steps = id_caps::world_manifest::plan(&manifest, &state);
            // Refuse before any step runs: schedules apply last, so the
            // host's horizon refusal would otherwise abort a partial apply (#6486).
            if let Err(error) =
                id_caps::world_manifest::check_schedule_horizon(&steps, id_core::time::unix_ms())
            {
                client.close();
                endpoint.close().await;
                return Err(error);
            }
            if steps.is_empty() {
                println!("no drift");
            } else {
                println!(
                    "{}",
                    steps
                        .iter()
                        .map(id_caps::world_manifest::ApplyStep::kind)
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if !dry_run {
                    let applied = apply_steps(&client, &admin_token, &capability, &steps).await?;
                    if applied == steps.len() {
                        println!("applied {} step(s)", applied);
                    } else {
                        println!(
                            "applied {} of {} step(s); the rest were reported but not applied",
                            applied,
                            steps.len()
                        );
                    }
                } else {
                    println!("dry run: nothing changed");
                }
            }
            client.close();
            endpoint.close().await;
            Ok(())
        }
        WorldCommand::Contract {
            check: None,
            check_suite: None,
            ..
        } => {
            print!("{}", id_worlds::shell_contract::SHELL_CONTRACT_JSON);
            Ok(())
        }
        WorldCommand::Contract {
            check: Some(path),
            check_suite: None,
            ..
        } => {
            let text = if path.as_os_str() == "-" {
                std::io::read_to_string(std::io::stdin()).context("read transcript")?
            } else {
                std::fs::read_to_string(&path)
                    .with_context(|| format!("read transcript {}", path.display()))?
            };
            let checked = check_contract(&text)?;
            println!("{checked}");
            Ok(())
        }
        WorldCommand::Contract {
            check: None,
            check_suite: Some(path),
            json,
        } => {
            let report = check_suite_file(&path, json)?;
            println!("{report}");
            if json {
                let value: serde_json::Value = serde_json::from_str(&report)?;
                if value["passed"] != true {
                    bail!("JSON conformance run contains a failed or unrecorded shell");
                }
            }
            Ok(())
        }
        WorldCommand::Contract {
            check: Some(_),
            check_suite: Some(_),
            ..
        } => {
            bail!("--check and --check-suite cannot be combined");
        }
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::Measure(_) => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::Measure(args) => {
            let crate::cli::WorldMeasureArgs {
                module,
                seed,
                inputs,
                width,
                height,
                ..
            } = args;
            let wasm = std::fs::read(&module)
                .with_context(|| format!("read Wasm module {}", module.display()))?;
            let report = measure_module(&wasm, seed, &inputs, width.zip(height))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        WorldCommand::Logs(args) => {
            let crate::cli::WorldLogsArgs {
                node,
                capability,
                seconds,
                world,
                addrs,
                no_relay,
                module_hash,
                release_identity,
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let given = join::given_module(module_hash, release_identity);
            let module = match join::bound_module(&mut client, &capability, given).await {
                Ok(module) => module,
                Err(error) => {
                    client.close();
                    endpoint.close().await;
                    return Err(error);
                }
            };
            client
                .send_json(&join::join_frame(&capability, Some(0), module.as_ref()))
                .await?;
            let deadline =
                tokio::time::Instant::now() + std::time::Duration::from_secs(seconds.max(1));
            let result = loop {
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    break Ok(());
                }
                match tokio::time::timeout(remaining, client.recv_json()).await {
                    Err(_) => break Ok(()),
                    Ok(Err(error)) => break Err(error),
                    Ok(Ok(None)) => break Ok(()),
                    Ok(Ok(Some(frame))) => {
                        if frame["type"] == "event" {
                            println!("{}", serde_json::to_string(&frame)?);
                        } else if frame["type"] == "error" {
                            break Err(anyhow::anyhow!(
                                "{}",
                                frame["message"]
                                    .as_str()
                                    .unwrap_or("world refused the event tail")
                            ));
                        }
                    }
                }
            };
            client.close();
            endpoint.close().await;
            result
        }
        WorldCommand::Stats(args) => {
            let crate::cli::WorldStatsArgs {
                node,
                capability,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, world.as_deref()).await?;
            let result = async {
                let info = client.info_details(&capability).await?;
                let caps = client.caps(&capability).await?;
                let profile = client.execution_profile(None, Some(&capability)).await?;
                // Host metrics (F11.7) ride along when the host knows the
                // metrics frame; an older host simply omits the object.
                let metrics = client.metrics(&capability).await.ok();
                Ok::<serde_json::Value, anyhow::Error>(serde_json::json!({
                    "world_id": info.world_id,
                    "active_module_hash": info.active_module_hash,
                    "active_module_provenance": info.active_module_provenance,
                    "current_sequence": info.current_sequence,
                    "caps": caps,
                    "profile": profile,
                    "metrics": metrics,
                }))
            }
            .await;
            client.close();
            endpoint.close().await;
            println!("{}", serde_json::to_string_pretty(&result?)?);
            Ok(())
        }
        WorldCommand::Record(args) => {
            let crate::cli::WorldRecordArgs {
                node,
                admin_token,
                out,
                world,
                addrs,
                no_relay,
                ..
            } = args;
            // Boxed so that `cmd_world`, already a large state machine, does not
            // grow by the recording's futures.
            Box::pin(record_command(
                &node,
                &admin_token,
                out.as_deref(),
                world.as_deref(),
                &addrs,
                no_relay,
            ))
            .await
        }
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::Replay(_) => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::Replay(args) => {
            let crate::cli::WorldReplayArgs {
                module,
                fixture,
                seed,
                allow_partial,
                ..
            } = args;
            replay_fixture(&module, &fixture, seed, allow_partial)
        }
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::Verify(_) => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::Verify(args) => {
            let crate::cli::WorldVerifyArgs {
                module,
                fixture,
                seed,
                allow_partial,
                ..
            } = args;
            verify_fixture(&module, &fixture, seed, allow_partial)
        }
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::Dev(_) => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::Dev(args) => {
            let crate::cli::WorldDevArgs {
                dir,
                platform,
                roc,
                seed,
                inputs,
                fixtures,
                fuzz,
                fuzz_seed,
                fuzz_cases,
                watch,
                watch_max_cycles,
                watch_debounce_ms,
            } = args;
            let mut fixture_inputs = Vec::with_capacity(fixtures.len());
            for fixture_path in &fixtures {
                let text = String::from_utf8(read_bounded(
                    fixture_path,
                    id_worlds::world_fixture::MAX_FIXTURE_BYTES,
                    "fixture",
                )?)
                .context("the fixture is not UTF-8")?;
                let fixture = id_worlds::world_fixture::decode(&text)?;
                fixture_inputs.push((fixture_path.display().to_string(), fixture));
            }
            if let Some(fuzz_path) = &fuzz {
                let text = String::from_utf8(read_bounded(
                    fuzz_path,
                    id_worlds::world_dev::MAX_FUZZ_DECL_BYTES as u64,
                    "fuzz declaration",
                )?)
                .context("the fuzz declaration is not UTF-8")?;
                let decl = id_worlds::world_dev::parse_fuzz_decl(&text)?;
                let report = id_worlds::world_dev::run_dev_fuzz(
                    &dir,
                    platform.as_deref(),
                    roc.as_deref(),
                    seed,
                    &decl,
                    fuzz_seed,
                    fuzz_cases,
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if let Some(summary) = report.failure_summary() {
                    anyhow::bail!("{summary}");
                }
                return Ok(());
            }
            if watch {
                let report = id_worlds::world_dev::run_dev_watch(
                    &dir,
                    platform.as_deref(),
                    roc.as_deref(),
                    seed,
                    &inputs,
                    &fixture_inputs,
                    watch_max_cycles,
                    watch_debounce_ms,
                )
                .await?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if !report.initial_promoted {
                    let blocking: Vec<&str> = report
                        .fixture_gates
                        .iter()
                        .filter(|gate| gate.blocks_promotion)
                        .map(|gate| gate.fixture.as_str())
                        .collect();
                    anyhow::bail!(
                        "fixture gate: candidate not promoted; fixture(s) mismatched: {}",
                        blocking.join(", ")
                    );
                }
                return Ok(());
            }
            let report = id_worlds::world_dev::run_dev_once(
                &dir,
                platform.as_deref(),
                roc.as_deref(),
                seed,
                &inputs,
                &fixture_inputs,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.promoted {
                let blocking: Vec<&str> = report
                    .fixture_gates
                    .iter()
                    .filter(|gate| gate.blocks_promotion)
                    .map(|gate| gate.fixture.as_str())
                    .collect();
                anyhow::bail!(
                    "fixture gate: candidate not promoted; fixture(s) mismatched: {}",
                    blocking.join(", ")
                );
            }
            Ok(())
        }
        WorldCommand::List(args) => {
            let crate::cli::WorldListArgs {
                node,
                admin_token,
                json,
                addrs,
                no_relay,
                ..
            } = args;
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, None).await?;
            // With an admin token this is the admin listing; without one
            // it is the host's public directory (#812) — same reply shape.
            let result = match &admin_token {
                Some(token) => client.list_worlds(token).await,
                None => client.directory().await,
            };
            client.close();
            endpoint.close().await;
            let (default, worlds) = result?;
            if json {
                let worlds: Vec<id_worlds::world_hub::WorldInfo> = worlds
                    .into_iter()
                    .map(|(name, open, presence)| id_worlds::world_hub::WorldInfo {
                        name,
                        open,
                        presence,
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&id_worlds::world_hub::directory_json(
                        &worlds, &default
                    ))?
                );
            } else {
                for (name, open, _presence) in worlds {
                    println!("{}", world_list_plain_row(&name, &default, open));
                }
            }
            Ok(())
        }
        WorldCommand::Create {
            node,
            name,
            admin_token,
            addrs,
            no_relay,
        } => {
            let (endpoint, mut client) = connect(&node, &addrs, no_relay, None).await?;
            let result = client.create_world(&admin_token, &name).await;
            client.close();
            endpoint.close().await;
            println!("{}", if result? { "created" } else { "exists" });
            Ok(())
        }
        WorldCommand::Join(args) => {
            let crate::cli::WorldJoinArgs {
                node,
                capability,
                invitation,
                receipt,
                after,
                command_mode,
                json,
                world,
                addrs,
                no_relay,
                via,
                ssh_host_key,
                module_hash,
                release_identity,
            } = args;
            let parsed_invitation = invitation
                .as_deref()
                .map(invitation::WorldInvitation::decode)
                .transpose()
                .map_err(anyhow::Error::msg)?;
            anyhow::ensure!(
                parsed_invitation.is_none() || node.is_none(),
                "use either --invitation or NODE with --capability"
            );
            let (node, capability, world, given) = if let Some(invite) = &parsed_invitation {
                check_invitation_world(invite, world.as_deref())?;
                (
                    invite.node.clone(),
                    invite.capability.clone(),
                    Some(invite.world.clone()),
                    Some(join::JoinModule {
                        module_hash: invite.module_hash.clone(),
                        release_identity: Some(invite.release_identity.clone()),
                        publisher: Some(invite.publisher.clone()),
                    }),
                )
            } else {
                (
                    node.context("join requires a host node ID")?,
                    capability.context("join requires --capability")?,
                    world,
                    join::given_module(module_hash, release_identity),
                )
            };
            let receipt_data = parsed_invitation.as_ref().map(receipt_for_invitation);
            match via {
                WorldVia::Iroh => {
                    if ssh_host_key.is_some() {
                        bail!("--ssh-host-key needs --via ssh");
                    }
                    let (endpoint, mut client) =
                        connect(&node, &addrs, no_relay, world.as_deref()).await?;
                    let module_result = if parsed_invitation.is_some() {
                        match tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            join::verified_module(&mut client, &capability),
                        )
                        .await
                        {
                            Ok(result) => result,
                            Err(_) => Err(anyhow::anyhow!("join denied")),
                        }
                    } else {
                        join::bound_module(&mut client, &capability, given).await
                    };
                    let module = match module_result {
                        Ok(module) => module,
                        Err(error) => {
                            client.close();
                            endpoint.close().await;
                            if parsed_invitation.is_some() {
                                bail!("{INVITATION_REFUSAL}");
                            }
                            return Err(error);
                        }
                    };
                    if let Some(invite) = &parsed_invitation {
                        let Some(module) = module.as_ref() else {
                            client.close();
                            endpoint.close().await;
                            bail!("{INVITATION_REFUSAL}");
                        };
                        if !invitation_matches_release(invite, module) {
                            client.close();
                            endpoint.close().await;
                            bail!("{INVITATION_REFUSAL}");
                        }
                        eprintln!(
                            "Invitation verified for world {} and publisher {}",
                            invite.world, invite.publisher
                        );
                    }
                    let join = join::join_frame(&capability, after, module.as_ref());
                    let first = id_worlds::world_net::route_frame(&join, world.as_deref());
                    let (conn, send, recv) = client.into_parts();
                    let (replay, presenter) = terminal_probe(command_mode).await;
                    let presenter = if json { None } else { presenter };
                    let result = pump(
                        recv,
                        send,
                        &first,
                        command_mode,
                        json,
                        &capability,
                        parsed_invitation.is_some(),
                        receipt.zip(receipt_data),
                        replay,
                        presenter,
                    )
                    .await;
                    conn.close(0_u32.into(), b"done");
                    endpoint.close().await;
                    result
                }
                WorldVia::Ssh => {
                    anyhow::ensure!(
                        parsed_invitation.is_none(),
                        "pasteable invitations currently use the verified Iroh join path"
                    );
                    if !addrs.is_empty() || no_relay {
                        bail!("--addr and --no-relay apply to --via iroh only");
                    }
                    // The SSH gateway binds the join to its active
                    // module itself; a given module is still named.
                    let join = join::join_frame(&capability, after, given.as_ref());
                    let first = id_worlds::world_net::route_frame(&join, world.as_deref());
                    join_over_ssh(&node, ssh_host_key, &first, command_mode, json, &capability)
                        .await
                }
            }
        }
        WorldCommand::SshTunnel(args) => {
            let crate::cli::WorldSshTunnelArgs {
                node,
                listen,
                stdio,
                addrs,
                no_relay,
                ..
            } = args;
            ssh_tunnel(&node, listen.as_deref(), stdio, &addrs, no_relay).await
        }
        WorldCommand::Fork {
            source,
            dir,
            name,
            template,
            json,
        } => fork_world_on_disk(&source, &dir, name.as_deref(), template, json),
        WorldCommand::TemplateExport {
            dir,
            out,
            keep_state,
            json,
        } => template::export_world_template(&dir, &out, &keep_state, json),
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::TemplateCreate {
            template,
            dir,
            name,
            bundles,
            trust_keys,
            seed,
            json,
        } => {
            template::create_world_from_template_file(
                &template,
                &dir,
                name.as_deref(),
                &bundles,
                &trust_keys,
                seed,
                json,
            )
            .await
        }
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::TemplateCreate { .. } => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::TemplateResume {
            dir,
            bundles,
            trust_keys,
            seed,
            json,
        } => template::resume_template_world_dir(&dir, &bundles, &trust_keys, seed, json).await,
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::TemplateResume { .. } => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        WorldCommand::Provenance { dir, json } => print_world_provenance(&dir, json),
        WorldCommand::Owner { dir, since, json } => owner::print_world_owner(&dir, since, json),
        WorldCommand::Journal(args) => match args.action {
            JournalCommand::Check { dir, json } => print_journal_check(&dir, json),
            JournalCommand::Backup { dir, out } => journal_backup(&dir, &out),
        },
        #[cfg(feature = "sandbox-exec")]
        WorldCommand::Program(args) => program::run(args.action).await,
        #[cfg(not(feature = "sandbox-exec"))]
        WorldCommand::Program(_) => {
            bail!("world execution is unavailable in this build; enable `sandbox-exec`")
        }
        WorldCommand::Announce(args) => announce::announce(args).await,
        WorldCommand::Lookup(args) => announce::lookup(args).await,
    }
}

/// `id world fork`: wire the store-level `fork_world` (F12.2) into the
/// CLI. The fork's provenance is read back from the new journal and
/// printed, so the caller sees exactly what was recorded.
fn fork_world_on_disk(
    source: &std::path::Path,
    dir: &std::path::Path,
    name: Option<&str>,
    template: bool,
    json: bool,
) -> Result<()> {
    let to_world_id = match name {
        Some(name) => name.to_owned(),
        None => dir
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .context("the destination directory has no name; pass --name")?,
    };
    id_worlds::world_hub::validate_world_name(&to_world_id)?;
    if dir.exists() {
        anyhow::ensure!(
            std::fs::read_dir(dir)?.next().is_none(),
            "{} is not empty",
            dir.display()
        );
    }
    let from_world_id = world_provenance(source)?.world_id;
    id_worlds::world_store::fork_world(
        source,
        dir,
        &id_worlds::world_store::ForkSpec {
            from_world_id,
            to_world_id,
            template,
        },
    )?;
    if json {
        print_world_provenance(dir, true)
    } else {
        println!("forked {}", dir.display());
        print_world_provenance(dir, false)
    }
}

/// `id world join --via ssh`: the frame session over an SSH exec channel.
#[cfg(feature = "ssh")]
async fn join_over_ssh(
    target: &str,
    ssh_host_key: Option<String>,
    first: &str,
    command_mode: bool,
    json: bool,
    capability: &str,
) -> Result<()> {
    use id_worlds::world_ssh::{HostKeyCheck, SshTarget, connect_frames};
    let target: SshTarget = target.parse()?;
    let check = match ssh_host_key {
        Some(fingerprint) => HostKeyCheck::Fingerprint(fingerprint),
        None => {
            // Home-resolution contract (issues #5762 / #5763): empty
            // HOME is unset - the old code let Some("") through and
            // joined a CWD-relative ".ssh/known_hosts".
            let home = std::env::var_os("HOME")
                .filter(|home| !home.is_empty())
                .context("no HOME (unset or empty) for ~/.ssh/known_hosts; pass --ssh-host-key")?;
            HostKeyCheck::KnownHosts(PathBuf::from(home).join(".ssh").join("known_hosts"))
        }
    };
    let (_connection, stream) = connect_frames(&target, check).await?;
    let (recv, send) = tokio::io::split(stream);
    let (replay, presenter) = terminal_probe(command_mode).await;
    let presenter = if json { None } else { presenter };
    pump(
        recv,
        send,
        first,
        command_mode,
        json,
        capability,
        false,
        None,
        replay,
        presenter,
    )
    .await
}

/// `id world ssh-tunnel`: forward a local TCP listener (or stdio, as an SSH
/// ProxyCommand) over iroh to the host's world SSH server (F13.3). The
/// tunnel carries SSH bytes only; the `ssh` client still authenticates to
/// the host inside it.
#[cfg(feature = "ssh")]
async fn ssh_tunnel(
    node: &str,
    listen: Option<&str>,
    stdio: bool,
    addrs: &[SocketAddr],
    no_relay: bool,
) -> Result<()> {
    if !is_node_id(node) {
        bail!("`{node}` is not a node ID (expected 64 hex characters)");
    }
    let id: EndpointId = node.parse().context("parse node ID")?;
    let endpoint = client_endpoint(addrs, no_relay).await?;
    let addr = EndpointAddr::from_parts(id, addrs.iter().copied().map(TransportAddr::Ip));
    let conn =
        id_core::connectivity::connect(&endpoint, addr, id_worlds::world_ssh::SSH_TUNNEL_ALPN)
            .await
            .context("connect ssh tunnel")?;
    if stdio {
        let (send, recv) = conn.open_bi().await.context("open tunnel stream")?;
        let mut tunnel = tokio::io::join(recv, send);
        let mut local = tokio::io::join(tokio::io::stdin(), tokio::io::stdout());
        tokio::io::copy_bidirectional(&mut local, &mut tunnel)
            .await
            .context("ssh tunnel stdio")?;
        conn.close(0_u32.into(), b"done");
        endpoint.close().await;
        return Ok(());
    }
    let listen = listen.unwrap_or("127.0.0.1:2222");
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("listen on {listen}"))?;
    eprintln!(
        "ssh tunnel: {} -> world host; connect with `ssh -p {} <world>@{}` (password: a guest capability)",
        listener.local_addr()?,
        listener.local_addr()?.port(),
        listener.local_addr()?.ip()
    );
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (mut tcp, _) = accepted?;
                let conn = conn.clone();
                tokio::spawn(async move {
                    let Ok((send, recv)) = conn.open_bi().await else { return; };
                    let mut tunnel = tokio::io::join(recv, send);
                    let _ = tokio::io::copy_bidirectional(&mut tcp, &mut tunnel).await;
                });
            }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    conn.close(0_u32.into(), b"done");
    endpoint.close().await;
    Ok(())
}

#[cfg(not(feature = "ssh"))]
async fn ssh_tunnel(
    _node: &str,
    _listen: Option<&str>,
    _stdio: bool,
    _addrs: &[SocketAddr],
    _no_relay: bool,
) -> Result<()> {
    bail!("this build of id has no SSH support (cargo feature `ssh`)")
}

#[cfg(not(feature = "ssh"))]
async fn join_over_ssh(
    _target: &str,
    _ssh_host_key: Option<String>,
    _first: &str,
    _command_mode: bool,
    _json: bool,
    _capability: &str,
) -> Result<()> {
    bail!("this build of id has no SSH support (cargo feature `ssh`)")
}

/// Record a world to a fixture: the file at `out`, or standard output.
///
/// # Errors
///
/// A host that cannot be reached, a refused capability, or a file that cannot
/// be written.
async fn record_command(
    node: &str,
    admin_token: &str,
    out: Option<&std::path::Path>,
    world: Option<&str>,
    addrs: &[SocketAddr],
    no_relay: bool,
) -> Result<()> {
    let (endpoint, mut client) = connect(node, addrs, no_relay, world).await?;
    let result = id_worlds::world_fixture::record(&mut client, admin_token).await;
    client.close();
    endpoint.close().await;
    let fixture = result?;
    let text = id_worlds::world_fixture::encode(&fixture.header, &fixture.events);
    match out {
        Some(path) => {
            tokio::fs::write(path, &text)
                .await
                .with_context(|| format!("write fixture to {}", path.display()))?;
            eprintln!(
                "recorded {} events through sequence {} ({}) to {}",
                fixture.events.len(),
                fixture.header.current_sequence,
                if fixture.header.complete {
                    "complete"
                } else {
                    "partial"
                },
                path.display()
            );
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Replay a fixture offline and print the verdict, the records, and the view.
///
/// The verdict line comes first. Records that differ from the fixture's make
/// the command fail, after the expected and replayed records are printed.
///
/// # Errors
///
/// An unreadable or oversized file, a module the fixture was not recorded
/// under, a refused replay, or records that differ from the fixture's.
#[cfg(feature = "sandbox-exec")]
fn replay_fixture(
    module: &std::path::Path,
    fixture_path: &std::path::Path,
    seed: u64,
    allow_partial: bool,
) -> Result<()> {
    use id_worlds::world_fixture::Verdict;

    let wasm = read_bounded(
        module,
        id_worlds::world_session::MAX_WORLD_MODULE_BYTES as u64,
        "module",
    )?;
    let text = String::from_utf8(read_bounded(
        fixture_path,
        id_worlds::world_fixture::MAX_FIXTURE_BYTES,
        "fixture",
    )?)
    .context("the fixture is not UTF-8")?;
    let fixture = id_worlds::world_fixture::decode(&text)?;
    id_worlds::world_fixture::check_module(&fixture.header, &wasm)?;
    let runner =
        id_worlds::sandbox::Sandbox::compile(&wasm, id_worlds::sandbox::SandboxLimits::default())?;
    let replayed = id_worlds::world_fixture::replay(&runner, seed, &fixture, allow_partial)?;
    match &replayed.verdict {
        Verdict::Match => println!("records match"),
        Verdict::Mismatch => println!("records differ"),
        Verdict::NotCompared(reason) => println!("records not compared ({reason})"),
    }
    if let Some(records) = &replayed.records {
        let value: serde_json::Value =
            serde_json::from_str(records).context("the replayed records")?;
        println!("records: {}", serde_json::to_string_pretty(&value)?);
    }
    if let Some(view) = &replayed.view {
        println!("view:\n{view}");
    }
    if replayed.verdict == Verdict::Mismatch {
        if let Some(expected) = &fixture.header.records {
            println!(
                "expected records: {}",
                serde_json::to_string_pretty(expected)?
            );
        }
        bail!("the replayed records differ from the fixture's");
    }
    Ok(())
}

/// Verify a fixture's determinism offline and print the verdict.
///
/// The verdict line comes first. When the two replays diverge, the first
/// diverging record is printed and the command fails, after the first
/// replay's records and view are printed. The first replay's verdict
/// against the fixture header is printed too (#1539), rendered as
/// `replay_fixture` renders it; when the two replays agree with each
/// other but mismatch the header, that case is named explicitly and the
/// command fails, exactly as `replay` fails on a header mismatch.
///
/// # Errors
///
/// An unreadable or oversized file, a module the fixture was not recorded
/// under, a refused replay, two replays that diverge, or replays that
/// mismatch the fixture header.
#[cfg(feature = "sandbox-exec")]
fn verify_fixture(
    module: &std::path::Path,
    fixture_path: &std::path::Path,
    seed: u64,
    allow_partial: bool,
) -> Result<()> {
    let wasm = read_bounded(
        module,
        id_worlds::world_session::MAX_WORLD_MODULE_BYTES as u64,
        "module",
    )?;
    let text = String::from_utf8(read_bounded(
        fixture_path,
        id_worlds::world_fixture::MAX_FIXTURE_BYTES,
        "fixture",
    )?)
    .context("the fixture is not UTF-8")?;
    let fixture = id_worlds::world_fixture::decode(&text)?;
    id_worlds::world_fixture::check_module(&fixture.header, &wasm)?;
    let runner =
        id_worlds::sandbox::Sandbox::compile(&wasm, id_worlds::sandbox::SandboxLimits::default())?;
    let verification = id_worlds::world_fixture::verify(&runner, seed, &fixture, allow_partial)?;
    match &verification.divergence {
        None => println!(
            "records verify (two replays agree at all {} steps)",
            verification.steps
        ),
        Some(divergence) => println!("records diverge ({divergence})"),
    }
    println!(
        "header verdict: {}",
        header_verdict_line(&verification.first.verdict)
    );
    if verification.divergence.is_none()
        && verification.first.verdict == id_worlds::world_fixture::Verdict::Mismatch
    {
        println!("the two replays agree with each other but mismatch the fixture header");
    }
    if let Some(records) = &verification.first.records {
        let value: serde_json::Value =
            serde_json::from_str(records).context("the replayed records")?;
        println!("records: {}", serde_json::to_string_pretty(&value)?);
    }
    if let Some(view) = &verification.first.view {
        println!("view:\n{view}");
    }
    if let Some(divergence) = &verification.divergence {
        bail!("the two replays diverge: {divergence}");
    }
    if verification.first.verdict == id_worlds::world_fixture::Verdict::Mismatch {
        bail!("the replayed records differ from the fixture's");
    }
    Ok(())
}

/// Render a replay's verdict against the fixture header exactly as
/// `replay_fixture` renders it (#1539).
#[cfg(feature = "sandbox-exec")]
fn header_verdict_line(verdict: &id_worlds::world_fixture::Verdict) -> String {
    use id_worlds::world_fixture::Verdict;
    match verdict {
        Verdict::Match => "records match".to_owned(),
        Verdict::Mismatch => "records differ".to_owned(),
        Verdict::NotCompared(reason) => format!("records not compared ({reason})"),
    }
}

/// Read a file no larger than `limit` bytes.
#[cfg(feature = "sandbox-exec")]
fn read_bounded(path: &std::path::Path, limit: u64, what: &str) -> Result<Vec<u8>> {
    let metadata =
        std::fs::metadata(path).with_context(|| format!("read {what} {}", path.display()))?;
    anyhow::ensure!(metadata.len() <= limit, "{what} exceeds {limit} bytes");
    std::fs::read(path).with_context(|| format!("read {what} {}", path.display()))
}

/// Drive a module through the calls `id world measure` reports on and return
/// the JSON report.
///
/// # Errors
///
/// A module that fails to compile, a malformed `--input`, or a call that traps.
#[cfg(feature = "sandbox-exec")]
fn measure_module(
    wasm: &[u8],
    seed: u64,
    inputs: &[String],
    viewport: Option<(u16, u16)>,
) -> Result<serde_json::Value> {
    use id_worlds::sandbox::{GuestCall, Sandbox, SandboxLimits};

    let events = inputs
        .iter()
        .map(|hex| {
            id_worlds::world_session::decode_hex(hex)
                .with_context(|| format!("`{hex}` is not an even-length hex string"))
        })
        .collect::<Result<Vec<_>>>()?;
    let limits = SandboxLimits::default();
    let sandbox = Sandbox::compile(wasm, limits)?;
    let mut world = sandbox.instantiate(seed)?;
    world.view()?;
    if let Some((width, height)) = viewport {
        world.layout_at(width, height)?;
    }
    world.records()?;
    world.wants()?;
    world.snapshot()?;
    for event in &events {
        world.update(1, event)?;
        world.view()?;
    }

    let mut calls = serde_json::Map::new();
    let mut worst = (GuestCall::Init, 0);
    for (call, stats) in world.metrics().iter() {
        if stats.calls == 0 {
            continue;
        }
        if stats.fuel_max > worst.1 {
            worst = (call, stats.fuel_max);
        }
        calls.insert(
            call.name().to_owned(),
            serde_json::json!({
                "calls": stats.calls,
                "fuel_total": stats.fuel_total,
                "fuel_max": stats.fuel_max,
            }),
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let worst_percent = worst.1 as f64 * 100.0 / limits.fuel as f64;
    Ok(serde_json::json!({
        "module_bytes": wasm.len(),
        "fuel_limit": limits.fuel,
        "calls": calls,
        "worst_call": worst.0.name(),
        "worst_call_percent_of_limit": (worst_percent * 100.0).round() / 100.0,
    }))
}

/// An in-memory iroh-docs replica: enough to sync and verify records
/// without writing anything to disk.
struct Replica {
    router: iroh::protocol::Router,
    endpoint: Endpoint,
    docs: iroh_docs::protocol::Docs,
    blobs: iroh_blobs::api::Store,
}

impl Replica {
    /// Start a replica. With `dir`, the node identity, blob store and docs
    /// database live under it, so the replica survives between runs and only
    /// fetches what changed; without it everything is in memory.
    async fn start(dir: Option<&std::path::Path>, no_relay: bool) -> Result<Self> {
        use iroh::endpoint::{RelayMode, presets};
        use iroh_blobs::store::mem::MemStore;
        use iroh_gossip::net::Gossip;

        let (key, blobs, docs) = if let Some(dir) = dir {
            tokio::fs::create_dir_all(dir.join("blobs")).await?;
            tokio::fs::create_dir_all(dir.join("docs")).await?;
            let key_path = dir.join("node.key");
            let key = load_or_create_keypair(&key_path.to_string_lossy()).await?;
            let store = iroh_blobs::store::fs::FsStore::load(dir.join("blobs")).await?;
            let blobs: iroh_blobs::api::Store = store.into();
            (
                key,
                blobs,
                iroh_docs::protocol::Docs::persistent(dir.join("docs")),
            )
        } else {
            let blobs: iroh_blobs::api::Store = MemStore::new().into();
            (
                load_or_create_keypair(CLIENT_KEY_FILE).await?,
                blobs,
                iroh_docs::protocol::Docs::memory(),
            )
        };
        let endpoint = if no_relay {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .secret_key(key)
                .bind()
                .await?
        } else {
            id_core::connectivity::public_builder(
                id_core::connectivity::RelayPolicy::from_no_relay(no_relay),
            )
            .secret_key(key)
            .bind()
            .await?
        };
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let docs = docs
            .spawn(endpoint.clone(), blobs.clone(), gossip.clone())
            .await?;
        let router = iroh::protocol::Router::builder(endpoint.clone())
            .accept(iroh_docs::net::ALPN, docs.clone())
            .accept(
                iroh_blobs::ALPN,
                iroh_blobs::BlobsProtocol::new(&blobs, None),
            )
            .accept(iroh_gossip::net::GOSSIP_ALPN, gossip)
            .spawn();
        Ok(Self {
            router,
            endpoint,
            docs,
            blobs,
        })
    }

    async fn shutdown(self) {
        let _ = self.router.shutdown().await;
        self.endpoint.close().await;
    }
}

/// One bounded probe of an interactive local TTY, returning the bytes that
/// were typed while it ran so the pump can replay them in order, plus the
/// tier presenter the probe selected for the pump's TTY presentation.
///
/// F13.4 phases 3-4: when the probe ran, view frames are rendered through
/// the returned presenter instead of being printed as JSON. A piped or
/// scripted caller (no TTY) sends no probe bytes at all, gets no
/// presenter, and keeps the JSON-lines behavior exactly.
async fn terminal_probe(
    command_mode: bool,
) -> (Vec<u8>, Option<id_worlds::world_terminal::TierPresenter>) {
    if command_mode {
        return (Vec::new(), None);
    }
    match tokio::task::spawn_blocking(id_worlds::world_terminal::probe_local_tty).await {
        Ok(Some(outcome)) => {
            let replay = outcome.replay.clone();
            let presenter = id_worlds::world_terminal::TierPresenter::from_outcome(&outcome);
            (replay, Some(presenter))
        }
        Ok(None) | Err(_) => (Vec::new(), None),
    }
}

/// Render one server frame through the TTY tier presenter when it is a
/// view carrying a screen or text surface (F13.4). Returns `None` for
/// every other frame — those keep the JSON-lines presentation — and
/// `Some("")` for a view the presenter renders as no change. Form,
/// scene, audio and widget views keep the JSON-lines presentation:
/// the pump has no form collector, no scene renderer, no audio
/// player and no widget presenter.
fn render_view_frame(
    presenter: &mut id_worlds::world_terminal::TierPresenter,
    body: &[u8],
) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    if value["type"] != "view" {
        return None;
    }
    let surface = value.get("surface")?;
    match serde_json::from_value::<id_worlds::world_presentation::WorldSurface>(surface.clone())
        .ok()?
    {
        id_worlds::world_presentation::WorldSurface::Screen(screen) => {
            Some(presenter.render_screen(&screen))
        }
        id_worlds::world_presentation::WorldSurface::Text(text) => {
            let rendered = text.render_text();
            let lines: Vec<String> = if rendered.is_empty() {
                Vec::new()
            } else {
                rendered.lines().map(str::to_owned).collect()
            };
            Some(presenter.render_lines(&lines))
        }
        id_worlds::world_presentation::WorldSurface::Form(_) => None,
        id_worlds::world_presentation::WorldSurface::Scene(_) => None,
        id_worlds::world_presentation::WorldSurface::Audio(_) => None,
        id_worlds::world_presentation::WorldSurface::Widget(_) => None,
        id_worlds::world_presentation::WorldSurface::Media(_) => None,
        id_worlds::world_presentation::WorldSurface::Semantic(semantic) => {
            let rendered = semantic.text_projection();
            let lines: Vec<String> = if rendered.is_empty() {
                Vec::new()
            } else {
                rendered.lines().map(str::to_owned).collect()
            };
            Some(presenter.render_lines(&lines))
        }
    }
}

/// Stdin that yields bytes captured during the startup terminal probe first.
///
/// The probe runs before the line pump takes stdin, so keystrokes typed while
/// the terminal was answering are replayed here, in order, ahead of live input.
struct PreloadedStdin {
    preload: std::io::Cursor<Vec<u8>>,
    stdin: tokio::io::Stdin,
}

impl PreloadedStdin {
    fn new(preload: Vec<u8>) -> Self {
        Self {
            preload: std::io::Cursor::new(preload),
            stdin: tokio::io::stdin(),
        }
    }
}

impl tokio::io::AsyncRead for PreloadedStdin {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if (self.preload.position() as usize) < self.preload.get_ref().len() {
            let target = buffer.initialize_unfilled();
            return match std::io::Read::read(&mut self.preload, target) {
                Ok(read) => {
                    buffer.advance(read);
                    std::task::Poll::Ready(Ok(()))
                }
                Err(error) => std::task::Poll::Ready(Err(error)),
            };
        }
        std::pin::Pin::new(&mut self.stdin).poll_read(context, buffer)
    }
}

/// Print server frames as JSON lines while sending stdin lines as chat.
/// Local command responses go to stderr unless JSON transcript mode is enabled.
///
/// The transport is any byte stream carrying the length-prefixed envelope
/// (an iroh stream or an SSH exec channel); `first` is the join frame.
/// `replay` holds bytes captured by the optional startup terminal probe, which
/// are fed to the line reader before live stdin so typing order is preserved.
async fn pump<R, W>(
    mut recv: R,
    mut send: W,
    first: &str,
    command_mode: bool,
    json: bool,
    capability: &str,
    invitation_mode: bool,
    receipt: Option<(PathBuf, JoinReceipt)>,
    replay: Vec<u8>,
    presenter: Option<id_worlds::world_terminal::TierPresenter>,
) -> Result<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin,
{
    write_frame_to(&mut send, first.as_bytes()).await?;
    // Set once the reader has printed at least one server frame. The
    // stdin-EOF arm below reads it: EOF before the first frame must
    // not end the pump (see that arm); EOF after frames is the
    // scripted client's normal leave.
    let frames_printed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let frames_flag = frames_printed.clone();
    let first_frame = std::sync::Arc::new(tokio::sync::Notify::new());
    let reader_first_frame = first_frame.clone();
    let presenter = std::sync::Arc::new(std::sync::Mutex::new(presenter));
    let reader_presenter = presenter.clone();
    let mut reader = tokio::spawn(async move {
        let mut receipt = receipt;
        while let Some(body) = read_frame_from(&mut recv).await? {
            if invitation_mode && is_invitation_join_refusal(&body) {
                eprintln!("{INVITATION_REFUSAL}");
                anyhow::bail!("invitation refused; no access was granted");
            }
            if let Some((path, receipt_data)) = receipt.take() {
                let frame: serde_json::Value = serde_json::from_slice(&body)
                    .context("parse the first world response before writing the join receipt")?;
                if frame["type"] == "snapshot" {
                    anyhow::ensure!(
                        frame["snapshot"]["world_id"] == receipt_data.world,
                        "world snapshot does not match the invitation; no join receipt was written"
                    );
                    write_join_receipt(&path, &receipt_data)?;
                } else if frame["type"] == "error" {
                    anyhow::bail!("world refused the invitation; no join receipt was written");
                } else {
                    receipt = Some((path, receipt_data));
                }
            }
            let rendered = {
                let mut guard = reader_presenter
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard
                    .as_mut()
                    .and_then(|presenter| render_view_frame(presenter, &body))
            };
            match rendered {
                Some(text) => {
                    if !text.is_empty() {
                        use std::io::Write as _;
                        let mut out = std::io::stdout().lock();
                        let _ = out.write_all(text.as_bytes());
                        let _ = out.flush();
                    }
                }
                None => println!("{}", String::from_utf8_lossy(&body)),
            }
            if receipt.is_none() && !frames_flag.swap(true, std::sync::atomic::Ordering::SeqCst) {
                reader_first_frame.notify_one();
            }
        }
        anyhow::Ok(())
    });
    let mut lines = BufReader::new(PreloadedStdin::new(replay)).lines();
    // EOF before admission waits for the reader's first successfully printed
    // frame (and any receipt write). A retained notification avoids a race
    // between observing EOF and the reader completing that first frame.
    let mut eof_before_first_frame = false;
    let result = loop {
        tokio::select! {
            line = lines.next_line(), if !eof_before_first_frame => match line? {
                Some(line) => {
                    let line = line.trim();
                    if line.is_empty() { continue; }
                    let action = if command_mode {
                        pump_command(line, capability)
                    } else {
                        pump_plain(line)
                    };
                    let frame = match action {
                        PumpLine::Send(frame) => frame,
                        PumpLine::Say { level, message } => {
                            if json {
                                println!("{}", local_transcript_record(level, &message));
                            } else {
                                eprintln!("{message}");
                            }
                            continue;
                        }
                        PumpLine::Quit => break Ok(()),
                    };
                    if let Err(e) = write_frame_to(&mut send, frame.to_string().as_bytes()).await {
                        break Err(e);
                    }
                }
                // Stdin EOF ends the session: a scripted client leaves by
                // closing stdin (interactive users have Ctrl-C). Keeping
                // the pump alive past EOF hung every scripted join until
                // the server happened to close the connection first.
                // EOF before the first frame must not abort an in-flight
                // snapshot/receipt or refusal. Wait for the reader to finish
                // the first frame or fail, rather than waiting indefinitely
                // for a successfully joined host to close its live stream.
                None => {
                    if frames_printed.load(std::sync::atomic::Ordering::SeqCst) {
                        break Ok(());
                    }
                    eof_before_first_frame = true;
                    continue;
                }
            },
            ended = &mut reader => {
                break ended.context("reader task")?;
            }
            _ = first_frame.notified(), if eof_before_first_frame => break Ok(()),
            _ = tokio::signal::ctrl_c() => break Ok(()),
        }
    };
    reader.abort();
    // Restore presenter modes (synchronized output) on every exit path.
    let restore = {
        let mut guard = presenter
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.as_mut().map_or_else(
            String::new,
            id_worlds::world_terminal::TierPresenter::finish,
        )
    };
    if !restore.is_empty() {
        use std::io::Write as _;
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(restore.as_bytes());
        let _ = out.flush();
    }
    result
}

const INVITATION_REFUSAL: &str = "Invitation refused: it may name another world or be expired or revoked; check the invitation and ask the host for a fresh one.";

#[derive(serde::Serialize)]
struct JoinReceipt {
    node: String,
    world: String,
    publisher: String,
    module_hash: String,
    release_identity: String,
    command: String,
}

fn receipt_for_invitation(invitation: &invitation::WorldInvitation) -> JoinReceipt {
    JoinReceipt {
        node: invitation.node.clone(),
        world: invitation.world.clone(),
        publisher: invitation.publisher.clone(),
        module_hash: invitation.module_hash.clone(),
        release_identity: invitation.release_identity.clone(),
        command: "id world join --invitation".to_owned(),
    }
}

fn write_join_receipt(path: &std::path::Path, receipt: &JoinReceipt) -> Result<()> {
    use std::fs::OpenOptions;
    use std::io::Write as _;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt as _;

    let bytes = serde_json::to_vec_pretty(receipt)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("create join receipt {}", path.display()))?;
    file.write_all(&bytes)
        .with_context(|| format!("write join receipt {}", path.display()))?;
    file.write_all(b"\n")
        .with_context(|| format!("finish join receipt {}", path.display()))
}

fn is_invitation_join_refusal(body: &[u8]) -> bool {
    let Ok(frame) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    frame["type"] == "error" && frame["message"] == "join denied"
}

fn invitation_matches_release(
    invitation: &invitation::WorldInvitation,
    release: &join::JoinModule,
) -> bool {
    release.module_hash == invitation.module_hash
        && release.release_identity.as_deref() == Some(invitation.release_identity.as_str())
        && release.publisher.as_deref() == Some(invitation.publisher.as_str())
}

fn check_invitation_world(
    invitation: &invitation::WorldInvitation,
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

/// Check a transcript against the shell contract, returning a summary.
///
/// # Errors
///
/// Fails on an unreadable transcript, or with every violation listed.
fn check_contract(text: &str) -> Result<String> {
    let contract =
        id_worlds::shell_contract::ShellContract::embedded().map_err(anyhow::Error::msg)?;
    let violations = id_worlds::shell_contract::check_transcript(contract, text)?;
    let frames = text.lines().filter(|line| !line.trim().is_empty()).count();
    if violations.is_empty() {
        return Ok(format!(
            "{frames} frames conform to shell contract v{}.{}",
            contract.version, contract.revision
        ));
    }
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    bail!(
        "{} of {frames} frames violate shell contract v{}.{}:\n{}",
        violations.len(),
        contract.version,
        contract.revision,
        listed.join("\n")
    )
}

/// Run a conformance-suite manifest: every shell's capability
/// statement validated, every recorded session checked, in one
/// pass. Returns the per-shell report.
///
/// # Errors
///
/// Fails on an unreadable or invalid manifest, or with the full
/// report as the error when any shell fails the suite.
fn check_suite_file(path: &std::path::Path, json_report: bool) -> Result<String> {
    use id_worlds::shell_contract::{
        PublicShellSuite, SessionSource, ShellSuite, SuiteEntry, check_suite,
    };
    let manifest_bytes =
        std::fs::read(path).with_context(|| format!("read suite manifest {}", path.display()))?;
    let text = std::str::from_utf8(&manifest_bytes)
        .with_context(|| format!("suite manifest {} is not UTF-8", path.display()))?;
    let manifest_value: serde_json::Value =
        id_core::json_unique::from_slice_without_duplicate_keys(&manifest_bytes)
            .context("parse suite manifest for report")?;
    let contract =
        id_worlds::shell_contract::ShellContract::embedded().map_err(anyhow::Error::msg)?;
    let (suite, profile) = if manifest_value["suite"] == "id-shell-conformance-suite" {
        let public = PublicShellSuite::parse(&text, contract).map_err(anyhow::Error::msg)?;
        (public.as_shell_suite(), "strict-public/v1")
    } else {
        (
            ShellSuite::parse(&text).map_err(anyhow::Error::msg)?,
            "legacy",
        )
    };
    let base = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let workflow_evidence_report = if profile == "strict-public/v1" {
        let relative = manifest_value["workflow_evidence"]
            .as_str()
            .context("strict public suite has no workflow_evidence path")?;
        let evidence_bytes = std::fs::read(base.join(relative))
            .with_context(|| format!("read workflow evidence {relative}"))?;
        let evidence_text = std::str::from_utf8(&evidence_bytes)
            .with_context(|| format!("workflow evidence {relative} is not UTF-8"))?;
        let evidence = id_worlds::shell_contract::PublicWorkflowEvidence::parse(evidence_text)
            .map_err(anyhow::Error::msg)?;
        Some(serde_json::json!({
            "path": relative,
            "digest": {"algorithm": "blake3", "value": blake3::hash(&evidence_bytes).to_hex().to_string()},
            "checks": evidence.cases.iter().map(|case| serde_json::json!({
                "id": case.id,
                "outcome": "unverified",
                "expected": case.expected,
                "evidence": case.evidence,
            })).collect::<Vec<_>>(),
        }))
    } else {
        None
    };
    let loaded: Vec<Option<Result<Vec<u8>, String>>> = suite
        .shells
        .iter()
        .map(|shell| {
            shell.session.as_ref().map(|relative| {
                let full = base.join(relative);
                std::fs::read(&full).map_err(|error| format!("read {}: {error}", full.display()))
            })
        })
        .collect();
    let transcript_texts: Vec<Option<Result<String, String>>> = loaded
        .iter()
        .map(|loaded| {
            loaded.as_ref().map(|loaded| match loaded {
                Ok(bytes) => std::str::from_utf8(bytes)
                    .map(str::to_owned)
                    .map_err(|error| format!("transcript is not UTF-8: {error}")),
                Err(error) => Err(error.clone()),
            })
        })
        .collect();
    let entries: Vec<SuiteEntry<'_>> = suite
        .shells
        .iter()
        .zip(&transcript_texts)
        .map(|(shell, loaded)| SuiteEntry {
            name: &shell.name,
            statement: shell.statement.as_ref(),
            session: match loaded {
                None => SessionSource::Unrecorded,
                Some(Ok(text)) => SessionSource::Recorded(text),
                Some(Err(why)) => SessionSource::Unreadable(why),
            },
        })
        .collect();
    let verdicts = check_suite(contract, &entries);
    let mut lines = Vec::new();
    let mut failed = 0_usize;
    let mut recorded = 0_usize;
    for verdict in &verdicts {
        if verdict.recorded {
            recorded += 1;
        }
        if verdict.passed() {
            if verdict.recorded {
                lines.push(format!(
                    "{}: PASS ({} frames, recorded session)",
                    verdict.name, verdict.frames
                ));
            } else {
                lines.push(format!(
                    "{}: UNRECORDED (capability statement ok, no recorded session yet)",
                    verdict.name
                ));
            }
        } else {
            failed += 1;
            lines.push(format!("{}: FAIL", verdict.name));
            for failure in &verdict.failures {
                lines.push(format!("  {failure}"));
            }
        }
    }
    lines.push(format!(
        "suite: {} of {} shells pass, {recorded} recorded session(s) checked against shell contract v{}.{}",
        verdicts.len() - failed,
        verdicts.len(),
        contract.version,
        contract.revision
    ));
    if json_report {
        let contract_json = id_worlds::shell_contract::SHELL_CONTRACT_JSON;
        let contract_value: serde_json::Value = serde_json::from_str(contract_json)
            .context("parse embedded shell contract for report")?;
        let contract_digest = blake3::hash(contract_json.as_bytes()).to_hex().to_string();
        let source_hash = {
            let mut hasher = blake3::Hasher::new();
            hasher.update(include_bytes!("world.rs"));
            hasher.update(include_bytes!("../../../id-worlds/src/shell_contract.rs"));
            hasher.finalize().to_hex().to_string()
        };
        let shells = suite
            .shells
            .iter()
            .zip(&loaded)
            .zip(&verdicts)
            .map(|((shell, session), verdict)| {
                let manifest_shell = manifest_value["shells"]
                    .as_array()
                    .and_then(|entries| entries.iter().find(|entry| entry["name"] == shell.name));
                let session_evidence = match (&shell.session, session) {
                    (Some(path), Some(Ok(bytes))) => serde_json::json!({
                        "kind": "recorded-session",
                        "path": path,
                        "blake3": blake3::hash(bytes).to_hex().to_string(),
                    }),
                    (Some(path), Some(Err(error))) => serde_json::json!({
                        "kind": "recorded-session",
                        "path": path,
                        "read_error": error,
                    }),
                    _ => serde_json::Value::Null,
                };
                serde_json::json!({
                    "name": shell.name,
                    "artifact": manifest_shell.map(|entry| entry["artifact"].clone()).unwrap_or(serde_json::Value::Null),
                    "target": manifest_shell.map(|entry| entry["target"].clone()).unwrap_or(serde_json::Value::Null),
                    "statement": manifest_shell.map(|entry| entry["statement"].clone()).unwrap_or(serde_json::Value::Null),
                    "exclusions": manifest_shell.map(|entry| entry["exclusions"].clone()).unwrap_or(serde_json::Value::Null),
                    "evidence": session_evidence,
                    "checks": [{
                        "id": "capability-statement-and-session",
                        "outcome": if !verdict.passed() { "fail" } else if verdict.recorded { "pass" } else { "unrecorded" },
                        "recorded": verdict.recorded,
                        "frames": verdict.frames,
                        "failures": verdict.failures,
                    }],
                })
            })
            .collect::<Vec<_>>();
        let mut report = serde_json::json!({
            "schema": "id-shell-conformance-report",
            "schema_version": 1,
            "profile": profile,
            "kit": {
                "name": "id-world-contract-checker",
                "version": env!("CARGO_PKG_VERSION"),
                "source_digest": {"algorithm": "blake3", "value": source_hash},
            },
            "contract": {
                "name": contract_value["contract"],
                "version": contract_value["version"],
                "revision": contract_value["revision"],
                "digest": {"algorithm": "blake3", "value": contract_digest},
            },
            "manifest": {
                "path": path.file_name().and_then(|name| name.to_str()).unwrap_or("suite.json"),
                "digest": {"algorithm": "blake3", "value": blake3::hash(&manifest_bytes).to_hex().to_string()},
            },
            "checks": shells,
            "passed": failed == 0 && recorded == suite.shells.len(),
        });
        if let Some(workflow_evidence) = workflow_evidence_report {
            report["workflow_evidence"] = workflow_evidence;
        }
        return serde_json::to_string_pretty(&report).context("serialize conformance report");
    }
    let report = lines.join("\n");
    if failed > 0 {
        bail!("{report}");
    }
    Ok(report)
}

/// What one stdin line does in the `id world join` pump.
#[derive(Debug, PartialEq, Eq)]
enum PumpLine {
    /// Send this session frame.
    Send(serde_json::Value),
    /// Answer the user locally; nothing is sent.
    Say {
        level: &'static str,
        message: String,
    },
    /// End the session.
    Quit,
}

const PUMP_HELP: &str = "Commands: a line is chat; /input <hex>, /records [prefix], /stats, /caps, /logs, /anchor <target> [type], /anchor confirm <n>, /anchor list, /talk <target>, /anchors <target>, /resolve <thread> [into <target>], /queue, /flush, /help, /quit. Server frames print to stdout as JSON lines.";

/// Stable JSONL record for a response that the join client handles locally.
fn local_transcript_record(level: &str, message: &str) -> serde_json::Value {
    serde_json::json!({"type": "local", "level": level, "message": message})
}

/// Map one line of the shared grammar ([`id_worlds::world_line`]) to what the
/// pump does. Every frame it sends is in the shell contract's joined phase;
/// the commands that need the host's own store (`/documents`) or that the
/// pump already does (`/logs`) are answered locally.
fn pump_command(line: &str, capability: &str) -> PumpLine {
    use id_worlds::world_line::{WorldLine, parse_line};
    let Some(action) = parse_line(line) else {
        return PumpLine::Quit;
    };
    PumpLine::Send(match action {
        WorldLine::Chat(text) => serde_json::json!({"type": "chat", "text": text}),
        WorldLine::Input(hex) => serde_json::json!({"type": "input", "data_hex": hex}),
        WorldLine::Records { prefix } => serde_json::json!({
            "type": "records", "capability": capability, "prefix": prefix, "after": null
        }),
        WorldLine::Stats => serde_json::json!({"type": "info", "capability": capability}),
        WorldLine::Caps => serde_json::json!({"type": "caps", "capability": capability}),
        WorldLine::Documents { .. } | WorldLine::Document(_) => {
            return PumpLine::Say {
                level: "error",
                message: "documents are read from the host's own store over SSH (`ssh cmd:<world>@host`); `id world join` has no document reader".to_owned(),
            };
        }
        WorldLine::Logs { .. } => {
            return PumpLine::Say {
                level: "info",
                message: "events already print live here as JSON lines; use `id world logs` for a bounded tail".to_owned(),
            };
        }
        WorldLine::Anchor { .. }
        | WorldLine::AnchorConfirm { .. }
        | WorldLine::AnchorList
        | WorldLine::Talk { .. }
        | WorldLine::Anchors { .. }
        | WorldLine::Resolve { .. }
        | WorldLine::Queue
        | WorldLine::Flush => {
            // The flow verbs parse identically on every surface (#5873
            // section 3), but their operations (chat.anchor.v1, talk
            // bindings, the outbox) are not wired into the join pump yet;
            // say so rather than sending a frame the host cannot mean.
            return PumpLine::Say {
                level: "error",
                message: "that command is recognised, but its operation is not available in `id world join` yet".to_owned(),
            };
        }
        WorldLine::Help => {
            return PumpLine::Say {
                level: "info",
                message: PUMP_HELP.to_owned(),
            };
        }
        WorldLine::Quit => return PumpLine::Quit,
        WorldLine::Message(message) => {
            return PumpLine::Say {
                level: "error",
                message,
            };
        }
    })
}

/// Map the plain `id world join` input line, validating `/input` while
/// leaving every other line as chat.
fn pump_plain(line: &str) -> PumpLine {
    use id_worlds::world_line::{WorldLine, parse_line};

    if line != "/input" && !line.starts_with("/input ") {
        return PumpLine::Send(serde_json::json!({"type": "chat", "text": line}));
    }
    match parse_line(line) {
        Some(WorldLine::Input(hex)) => {
            PumpLine::Send(serde_json::json!({"type": "input", "data_hex": hex}))
        }
        Some(WorldLine::Message(message)) => PumpLine::Say {
            level: "error",
            message,
        },
        _ => PumpLine::Say {
            level: "info",
            message: "usage: /input <hex>".to_owned(),
        },
    }
}

/// The execution profile in the file at `path`, for `id world doctor`.
///
/// A duplicated key is refused rather than read as its last value
/// (#8794).
fn read_execution_profile(
    path: &std::path::Path,
) -> Result<id_caps::world_limits::WorldExecutionProfile> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("read execution profile {}", path.display()))?;
    id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
        .with_context(|| format!("parse execution profile {}", path.display()))
}

/// The presentation policy in the file at `path`, for
/// `id world presentation --set`. A duplicated key is refused rather
/// than read as its last value (#8794), and the policy is validated
/// here so an oversized one is refused before it is sent.
fn read_presentation_policy(
    path: &std::path::Path,
) -> Result<id_core::presentation_policy::PresentationPolicy> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("read presentation policy {}", path.display()))?;
    let policy: id_core::presentation_policy::PresentationPolicy =
        id_core::json_unique::from_slice_without_duplicate_keys(text.as_bytes())
            .with_context(|| format!("parse presentation policy {}", path.display()))?;
    policy
        .validate()
        .with_context(|| format!("invalid presentation policy {}", path.display()))?;
    Ok(policy)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    #[test]
    fn cli_accepts_one_complete_pasteable_invitation_for_join() {
        // Oracle: Clap accepts the invite envelope as the complete input,
        // without requiring the legacy node and capability arguments.
        let parsed = crate::cli::try_parse_on_big_stack([
            "id",
            "world",
            "join",
            "--invitation",
            "idworld:invite:v1:opaque",
            "--receipt",
            "receipt.json",
        ]);
        assert!(
            parsed.is_ok(),
            "invitation-only join should parse: {parsed:?}"
        );
        let Some(crate::cli::Command::World(command)) = parsed.unwrap().command else {
            panic!("invitation join parsed to a different command");
        };
        let crate::cli::WorldCommand::Join(args) = *command else {
            panic!("invitation join parsed to a different world command");
        };
        assert_eq!(
            args.receipt.as_deref(),
            Some(std::path::Path::new("receipt.json"))
        );
    }

    use super::manifest_apply::{ordered_steps, read_compile_sources, step_is_applied};
    use super::{
        INVITATION_REFUSAL, JoinReceipt, PumpLine, WorldClient, check_contract,
        check_invitation_world, check_journal_bytes, check_suite_file, invitation,
        invitation_matches_release, is_invitation_join_refusal, join, journal_backup,
        local_transcript_record, print_journal_check, pump_command, read_execution_profile,
        read_presentation_policy, receipt_for_invitation, render_view_frame, scaffold_world,
        world_list_plain_row, world_provenance, write_join_receipt,
    };

    #[test]
    fn join_receipt_requires_snapshot_not_replay() {
        // Oracle: --after replaces the admission snapshot with replay frames;
        // a snapshot receipt cannot be requested for that mode.
        assert!(
            crate::cli::try_parse_on_big_stack([
                "id",
                "world",
                "join",
                "--invitation",
                "opaque",
                "--receipt",
                "receipt.json",
                "--after",
                "0",
            ])
            .is_err()
        );
    }

    #[test]
    fn a_second_cli_client_can_select_the_invitation_without_node_or_capability_args() {
        let parsed = crate::cli::try_parse_on_big_stack([
            "id",
            "world",
            "join",
            "--invitation",
            "idworld:invite:v1:opaque",
        ])
        .unwrap();
        let Some(crate::cli::Command::World(command)) = parsed.command else {
            panic!("world invitation parsed to a different command");
        };
        let crate::cli::WorldCommand::Join(args) = *command else {
            panic!("world invitation parsed to a different world command");
        };
        assert_eq!(args.invitation.as_deref(), Some("idworld:invite:v1:opaque"));
        assert!(args.node.is_none());
        assert!(args.capability.is_none());
        assert!(!format!("{args:?}").contains("opaque"));

        let host_node = "11".repeat(32);
        let legacy = crate::cli::try_parse_on_big_stack([
            "id",
            "world",
            "join",
            host_node.as_str(),
            "--capability",
            "capability-secret",
        ])
        .unwrap();
        let Some(crate::cli::Command::World(command)) = legacy.command else {
            panic!("legacy join parsed to a different command");
        };
        let crate::cli::WorldCommand::Join(args) = *command else {
            panic!("legacy join parsed to a different world command");
        };
        assert_eq!(args.node.as_deref(), Some(host_node.as_str()));
        assert!(!format!("{args:?}").contains("capability-secret"));
    }

    #[test]
    fn invitation_join_checks_the_signed_publisher_and_gives_a_non_oracular_refusal() {
        let invitation = super::invitation::WorldInvitation::new(
            "11".repeat(32),
            "arena".to_owned(),
            "test-capability-not-a-secret".to_owned(),
            "22".repeat(32),
            "33".repeat(32),
            "44".repeat(32),
        )
        .unwrap();
        assert!(check_invitation_world(&invitation, Some("arena")).is_ok());
        assert!(check_invitation_world(&invitation, Some("other-world")).is_err());
        let release = super::join::JoinModule {
            module_hash: invitation.module_hash.clone(),
            release_identity: Some(invitation.release_identity.clone()),
            publisher: Some(invitation.publisher.clone()),
        };
        assert!(invitation_matches_release(&invitation, &release));

        let other_publisher = super::join::JoinModule {
            publisher: Some("55".repeat(32)),
            ..release.clone()
        };
        assert!(!invitation_matches_release(&invitation, &other_publisher));

        assert!(is_invitation_join_refusal(
            br#"{"type":"error","message":"join denied"}"#
        ));
        assert!(!is_invitation_join_refusal(
            br#"{"type":"snapshot","world_id":"arena"}"#
        ));
        assert!(INVITATION_REFUSAL.contains("another world"));
        assert!(INVITATION_REFUSAL.contains("expired"));
        assert!(INVITATION_REFUSAL.contains("revoked"));
    }

    #[test]
    #[cfg(unix)]
    fn join_receipt_is_release_bound_private_create_only_and_redacted() {
        // Oracle: the receipt names the joined release and command, never the
        // bearer capability; a selected receipt path is private and cannot be
        // overwritten by a later run.
        use std::os::unix::fs::PermissionsExt as _;

        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("join-receipt.json");
        let invitation = invitation::WorldInvitation::new(
            "11".repeat(32),
            "arena".to_owned(),
            "test-capability-not-a-secret".to_owned(),
            "22".repeat(32),
            "33".repeat(32),
            "44".repeat(32),
        )
        .unwrap();
        let receipt = receipt_for_invitation(&invitation);
        write_join_receipt(&path, &receipt).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(parsed["world"], "arena");
        assert_eq!(parsed["publisher"], "44".repeat(32));
        assert_eq!(parsed["module_hash"], "22".repeat(32));
        assert_eq!(parsed["release_identity"], "33".repeat(32));
        assert_eq!(parsed["command"], "id world join --invitation");
        assert!(!saved.contains(&invitation.capability));
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(write_join_receipt(&path, &receipt).is_err());
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires ID_CLI_BIN pointing to the built normal id executable"]
    async fn pasted_invitation_normal_cli_receipt() {
        use std::{collections::BTreeSet, process::Stdio, time::Duration};

        use ed25519_dalek::SigningKey;
        use id_worlds::program_bundle::{
            CapabilityReleaseInputs, ProgramSpec, export_with_capability_release,
        };
        use iroh::{
            Endpoint,
            endpoint::{RelayMode, presets},
            protocol::Router,
        };
        use iroh_blobs::store::mem::MemStore;

        // Oracle: the normal executable must verify the signed counter release,
        // admit the pasted invitation and create exactly the release-bound,
        // bearer-free private receipt. Closed stdin is a bounded one-shot join,
        // not permission to exit before admission or hang after the snapshot.
        let binary = std::fs::canonicalize(std::env::var("ID_CLI_BIN").unwrap()).unwrap();
        let publisher_key = SigningKey::from_bytes(&[7; 32]);
        let bundle = export_with_capability_release(
            include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec(),
            ProgramSpec {
                name: "counter",
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &publisher_key,
        )
        .unwrap();
        let service = id_worlds::world_session::WorldService::new(
            id_worlds::world::WorldHandle::spawn(
                id_worlds::world::WorldCore::new("arena", Default::default()).unwrap(),
            ),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into())
        .with_module_trust_keys(vec![publisher_key.verifying_key().to_bytes()]);
        service
            .install_bundle(Some("admin"), &bundle.to_bytes(), 1)
            .await
            .unwrap();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = endpoint.bound_sockets()[0].to_string();
        let node = endpoint.id().to_string();
        let router = Router::builder(endpoint.clone())
            .accept(
                id_worlds::world_net::WORLD_ALPN,
                id_worlds::world_net::WorldProtocol::new(
                    id_worlds::world_hub::WorldHub::single_named("arena", service),
                ),
            )
            .spawn();
        let home = tempfile::tempdir().unwrap();
        let receipt_path = std::env::var_os("ID_CLI_RECEIPT_PATH")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.path().join("receipt.json"));
        let mut expected_receipt = None;
        for overwrite in [false, true] {
            // Exercise the normal host-side share entry point too. Its output
            // intentionally contains a bearer: capture it privately, never log it.
            let issued = tokio::process::Command::new(&binary)
                .current_dir(home.path())
                .args([
                    "world",
                    "invite",
                    &node,
                    "--admin-token",
                    "admin",
                    "--name",
                    "friend",
                    "--world",
                    "arena",
                    "--share",
                    "--addr",
                    &addr,
                    "--no-relay",
                ])
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output();
            let issued = tokio::time::timeout(Duration::from_secs(30), issued)
                .await
                .unwrap()
                .unwrap();
            // Keep failure diagnostics useful without publishing any long
            // bearer-like token from the host-side command's private capture.
            let issuer_error = String::from_utf8_lossy(&issued.stderr)
                .split_whitespace()
                .map(|word| if word.len() > 48 { "<redacted>" } else { word })
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                issued.status.success(),
                "normal share command failed: {issuer_error}"
            );
            let issued_text = String::from_utf8(issued.stdout).unwrap();
            let paste = issued_text
                .lines()
                .find(|line| line.starts_with("idworld:invite:v1:"))
                .unwrap();
            let invitation = invitation::WorldInvitation::decode(paste).unwrap();
            assert_eq!(invitation.publisher, bundle.manifest().author);
            assert_eq!(invitation.module_hash, bundle.manifest().content_hash);
            assert_eq!(
                invitation.release_identity,
                id_worlds::program_bundle::release_manifest_identity(&bundle.record().manifest)
            );
            let output = tokio::process::Command::new(&binary)
                .current_dir(home.path())
                .args(["world", "join", "--invitation", paste, "--receipt"])
                .arg(&receipt_path)
                .args(["--addr", &addr, "--no-relay", "--command-mode", "--json"])
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output();
            let output = tokio::time::timeout(Duration::from_secs(30), output)
                .await
                .expect("normal CLI must finish after the admission snapshot")
                .unwrap();
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            let bytes = std::fs::read(&receipt_path).unwrap();
            let receipt = String::from_utf8(bytes.clone()).unwrap();
            for captured in [&stdout, &stderr, &receipt] {
                assert!(
                    !captured.contains(paste),
                    "captured output leaked invitation"
                );
                assert!(
                    !captured.contains(&invitation.capability),
                    "captured output leaked capability"
                );
            }
            if overwrite {
                assert!(!output.status.success(), "existing receipt must be refused");
                assert_eq!(Some(bytes), expected_receipt);
                assert!(stderr.contains("create join receipt"));
            } else {
                assert!(output.status.success(), "normal pasted join failed");
                let frames: Vec<serde_json::Value> = stdout
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect();
                assert!(
                    frames.iter().any(|frame| frame["type"] == "snapshot"
                        && frame["snapshot"]["world_id"] == "arena")
                );
                assert!(stderr.contains(&format!(
                    "Invitation verified for world arena and publisher {}",
                    invitation.publisher
                )));
                let value: serde_json::Value = serde_json::from_str(&receipt).unwrap();
                assert_eq!(
                    value,
                    serde_json::json!({
                        "node": node, "world": "arena", "publisher": invitation.publisher,
                        "module_hash": invitation.module_hash,
                        "release_identity": invitation.release_identity,
                        "command": "id world join --invitation",
                    })
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    assert_eq!(
                        std::fs::metadata(&receipt_path)
                            .unwrap()
                            .permissions()
                            .mode()
                            & 0o777,
                        0o600
                    );
                }
                expected_receipt = Some(bytes);
            }
        }
        eprintln!(
            "normal id CLI signed counter receipt: direct loopback; relay disabled; private create-only; bearer-free"
        );
        router.shutdown().await.unwrap();
        endpoint.close().await;
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_second_clean_client_joins_the_named_signed_world_from_the_invitation() {
        use std::{collections::BTreeSet, time::Duration};

        use ed25519_dalek::SigningKey;
        use id_worlds::program_bundle::{
            CapabilityReleaseInputs, ProgramSpec, export_with_capability_release,
        };
        use iroh::{
            Endpoint, EndpointAddr, TransportAddr,
            endpoint::{RelayMode, presets},
            protocol::Router,
        };
        use iroh_blobs::store::mem::MemStore;

        let publisher_key = SigningKey::from_bytes(&[7; 32]);
        let bundle = export_with_capability_release(
            include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec(),
            ProgramSpec {
                name: "counter",
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &publisher_key,
        )
        .unwrap();
        let world = id_worlds::world::WorldHandle::spawn(
            id_worlds::world::WorldCore::new("arena", id_worlds::world::WorldLimits::default())
                .unwrap(),
        );
        let service = id_worlds::world_session::WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![publisher_key.verifying_key().to_bytes()]);
        service
            .install_bundle(Some("admin"), &bundle.to_bytes(), 1)
            .await
            .unwrap();

        let server_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let loopback = server_endpoint.bound_sockets()[0];
        let host = EndpointAddr::from_parts(server_endpoint.id(), [TransportAddr::Ip(loopback)]);
        let router = Router::builder(server_endpoint.clone())
            .accept(
                id_worlds::world_net::WORLD_ALPN,
                id_worlds::world_net::WorldProtocol::new(
                    id_worlds::world_hub::WorldHub::single_named("arena", service.clone()),
                ),
            )
            .spawn();

        let issuer_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut issuer = WorldClient::connect(&issuer_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let capability = issuer
            .invite_with_role("admin", "friend", Some(600), Some(1), None)
            .await
            .unwrap();
        issuer.close();
        issuer_endpoint.close().await;

        let verifier_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut verifier = WorldClient::connect(&verifier_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let release = join::verified_module(&mut verifier, &capability)
            .await
            .unwrap()
            .unwrap();
        let invitation = invitation::WorldInvitation::new(
            server_endpoint.id().to_string(),
            "arena".to_owned(),
            capability.clone(),
            release.module_hash,
            release.release_identity.unwrap(),
            release.publisher.unwrap(),
        )
        .unwrap();
        let paste = invitation.encode().unwrap();
        let parsed = invitation::WorldInvitation::decode(&paste).unwrap();
        verifier.close();
        verifier_endpoint.close().await;

        // Keep one independent client connected as the observer while the
        // invitation-only client disconnects and rejoins with a fresh token.
        let observer_issuer_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut observer_issuer = WorldClient::connect(&observer_issuer_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let observer_capability = observer_issuer
            .invite_with_role("admin", "observer", Some(600), Some(1), None)
            .await
            .unwrap();
        observer_issuer.close();
        observer_issuer_endpoint.close().await;
        let observer_invitation = invitation::WorldInvitation::new(
            parsed.node.clone(),
            parsed.world.clone(),
            observer_capability.clone(),
            parsed.module_hash.clone(),
            parsed.release_identity.clone(),
            parsed.publisher.clone(),
        )
        .unwrap();

        // This endpoint has no issuer session and receives only the pasted
        // payload. It verifies the signed publisher and joins the named world.
        let second_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut second = WorldClient::connect(&second_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some(&parsed.world));
        let verified = join::verified_module(&mut second, &parsed.capability)
            .await
            .unwrap()
            .unwrap();
        assert!(invitation_matches_release(&parsed, &verified));
        second
            .send_json(&join::join_frame(&parsed.capability, None, Some(&verified)))
            .await
            .unwrap();
        let snapshot = second.recv_json().await.unwrap().unwrap();
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["snapshot"]["world_id"], "arena");

        let observer_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut observer = WorldClient::connect(&observer_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let observer_release = join::verified_module(&mut observer, &observer_capability)
            .await
            .unwrap()
            .unwrap();
        assert!(invitation_matches_release(
            &observer_invitation,
            &observer_release
        ));
        observer
            .send_json(&join::join_frame(
                &observer_capability,
                None,
                Some(&observer_release),
            ))
            .await
            .unwrap();
        assert_eq!(
            observer.recv_json().await.unwrap().unwrap()["type"],
            "snapshot"
        );
        let initial_second_view = second.recv_json().await.unwrap().unwrap();
        let initial_observer_view = observer.recv_json().await.unwrap().unwrap();
        assert!(
            initial_second_view["data"]
                .as_str()
                .unwrap()
                .contains("count=0")
        );
        assert!(
            initial_observer_view["data"]
                .as_str()
                .unwrap()
                .contains("count=0")
        );

        // The counter app treats `inc` as one visible edit. Both independent
        // clients observe the host-committed event and the same rendered state.
        second
            .send_json(&serde_json::json!({ "type": "input", "data_hex": "696e63" }))
            .await
            .unwrap();
        let second_event = loop {
            let frame = second.recv_json().await.unwrap().unwrap();
            if frame["type"] == "event" && frame["event"]["kind"]["kind"] == "input" {
                break frame;
            }
        };
        let second_view = second.recv_json().await.unwrap().unwrap();
        let observer_event = loop {
            let frame = observer.recv_json().await.unwrap().unwrap();
            if frame["type"] == "event" && frame["event"]["kind"]["kind"] == "input" {
                break frame;
            }
        };
        let observer_view = observer.recv_json().await.unwrap().unwrap();
        assert_eq!(
            second_event["event"]["sequence"],
            observer_event["event"]["sequence"]
        );
        assert_eq!(
            second_event["event"]["kind"]["data"],
            serde_json::json!([105, 110, 99])
        );
        assert!(second_view["data"].as_str().unwrap().contains("count=1"));
        assert!(observer_view["data"].as_str().unwrap().contains("count=1"));
        let journal = service
            .world()
            .events_after(
                id_worlds::world::JoinCapability::from_wire(observer_capability.clone()),
                0,
            )
            .await
            .unwrap();
        assert!(journal.events.iter().any(|event| {
            event.sequence == second_event["event"]["sequence"].as_u64().unwrap()
                && matches!(
                    &event.kind,
                    id_worlds::world::WorldEventKind::Input(bytes) if bytes == b"inc"
                )
        }));

        // A new invitation admits the disconnected client again, and the
        // current app snapshot still renders the same committed edit.
        second.close();
        second_endpoint.close().await;
        let reconnect_issuer_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut reconnect_issuer = WorldClient::connect(&reconnect_issuer_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let reconnect_capability = reconnect_issuer
            .invite_with_role("admin", "friend", Some(600), Some(1), None)
            .await
            .unwrap();
        reconnect_issuer.close();
        reconnect_issuer_endpoint.close().await;
        let reconnect_invitation = invitation::WorldInvitation::new(
            parsed.node.clone(),
            parsed.world.clone(),
            reconnect_capability.clone(),
            parsed.module_hash.clone(),
            parsed.release_identity.clone(),
            parsed.publisher.clone(),
        )
        .unwrap();
        let reconnect_payload = reconnect_invitation.encode().unwrap();
        let reconnect_parsed = invitation::WorldInvitation::decode(&reconnect_payload).unwrap();
        let reconnected_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut reconnected = WorldClient::connect(&reconnected_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some(&reconnect_parsed.world));
        let reconnected_release =
            join::verified_module(&mut reconnected, &reconnect_parsed.capability)
                .await
                .unwrap()
                .unwrap();
        assert!(invitation_matches_release(
            &reconnect_parsed,
            &reconnected_release
        ));
        reconnected
            .send_json(&join::join_frame(
                &reconnect_parsed.capability,
                None,
                Some(&reconnected_release),
            ))
            .await
            .unwrap();
        let reconnect_snapshot = reconnected.recv_json().await.unwrap().unwrap();
        assert_eq!(reconnect_snapshot["type"], "snapshot");
        assert_eq!(reconnect_snapshot["snapshot"]["world_id"], "arena");
        let reconnect_view = reconnected.recv_json().await.unwrap().unwrap();
        assert!(reconnect_view["data"].as_str().unwrap().contains("count=1"));
        eprintln!("witness transport: direct loopback; relay disabled");

        let receipt_dir = tempfile::tempdir().unwrap();
        let receipt_path = receipt_dir.path().join("remote-receipt.json");
        super::write_join_receipt(
            &receipt_path,
            &super::receipt_for_invitation(&reconnect_parsed),
        )
        .unwrap();
        let receipt = std::fs::read_to_string(&receipt_path).unwrap();
        assert!(receipt.contains("\"world\": \"arena\""));
        assert!(receipt.contains(&reconnect_parsed.publisher));
        assert!(receipt.contains(&reconnect_parsed.release_identity));
        assert!(!receipt.contains(&reconnect_parsed.capability));
        observer.close();
        observer_endpoint.close().await;
        reconnected.close();
        reconnected_endpoint.close().await;

        // A one-second invitation is refused after expiry without admission.
        let short_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut short_issuer = WorldClient::connect(&short_endpoint, host.clone())
            .await
            .unwrap()
            .with_world(Some("arena"));
        let expired_capability = short_issuer
            .invite_with_role("admin", "expired", Some(1), Some(1), None)
            .await
            .unwrap();
        short_issuer.close();
        short_endpoint.close().await;
        tokio::time::sleep(Duration::from_millis(1_100)).await;

        let expired_endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let mut expired = WorldClient::connect(&expired_endpoint, host)
            .await
            .unwrap()
            .with_world(Some("arena"));
        expired
            .send_json(&join::join_frame(
                &expired_capability,
                None,
                Some(&verified),
            ))
            .await
            .unwrap();
        let refusal = expired.recv_json().await.unwrap().unwrap();
        assert!(is_invitation_join_refusal(
            &serde_json::to_vec(&refusal).unwrap()
        ));
        assert_ne!(refusal["type"], "snapshot");
        expired.close();
        expired_endpoint.close().await;

        let _ = router.shutdown().await;
        server_endpoint.close().await;
    }

    #[cfg(all(feature = "world-state", not(feature = "sandbox-exec")))]
    #[tokio::test]
    async fn template_create_is_visible_and_reports_execution_unavailable() {
        // Oracle: in a state-only package build, Clap still recognizes the
        // execution command and dispatch returns a capability-unavailable
        // error before reading the template or bundle paths.
        let parsed = crate::cli::try_parse_on_big_stack([
            "id",
            "world",
            "template-create",
            "template.json",
            ".",
            "--bundle",
            "program.idb",
        ]);
        assert!(
            parsed.is_ok(),
            "template-create should remain visible: {parsed:?}"
        );
        let cli = parsed.unwrap();
        let Some(crate::cli::Command::World(command)) = cli.command else {
            panic!("world template-create parsed to a different command");
        };
        let error = super::cmd_world(*command).await.unwrap_err();
        assert!(
            error.to_string().contains("world execution is unavailable"),
            "state-only dispatch should explain the unavailable execution capability: {error:#}"
        );
    }

    #[test]
    fn a_presentation_policy_file_is_read_checked_and_refused_when_bad() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("presentation.json");
        std::fs::write(
            &path,
            r#"{"assets":{"user_uploads":"deny","max_rung":"tileset"}}"#,
        )
        .unwrap();
        let policy = read_presentation_policy(&path).unwrap();
        assert_eq!(
            policy.assets.max_rung,
            id_core::presentation_policy::Rung::Tileset
        );

        // A duplicated key, an unknown field and an unregistered shader
        // format are each refused.
        for bad in [
            r#"{"assets":{"max_rung":"rich","max_rung":"glyph"}}"#,
            r#"{"assets":{"uploads":"deny"}}"#,
            r#"{"shaders":{"enabled":true,"formats":["made.up/v9"]}}"#,
        ] {
            std::fs::write(&path, bad).unwrap();
            assert!(read_presentation_policy(&path).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_execution_profile_with_a_duplicated_key_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        std::fs::write(&path, r#"{"wasm_fuel":1000000}"#).unwrap();
        assert!(read_execution_profile(&path).is_ok());
        // A lenient decode would keep the last value of the key.
        std::fs::write(&path, r#"{"x":1,"x":2,"wasm_fuel":1000000}"#).unwrap();
        let error = format!("{:#}", read_execution_profile(&path).unwrap_err());
        assert!(error.contains("parse execution profile"), "{error}");
    }

    #[test]
    fn render_view_frame_presents_screen_and_text_and_leaves_other_frames_alone() {
        let screen_surface = serde_json::json!({
            "kind": "screen",
            "version": 1,
            "width": 2,
            "height": 1,
            "cells": [
                {"symbol": "o", "fg": 0, "bg": 0, "bold": false, "columns": 1, "token": null},
                {"symbol": "k", "fg": 0, "bg": 0, "bold": false, "columns": 1, "token": null}
            ]
        });
        let screen_frame = serde_json::to_vec(&serde_json::json!({
            "type": "view",
            "surface": screen_surface.clone()
        }))
        .unwrap();
        // The wire discriminator belongs to WorldSurface, not ScreenSurface.
        // Oracle: the screen's full ANSI rendering, followed by an empty diff.
        let id_worlds::world_presentation::WorldSurface::Screen(screen) =
            serde_json::from_value(screen_surface).unwrap()
        else {
            panic!("expected a screen surface");
        };
        let mut screen_presenter = id_worlds::world_terminal::TierPresenter::new(
            id_worlds::world_terminal::TerminalProfile {
                cursor_position_report: true,
                indexed_color: true,
                ..Default::default()
            },
        );

        assert_eq!(
            render_view_frame(&mut screen_presenter, &screen_frame),
            screen.render_ansi()
        );
        assert_eq!(
            render_view_frame(&mut screen_presenter, &screen_frame),
            Some(String::new())
        );

        let text_frame = serde_json::to_vec(&serde_json::json!({
            "type": "view",
            "surface": {"kind": "text", "version": 1, "width": 80, "lines": ["hello", "world"]}
        }))
        .unwrap();
        let mut text_presenter = id_worlds::world_terminal::TierPresenter::new(Default::default());
        assert_eq!(
            render_view_frame(&mut text_presenter, &text_frame),
            Some("hello\r\nworld\r\n".to_owned())
        );
        assert_eq!(
            render_view_frame(&mut text_presenter, &text_frame),
            Some(String::new())
        );

        let widget_frame = serde_json::to_vec(&serde_json::json!({
            "type": "view",
            "surface": {"kind": "widget", "version": 1, "controls": []}
        }))
        .unwrap();
        assert_eq!(render_view_frame(&mut text_presenter, &widget_frame), None);
        assert_eq!(
            render_view_frame(&mut text_presenter, br#"{"type":"event"}"#),
            None
        );
        assert_eq!(render_view_frame(&mut text_presenter, b"not json"), None);
    }

    /// #3089: a world name containing LF must not forge an extra row in
    /// plain output — the rendered row is one physical line with exactly
    /// two tab-separated fields.
    #[test]
    fn world_list_plain_row_quotes_newline_forged_row() {
        let row = world_list_plain_row("alpha\nforged\topen", "other", true);
        assert_eq!(
            row.lines().count(),
            1,
            "row must be one physical line: {row:?}"
        );
        assert_eq!(row.matches('\n').count(), 0);
        assert_eq!(
            row.split('\t').count(),
            2,
            "exactly two tab fields: {row:?}"
        );
        assert!(row.ends_with("\topen"), "{row:?}");
    }

    /// #3089: a tabbed world name must not forge an extra column.
    #[test]
    fn world_list_plain_row_quotes_tabbed_name() {
        let row = world_list_plain_row("a\tb", "other", false);
        assert_eq!(
            row.split('\t').count(),
            2,
            "exactly two tab fields: {row:?}"
        );
        assert_eq!(row.lines().count(), 1);
        assert!(row.ends_with("\tclosed"), "{row:?}");
    }

    /// #3089: the default marker is chosen by comparing the RAW name to
    /// the raw default name, and ordinary names render byte-identically.
    #[test]
    fn world_list_plain_row_default_marker_uses_raw_name() {
        assert_eq!(
            world_list_plain_row("home", "home", true),
            "home (default)\topen"
        );
        assert_eq!(world_list_plain_row("home", "away", true), "home\topen");
        assert_eq!(
            world_list_plain_row("my world", "x", false),
            "my world\tclosed"
        );
        // A default name that itself needs quoting still gets its marker.
        let row = world_list_plain_row("a\nb", "a\nb", true);
        assert!(row.contains(" (default)\t"), "{row:?}");
        assert_eq!(row.split('\t').count(), 2, "{row:?}");
    }

    /// #818, updated for #807: every step kind is applied by `apply_steps`
    /// over the wire — module install and schedules included — so every
    /// step counts toward the applied summary. The one exception is
    /// `SetRoles` (#13237), the first reported-only step: it plans,
    /// diffs, and model-applies, but the host serves no admin role
    /// operation yet, so it never counts (see
    /// `set_roles_is_reported_only`).
    #[test]
    fn every_step_kind_counts_as_applied() {
        use id_caps::world_manifest::ApplyStep;
        let steps = [
            ApplyStep::InstallModule {
                hash: Some("abc".to_owned()),
                source: None,
                seed: 0,
            },
            ApplyStep::SetGrants { grants: vec![] },
            ApplyStep::SetCeiling { ceiling: None },
            ApplyStep::SetProfile {
                profile: id_caps::world_limits::WorldExecutionProfile::default(),
            },
            ApplyStep::ScheduleAt {
                id: "round".to_owned(),
                at_ms: 5,
            },
            ApplyStep::CancelSchedule {
                id: "round".to_owned(),
            },
        ];
        let applied = steps.iter().filter(|step| step_is_applied(step)).count();
        assert_eq!(applied, steps.len());
    }

    /// #13237: `SetRoles` is the first reported-only step — planned,
    /// diffed, and model-applied, but with no admin role operation on
    /// the host it must never count toward the applied summary, or an
    /// `id world apply` would claim credit for roles it never touched.
    #[test]
    fn set_roles_is_reported_only() {
        use id_caps::world_manifest::ApplyStep;
        let step = ApplyStep::SetRoles {
            roles: id_caps::role_config::starter_roles(),
        };
        assert_eq!(step.kind(), "set_roles");
        assert!(!step_is_applied(&step));
    }

    /// #13237: declared configuration ranks with the profile, grants,
    /// and ceiling — before the module install that runs under it —
    /// even though the wire executor refuses the step until the admin
    /// role path lands.
    #[test]
    fn set_roles_orders_with_declared_configuration() {
        use id_caps::world_manifest::ApplyStep;
        let steps = [
            ApplyStep::InstallModule {
                hash: Some("abc".to_owned()),
                source: None,
                seed: 0,
            },
            ApplyStep::SetRoles { roles: vec![] },
            ApplyStep::SetGrants { grants: vec![] },
        ];
        let kinds: Vec<&str> = ordered_steps(&steps)
            .iter()
            .map(|step| step.kind())
            .collect();
        assert_eq!(kinds, ["set_grants", "set_roles", "install_module"]);
    }

    /// The execution order is what makes a plan reachable (#807): a
    /// cancellation frees the schedule slot an addition needs, and the
    /// profile, grants and ceiling all land before the module step that
    /// compiles or installs under them.
    #[test]
    fn apply_steps_run_in_reachability_order() {
        use id_caps::world_manifest::ApplyStep;
        let steps = [
            ApplyStep::ScheduleAt {
                id: "new".to_owned(),
                at_ms: 5,
            },
            ApplyStep::InstallModule {
                hash: None,
                source: Some(std::path::PathBuf::from("main.roc")),
                seed: 0,
            },
            ApplyStep::SetCeiling { ceiling: None },
            ApplyStep::SetGrants { grants: vec![] },
            ApplyStep::SetProfile {
                profile: id_caps::world_limits::WorldExecutionProfile::default(),
            },
            ApplyStep::CancelSchedule {
                id: "old".to_owned(),
            },
        ];
        let kinds: Vec<&str> = ordered_steps(&steps)
            .iter()
            .map(|step| step.kind())
            .collect();
        assert_eq!(
            kinds,
            [
                "cancel_schedule",
                "set_profile",
                "set_grants",
                "set_ceiling",
                "install_module",
                "schedule_at"
            ]
        );
    }

    /// A manifest `module_source` that names a directory compiles its
    /// `main.roc` plus the sibling `.roc` files (and nothing else); a plain
    /// file compiles alone, always sent as `main.roc`.
    #[test]
    fn compile_sources_read_a_directorys_main_and_siblings() {
        let dir = std::env::temp_dir().join(format!("id-apply-sources-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.roc"), "main").unwrap();
        std::fs::write(dir.join("Helper.roc"), "helper").unwrap();
        std::fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let sources = read_compile_sources(&dir).unwrap();
        assert_eq!(
            sources,
            vec![
                ("main.roc".to_owned(), "main".to_owned()),
                ("Helper.roc".to_owned(), "helper".to_owned()),
            ]
        );
        let single = read_compile_sources(&dir.join("main.roc")).unwrap();
        assert_eq!(single, vec![("main.roc".to_owned(), "main".to_owned())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The shared line grammar maps the same line to the same action on the
    /// join pump as it does on the SSH command mode (both call
    /// [`id_worlds::world_line::parse_line`]); this asserts the pump's mapping,
    /// and that every frame it sends is in the shell contract.
    #[test]
    fn the_pump_command_mode_maps_the_shared_grammar_to_contract_frames() {
        use id_worlds::shell_contract::{Phase, ShellContract};
        let send = |line: &str| match pump_command(line, "cap") {
            PumpLine::Send(frame) => frame,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(
            send("/stats"),
            serde_json::json!({"type": "info", "capability": "cap"})
        );
        assert_eq!(
            send("/caps"),
            serde_json::json!({"type": "caps", "capability": "cap"})
        );
        assert_eq!(
            send("/records x"),
            serde_json::json!({"type": "records", "capability": "cap", "prefix": "x", "after": null})
        );
        assert_eq!(
            send("/input 00aF"),
            serde_json::json!({"type": "input", "data_hex": "00af"})
        );
        assert_eq!(
            send("hello"),
            serde_json::json!({"type": "chat", "text": "hello"})
        );
        let contract = ShellContract::embedded().unwrap();
        for line in [
            "/stats",
            "/caps",
            "/records",
            "/records x",
            "/input 00",
            "hi",
        ] {
            contract
                .check_client_frame(&send(line), Phase::Joined)
                .unwrap_or_else(|error| panic!("{line}: {error}"));
        }
        for line in ["/logs", "/help", "/documents", "/document a.md", "/nope"] {
            assert!(
                matches!(pump_command(line, "cap"), PumpLine::Say { .. }),
                "{line}"
            );
        }
        // #7616 / #5873 section 3: the flow verbs are recognised on the pump
        // too, and they answer locally rather than sending a frame the host
        // cannot mean — identical grammar, surface-appropriate answer.
        for line in [
            "/anchor id://abc",
            "/anchor id://abc about",
            "/anchor confirm 1",
            "/anchor list",
            "/talk id://abc",
            "/anchors the design doc",
            "/resolve thread-9",
            "/resolve thread-9 into id://abc",
            "/queue",
            "/flush",
        ] {
            assert!(
                matches!(
                    pump_command(line, "cap"),
                    PumpLine::Say { level: "error", .. }
                ),
                "{line}"
            );
        }
        assert_eq!(pump_command("/quit", "cap"), PumpLine::Quit);
    }

    #[test]
    fn local_transcript_records_have_stable_shape_and_error_level() {
        assert_eq!(
            local_transcript_record("info", "help"),
            serde_json::json!({"type": "local", "level": "info", "message": "help"})
        );
        assert_eq!(
            local_transcript_record("error", "unknown command"),
            serde_json::json!({"type": "local", "level": "error", "message": "unknown command"})
        );
        assert!(matches!(
            pump_command("/help", "cap"),
            PumpLine::Say { level: "info", .. }
        ));
        assert!(matches!(
            pump_command("/unknown", "cap"),
            PumpLine::Say { level: "error", .. }
        ));
    }

    #[test]
    fn the_plain_pump_validates_input_and_preserves_chat() {
        use super::pump_plain;
        use serde_json::json;

        for hex in ["00af", "00AF"] {
            assert_eq!(
                pump_plain(&format!("/input {hex}")),
                PumpLine::Send(json!({"type": "input", "data_hex": "00af"}))
            );
        }
        assert_eq!(
            pump_plain("/input  00AF"),
            PumpLine::Send(json!({"type": "input", "data_hex": "00af"}))
        );
        for line in ["/input ZZ", "/input 0", "/input"] {
            assert_eq!(
                pump_plain(line),
                PumpLine::Say {
                    level: "error",
                    message: "usage: /input <hex>".to_owned()
                }
            );
        }
        assert_eq!(
            pump_plain("hello world"),
            PumpLine::Send(json!({"type": "chat", "text": "hello world"}))
        );
    }

    #[test]
    fn the_contract_check_reports_conformance_or_every_violation() {
        let good = [
            r#"{"from": "client", "frame": {"type": "join", "capability": "c"}}"#,
            r#"{"from": "server", "frame": {"type": "snapshot", "snapshot": {}}}"#,
            r#"{"from": "client", "frame": {"type": "resize", "width": 80, "height": 24}}"#,
            r#"{"from": "server", "frame": {"type": "view", "sequence": 1, "data": "Harbor", "view_revision": 1, "surface": {"kind": "scene", "version": 1, "title": "Harbor", "nodes": [{"id": "boat", "label": "Boat", "shape": "box", "position": [0, 0.5, -2], "size": [2, 1, 1]}]}}}"#,
            r#"{"from": "server", "frame": {"type": "view", "sequence": 2, "data": "Harbor Sounds", "view_revision": 2, "surface": {"kind": "audio", "version": 1, "title": "Harbor Sounds", "cues": [{"id": "rain", "label": "Rain", "format": "ogg", "duration_ms": 90000, "repeat": true}]}}}"#,
            r#"{"from": "server", "frame": {"type": "view", "sequence": 3, "data": "Harbor Controls", "view_revision": 3, "surface": {"kind": "widget", "version": 1, "title": "Harbor Controls", "controls": [{"kind": "toggle", "id": "lights", "label": "Lights", "action": "lights", "on": true}]}}}"#,
        ]
        .join("\n");
        // Derive the expected contract version from the embedded
        // contract, formatted the way check_contract formats it, so
        // a contract revision bump cannot strand this expectation
        // (#15330).
        let contract = id_worlds::shell_contract::ShellContract::embedded().unwrap();
        assert_eq!(
            check_contract(&good).unwrap(),
            format!(
                "6 frames conform to shell contract v{}.{}",
                contract.version, contract.revision
            )
        );
        let bad = [
            r#"{"from": "client", "frame": {"type": "chat", "text": "too early"}}"#,
            r#"{"from": "server", "frame": {"type": "teleport"}}"#,
        ]
        .join("\n");
        let error = check_contract(&bad).unwrap_err().to_string();
        assert!(error.starts_with("2 of 2 frames violate"), "{error}");
        assert!(error.contains("frame 0 (client)"), "{error}");
        assert!(error.contains("frame 1 (server)"), "{error}");
        assert!(check_contract("{").is_err());
    }

    #[test]
    fn the_suite_command_runs_every_shell_in_a_manifest() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("session.jsonl"),
            "{\"from\": \"client\", \"frame\": {\"type\": \"join\", \"capability\": \"c\"}}\n{\"from\": \"server\", \"frame\": {\"type\": \"snapshot\", \"snapshot\": {}}}\n",
        )
        .unwrap();
        let manifest = dir.path().join("suite.json");
        std::fs::write(
            &manifest,
            r#"{"suite": "shell-suite", "version": 1, "shells": [
                {"name": "recorded", "statement": {"sends": ["join"], "presents": ["snapshot"], "providers": [], "workflow": ["join"]}, "session": "session.jsonl"},
                {"name": "pending", "statement": {"sends": ["join"], "presents": ["snapshot"], "providers": [], "workflow": ["join"]}, "session": null}
            ]}"#,
        )
        .unwrap();
        let report = check_suite_file(&manifest, false).unwrap();
        assert!(report.contains("recorded: PASS"), "{report}");
        assert!(report.contains("pending: UNRECORDED"), "{report}");
        // A shell with no capability statement fails the whole run, loudly.
        std::fs::write(
            &manifest,
            r#"{"suite": "shell-suite", "version": 1, "shells": [{"name": "silent", "statement": null, "session": null}]}"#,
        )
        .unwrap();
        let error = check_suite_file(&manifest, false).unwrap_err().to_string();
        assert!(error.contains("silent: FAIL"), "{error}");
        assert!(error.contains("no capability statement"), "{error}");
    }

    #[test]
    fn the_json_suite_report_binds_the_manifest_contract_and_recorded_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let session = "{\"from\": \"client\", \"frame\": {\"type\": \"join\", \"capability\": \"c\"}}\n{\"from\": \"server\", \"frame\": {\"type\": \"snapshot\", \"snapshot\": {}}}\n";
        std::fs::write(dir.path().join("session.jsonl"), session).unwrap();
        let manifest_text = r#"{"suite":"shell-suite","version":1,"shells":[
            {"name":"external","artifact":{"name":"external-shell","version":"0.1.0","digest":"blake3:fixture"},"target":"x86_64-unknown-linux-gnu","exclusions":["rich_rendering"],"statement":{"sends":["join"],"presents":["snapshot"],"providers":[],"workflow":["join"]},"session":"session.jsonl"}
        ]}"#;
        let manifest = dir.path().join("suite.json");
        std::fs::write(&manifest, manifest_text).unwrap();

        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        let contract = id_worlds::shell_contract::ShellContract::embedded().unwrap();
        assert_eq!(report["schema"], "id-shell-conformance-report");
        assert_eq!(report["schema_version"], 1);
        assert_eq!(report["profile"], "legacy");
        assert_eq!(report["passed"], true);
        assert_eq!(report["contract"]["version"], contract.version);
        assert_eq!(report["contract"]["revision"], contract.revision);
        assert_eq!(
            report["contract"]["digest"]["value"],
            blake3::hash(id_worlds::shell_contract::SHELL_CONTRACT_JSON.as_bytes())
                .to_hex()
                .to_string()
        );
        assert_eq!(
            report["manifest"]["digest"]["value"],
            blake3::hash(manifest_text.as_bytes()).to_hex().to_string()
        );
        assert_eq!(report["checks"][0]["artifact"]["name"], "external-shell");
        assert_eq!(report["checks"][0]["target"], "x86_64-unknown-linux-gnu");
        assert_eq!(report["checks"][0]["statement"]["workflow"][0], "join");
        assert_eq!(report["checks"][0]["exclusions"][0], "rich_rendering");
        assert_eq!(
            report["checks"][0]["evidence"]["blake3"],
            blake3::hash(session.as_bytes()).to_hex().to_string()
        );
        assert_eq!(report["checks"][0]["checks"][0]["outcome"], "pass");
        assert_eq!(report["kit"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(report["kit"]["source_digest"]["algorithm"], "blake3");
        assert_eq!(
            report["kit"]["source_digest"]["value"]
                .as_str()
                .unwrap()
                .len(),
            64
        );

        let no_session = manifest_text.replace("\"session\":\"session.jsonl\"", "\"session\":null");
        std::fs::write(&manifest, no_session).unwrap();
        let incomplete: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(incomplete["passed"], false);
        assert_eq!(
            incomplete["checks"][0]["checks"][0]["outcome"],
            "unrecorded"
        );
        assert!(incomplete["checks"][0]["evidence"].is_null());

        let malformed_session = "{\"from\":\"server\",\"frame\":{\"type\":\"teleport\"}}\n";
        std::fs::write(dir.path().join("session.jsonl"), malformed_session).unwrap();
        std::fs::write(&manifest, manifest_text).unwrap();
        let rejected: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(rejected["passed"], false);
        assert_eq!(rejected["checks"][0]["checks"][0]["outcome"], "fail");
        assert!(
            !rejected["checks"][0]["checks"][0]["failures"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn the_strict_public_profile_checks_pins_before_reporting() {
        let dir = tempfile::tempdir().unwrap();
        let contract = id_worlds::shell_contract::ShellContract::embedded().unwrap();
        let digest = blake3::hash(id_worlds::shell_contract::SHELL_CONTRACT_JSON.as_bytes())
            .to_hex()
            .to_string();
        let manifest = dir.path().join("external-suite.json");
        let value = serde_json::json!({
            "suite": "id-shell-conformance-suite",
            "version": 1,
            "contract": {
                "version": contract.version,
                "revision": contract.revision,
                "digest": format!("blake3:{digest}"),
            },
            "workflow_evidence": "workflow-evidence.json",
            "shells": [{
                "name": "external",
                "artifact": {
                    "name": "external-shell",
                    "version": "0.1.0",
                    "digest": format!("blake3:{}", "b".repeat(64)),
                },
                "target": "x86_64-unknown-linux-gnu",
                "statement": {
                    "sends": ["join"],
                    "presents": ["snapshot"],
                    "providers": [],
                    "workflow": ["join"],
                },
                "exclusions": ["rendering"],
                "session": null,
            }]
        });
        std::fs::write(&manifest, value.to_string()).unwrap();
        std::fs::write(
            dir.path().join("workflow-evidence.json"),
            r#"{"schema":"id-shell-workflow-evidence","version":1,"oracle":"independent fixture","cases":[{"id":"join","expected":["join is accepted"],"evidence":["runtime-test"]}]}"#,
        )
        .unwrap();
        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["profile"], "strict-public/v1");
        assert_eq!(
            report["workflow_evidence"]["checks"][0]["outcome"],
            "unverified"
        );
        assert_eq!(
            report["checks"][0]["artifact"]["digest"],
            format!("blake3:{}", "b".repeat(64))
        );
        assert_eq!(
            report["passed"], false,
            "unrecorded public evidence is not a pass"
        );

        let mut false_pin = value;
        false_pin["contract"]["revision"] = serde_json::json!(contract.revision + 1);
        std::fs::write(&manifest, false_pin.to_string()).unwrap();
        assert!(
            check_suite_file(&manifest, true)
                .unwrap_err()
                .to_string()
                .contains("contract pin does not match")
        );
    }

    #[test]
    fn the_public_shell_external_fixture_and_negative_cases_match_the_oracle() {
        let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/examples/public-shell");
        let manifest_bytes = std::fs::read(fixture_dir.join("suite.json")).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let manifest = temp.path().join("suite.json");
        std::fs::write(&manifest, &manifest_bytes).unwrap();
        std::fs::copy(
            fixture_dir.join("workflow-evidence.json"),
            temp.path().join("workflow-evidence.json"),
        )
        .unwrap();
        for session in [
            "join-read-act.jsonl",
            "reconnect.jsonl",
            "stale-state-and-handoff.jsonl",
        ] {
            std::fs::create_dir_all(temp.path().join("sessions")).unwrap();
            std::fs::copy(
                fixture_dir.join("sessions").join(session),
                temp.path().join("sessions").join(session),
            )
            .unwrap();
        }

        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["profile"], "strict-public/v1");
        assert_eq!(report["passed"], true);
        assert_eq!(
            report["workflow_evidence"]["checks"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert!(
            report["workflow_evidence"]["digest"]["value"]
                .as_str()
                .unwrap()
                .len()
                == 64
        );
        assert_eq!(report["checks"].as_array().unwrap().len(), 3);
        for check in report["checks"].as_array().unwrap() {
            assert_eq!(check["checks"][0]["outcome"], "pass");
            assert_eq!(check["evidence"]["kind"], "recorded-session");
            assert_eq!(check["evidence"]["blake3"].as_str().unwrap().len(), 64);
        }

        let original: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let negatives: serde_json::Value = serde_json::from_slice(
            &std::fs::read(fixture_dir.join("negative-cases.json")).unwrap(),
        )
        .unwrap();
        let negative_ids: Vec<&str> = negatives["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| case["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            negative_ids,
            [
                "overclaim",
                "missing-recording",
                "bad-frame",
                "incompatible-pin",
                "broken-continuity"
            ]
        );

        // An overclaim: the contract has no `pixels` server frame.
        let mut overclaim = original.clone();
        overclaim["shells"][0]["statement"]["presents"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!("pixels"));
        std::fs::write(&manifest, overclaim.to_string()).unwrap();
        // JSON mode reports the failure in the report itself; the CLI caller
        // is what bails on `passed != true`, so assert on the report.
        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["passed"], false);
        assert_eq!(report["checks"][0]["checks"][0]["outcome"], "fail");
        let embedded = id_worlds::shell_contract::ShellContract::embedded().unwrap();
        let expected_reason = format!(
            "contract v{}.{} does not name",
            embedded.version, embedded.revision
        );
        assert!(
            report["checks"][0]["checks"][0]["failures"][0]
                .as_str()
                .unwrap()
                .contains(&expected_reason),
            "{report}"
        );

        // Missing recording: JSON mode emits a failed report, never a pass.
        let mut missing = original.clone();
        missing["shells"][0]["session"] = serde_json::Value::Null;
        std::fs::write(&manifest, missing.to_string()).unwrap();
        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["passed"], false);
        assert_eq!(report["checks"][0]["checks"][0]["outcome"], "unrecorded");

        // Bad frame: malformed JSON in a recorded transcript fails the shell.
        std::fs::write(
            temp.path().join("sessions/join-read-act.jsonl"),
            "not-json\n",
        )
        .unwrap();
        std::fs::write(&manifest, &manifest_bytes).unwrap();
        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["passed"], false);
        assert_eq!(report["checks"][0]["checks"][0]["outcome"], "fail");

        // An incompatible contract revision is rejected before checking sessions.
        let mut pin = original.clone();
        pin["contract"]["revision"] = serde_json::json!(embedded.revision + 1);
        std::fs::write(&manifest, pin.to_string()).unwrap();
        let error = check_suite_file(&manifest, true).unwrap_err().to_string();
        assert!(error.contains("contract pin does not match"), "{error}");

        // Broken continuity: a joined-phase action cannot precede the opening join.
        std::fs::write(
            temp.path().join("sessions/join-read-act.jsonl"),
            "{\"from\":\"client\",\"frame\":{\"type\":\"chat\",\"text\":\"early\"}}\n",
        )
        .unwrap();
        std::fs::write(&manifest, &manifest_bytes).unwrap();
        let report: serde_json::Value =
            serde_json::from_str(&check_suite_file(&manifest, true).unwrap()).unwrap();
        assert_eq!(report["passed"], false);
        assert_eq!(report["checks"][0]["checks"][0]["outcome"], "fail");
        assert!(temp.path().exists());
    }

    #[test]
    fn scaffolding_writes_a_buildable_app_skeleton() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("my-world");
        scaffold_world(&target, "my-world").unwrap();
        let main = std::fs::read_to_string(target.join("main.roc")).unwrap();
        assert!(main.contains("app [program]"));
        assert!(
            main.contains(
                "program = { init, update, view, layout, records, wants, snapshot, restore }"
            ),
            "{main}"
        );
        assert!(
            main.contains("layout = |model, _width, _height| view(model)"),
            "{main}"
        );
        assert!(main.contains("Screen.render_json"), "{main}");
        let build = std::fs::read_to_string(target.join("build.sh")).unwrap();
        assert!(build.contains("my-world.wasm"), "{build}");
        assert!(target.join("README.md").is_file());

        // A non-empty directory and a path-like name are refused.
        assert!(scaffold_world(&target, "my-world").is_err());
        let bad = dir.path().join("bad");
        assert!(scaffold_world(&bad, "../escape").is_err());
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn measure_reports_fuel_per_call_kind_for_a_checked_in_module() {
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let report =
            super::measure_module(wasm, 7, &["696e63".to_owned()], Some((40, 20))).unwrap();
        assert_eq!(report["module_bytes"], wasm.len());
        assert_eq!(report["fuel_limit"], 10_000_000);
        let calls = &report["calls"];
        // The initial view plus one after the input.
        assert_eq!(calls["view"]["calls"], 2);
        for kind in ["init", "update", "layout", "records", "wants", "snapshot"] {
            assert_eq!(calls[kind]["calls"], 1, "{kind}: {report}");
            assert!(calls[kind]["fuel_max"].as_u64().unwrap() > 0, "{kind}");
        }
        assert!(calls.get("restore").is_none(), "{report}");
        // The worst call is layout, rendering the pf.Screen frame. Its
        // ceiling is the largest per-call budget FUEL_BUDGETS allows this
        // module (500_000 of the 10_000_000 limit), so the report must stay
        // under 5 percent; before the Screen migration the bare-text view
        // stayed under 1.
        assert!(report["worst_call_percent_of_limit"].as_f64().unwrap() < 5.0);

        // Without a viewport there is no layout call; bad hex is refused
        // before the module runs.
        let report = super::measure_module(wasm, 7, &[], None).unwrap();
        assert!(report["calls"].get("layout").is_none());
        assert!(super::measure_module(wasm, 7, &["zz".to_owned()], None).is_err());
        assert!(super::measure_module(b"not wasm", 7, &[], None).is_err());
    }
}

/// Lowercase hex for status output (source keys, chain digests).
fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Wall-clock now in unix milliseconds, for the admission gate's
/// open-time status (`id_worlds::world::unix_ms` is crate-private).
fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The one-line JSON status a replica operator reads (acceptance
/// item 1 of #806 phase 5): pinned source, world, the verified
/// cursor it stands at, and its policy-B staleness — how much of the
/// admission window remains, and whether a NEW spectator would be
/// admitted right now.
fn replica_status_json(
    status: &ReplicaStatus,
    chain: id_worlds::world::ReplicationCursor,
) -> serde_json::Value {
    serde_json::json!({
        "world": status.world_id,
        "source": hex_bytes(&status.source),
        "cursor": {
            "entries": status.cursor.entries,
            "sequence": status.cursor.sequence,
            "header_version": status.cursor.header_version,
        },
        "chain_cursor": {
            "ordinal": chain.ordinal,
            "digest": hex_bytes(&chain.digest),
        },
        "lease_expires_at_unix_ms": status.lease_expires_at_unix_ms,
        "lease_remaining_ms": status.lease_remaining_ms,
        "admits_new_spectators": status.admits_new_spectators,
    })
}

/// `id world replica`: follow a pinned writer into a durable replica
/// directory, open the replica under the policy-B admission gate,
/// report its status, and serve it (F12.13 phase 5, item 1).
///
/// Modes: `--once` syncs and reports only; `--follow` keeps the
/// journal current across reconnects without serving; the default
/// syncs once, reports, then serves the replica's world sessions
/// until interrupted. The replica never re-exports the journal feed:
/// it cannot sign for the pinned source, so it serves sessions only.
#[allow(clippy::too_many_arguments)]
async fn cmd_replica(
    node: &str,
    dir: &std::path::Path,
    admin_token: &str,
    world: &str,
    source_hex: Option<&str>,
    lease_path: Option<&std::path::Path>,
    once: bool,
    follow: bool,
    addrs: &[SocketAddr],
    no_relay: bool,
) -> Result<()> {
    use id_worlds::world::{DurableReceiver, SignedAdmissionLease};
    use iroh::protocol::Router;

    if !is_node_id(node) {
        bail!("`{node}` is not a node ID (expected 64 hex characters)");
    }
    let node_id: EndpointId = node.parse().context("parse node ID")?;
    let source_hex = source_hex.unwrap_or(node);
    if !is_node_id(source_hex) {
        bail!("`{source_hex}` is not a source key (expected 64 hex characters)");
    }
    let source_id: EndpointId = source_hex.parse().context("parse source key")?;
    let source = *source_id.as_bytes();

    std::fs::create_dir_all(dir)
        .with_context(|| format!("create replica directory {}", dir.display()))?;
    let mut receiver = DurableReceiver::open(dir, world, source)
        .map_err(|error| anyhow::anyhow!("open replica receiver: {error}"))?;

    let endpoint = client_endpoint(addrs, no_relay).await?;
    let addr = EndpointAddr::from_parts(node_id, addrs.iter().copied().map(TransportAddr::Ip));

    if follow {
        loop {
            let outcome = id_worlds::world_replication_net::follow_replica_session(
                &endpoint,
                addr.clone(),
                Some(world),
                admin_token,
                &mut receiver,
                &mut |cursor| {
                    println!(
                        "{}",
                        serde_json::json!({
                            "event": "replica_committed",
                            "world": world,
                            "ordinal": cursor.ordinal,
                            "digest": hex_bytes(&cursor.digest),
                        })
                    );
                },
            )
            .await;
            match outcome {
                Ok(commits) => {
                    eprintln!(
                        "replica follow: session ended after {commits} commit(s); reconnecting"
                    );
                }
                Err(error) => {
                    eprintln!("replica follow: session failed: {error:#}; reconnecting");
                }
            }
            tokio::select! {
                _ = tokio::signal::ctrl_c() => break,
                () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
            }
        }
        endpoint.close().await;
        return Ok(());
    }

    let chain = id_worlds::world_replication_net::sync_replica_once(
        &endpoint,
        addr,
        Some(world),
        admin_token,
        &mut receiver,
    )
    .await?;
    drop(receiver);
    endpoint.close().await;

    let lease = lease_path
        .map(|path| -> Result<SignedAdmissionLease> {
            let bytes = std::fs::read(path)
                .with_context(|| format!("read admission lease {}", path.display()))?;
            serde_json::from_slice(&bytes)
                .with_context(|| format!("parse admission lease {}", path.display()))
        })
        .transpose()?;

    let (service, _report, _cursor, status) = id_worlds::world_store::open_replica_with_admission(
        dir,
        world,
        source,
        id_worlds::world::WorldLimits::default(),
        id_worlds::world_limits::RuntimeLimits::default(),
        |handle| id_worlds::world_session::WorldService::new(handle, None),
        lease,
        now_unix_ms(),
    )
    .await?;
    println!("{}", replica_status_json(&status, chain));
    if once {
        service.world().shutdown().await?;
        return Ok(());
    }

    let serve_endpoint = client_endpoint(&[], no_relay).await?;
    let serve_node = serve_endpoint.id();
    let router = Router::builder(serve_endpoint.clone())
        .accept(
            id_worlds::world_net::WORLD_ALPN,
            id_worlds::world_net::WorldProtocol::new(id_worlds::world_hub::WorldHub::single_named(
                world, service,
            )),
        )
        .spawn();
    println!(
        "{}",
        serde_json::json!({
            "event": "replica_serving",
            "world": world,
            "node": serve_node.to_string(),
        })
    );
    tokio::signal::ctrl_c().await?;
    let _ = router.shutdown().await;
    serve_endpoint.close().await;
    Ok(())
}
