//! `id world program`: offline owner acts on a durable world's installed
//! program bundle (#8546). Each opens the world on disk for one act,
//! closes it, and contacts no host or registry.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity};
use id_worlds::program_update::{BundleUpdate, EnvelopeBreach, UpdateSummary};
use id_worlds::world::InstallPolicy;

use crate::cli::{ProgramCommand, ProgramPolicyArg};

/// Run one `id world program` subcommand.
pub(super) async fn run(action: ProgramCommand) -> Result<()> {
    match action {
        ProgramCommand::Updates { dir, bundles, json } => list_updates(&dir, &bundles, json).await,
        ProgramCommand::Update {
            dir,
            bundle,
            trust_keys,
            seed,
            approve,
            json,
        } => update(&dir, &bundle, &trust_keys, seed, approve, json).await,
        ProgramCommand::Policy { dir, policy, json } => set_policy(&dir, policy, json).await,
        ProgramCommand::History { dir, json } => history(&dir, json),
    }
}

const fn install_policy(policy: ProgramPolicyArg) -> InstallPolicy {
    match policy {
        ProgramPolicyArg::Pinned => InstallPolicy::Pinned,
        ProgramPolicyArg::Tracking => InstallPolicy::Tracking,
    }
}

const fn policy_name(policy: InstallPolicy) -> &'static str {
    match policy {
        InstallPolicy::Pinned => "pinned",
        InstallPolicy::Tracking => "tracking",
    }
}

fn identity_line(identity: &ProgramIdentity) -> String {
    format!(
        "{}/{}@{} {}",
        identity.author, identity.name, identity.version, identity.content_hash
    )
}

fn breach_json(breach: &EnvelopeBreach) -> serde_json::Value {
    let detail = match breach {
        EnvelopeBreach::AbiChanged { from, to } => serde_json::json!({ "from": from, "to": to }),
        EnvelopeBreach::CapabilitiesWidened { added } => serde_json::json!({ "added": added }),
        EnvelopeBreach::MigrationFailed { reason } => serde_json::json!({ "reason": reason }),
    };
    serde_json::json!({ "term": breach.term(), "detail": detail })
}

fn breach_line(breach: &EnvelopeBreach) -> String {
    match breach {
        EnvelopeBreach::AbiChanged { from, to } => format!(
            "{}: {}/{} -> {}/{}",
            breach.term(),
            from.family,
            from.version,
            to.family,
            to.version
        ),
        EnvelopeBreach::CapabilitiesWidened { added } => format!(
            "{}: adds {}",
            breach.term(),
            added.iter().cloned().collect::<Vec<_>>().join(", ")
        ),
        EnvelopeBreach::MigrationFailed { reason } => format!("{}: {reason}", breach.term()),
    }
}

fn summary_json(summary: &UpdateSummary) -> serde_json::Value {
    serde_json::json!({
        "from": summary.from,
        "to": summary.to,
        "changelog": summary.changelog,
        "policy": policy_name(summary.policy),
        "breaches": summary.breaches.iter().map(breach_json).collect::<Vec<_>>(),
    })
}

fn print_summary(summary: &UpdateSummary) {
    println!("from: {}", identity_line(&summary.from));
    println!("to: {}", identity_line(&summary.to));
    println!("policy: {}", policy_name(summary.policy));
    println!("changelog: {}", summary.changelog);
    for breach in &summary.breaches {
        println!("breach: {}", breach_line(breach));
    }
}

/// `id world program updates`: which bundle files are later releases of
/// the installed line. A file that is not a valid bundle is reported, not
/// fatal, so one bad file does not hide the rest.
async fn list_updates(dir: &Path, bundles: &[PathBuf], json: bool) -> Result<()> {
    let mut offered = Vec::new();
    let mut offered_paths = Vec::new();
    let mut invalid = Vec::new();
    for path in bundles {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        match ProgramBundle::decode(&bytes) {
            Ok(bundle) => {
                offered.push(bundle.record());
                offered_paths.push(path.clone());
            }
            Err(error) => invalid.push((path.clone(), error.to_string())),
        }
    }
    let (installed, discovery) =
        id_worlds::world_store::discover_world_updates(dir, &offered).await?;
    for (position, error) in &discovery.unverified {
        invalid.push((offered_paths[*position].clone(), error.to_string()));
    }
    let candidate_path = |identity: &ProgramIdentity| {
        offered
            .iter()
            .zip(&offered_paths)
            .find(|(record, _)| {
                record
                    .verify()
                    .is_ok_and(|manifest| manifest.identity() == *identity)
            })
            .map(|(_, path)| path.display().to_string())
    };

    if json {
        let candidates: Vec<_> = discovery
            .candidates
            .iter()
            .map(|identity| {
                serde_json::json!({ "identity": identity, "file": candidate_path(identity) })
            })
            .collect();
        let invalid: Vec<_> = invalid
            .iter()
            .map(|(path, error)| {
                serde_json::json!({ "file": path.display().to_string(), "error": error })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "dir": dir.display().to_string(),
                "installed": installed.program,
                "policy": policy_name(installed.policy),
                "candidates": candidates,
                "invalid": invalid,
            }))?
        );
    } else {
        println!("installed: {}", identity_line(&installed.program));
        println!("policy: {}", policy_name(installed.policy));
        for identity in &discovery.candidates {
            match candidate_path(identity) {
                Some(path) => println!("update: {} ({path})", identity_line(identity)),
                None => println!("update: {}", identity_line(identity)),
            }
        }
        for (path, error) in &invalid {
            println!("invalid: {} ({error})", path.display());
        }
        if discovery.candidates.is_empty() {
            println!("no updates among the given bundles");
        }
    }
    Ok(())
}

/// `id world program update`: apply a later release, or report the
/// summary that needs the owner's approval.
async fn update(
    dir: &Path,
    bundle: &Path,
    trust_keys: &[String],
    seed: u64,
    approve: bool,
    json: bool,
) -> Result<()> {
    let bytes = std::fs::read(bundle).with_context(|| format!("read {}", bundle.display()))?;
    let trusted = super::template::parse_trust_keys(trust_keys)?;
    let outcome =
        id_worlds::world_store::update_world_program(dir, &bytes, trusted, seed, approve).await?;
    match outcome {
        BundleUpdate::Applied {
            module_hash,
            sequence,
            summary,
        } => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "applied",
                        "module_hash": module_hash,
                        "sequence": sequence,
                        "summary": summary_json(&summary),
                    }))?
                );
            } else {
                print_summary(&summary);
                println!("applied: {module_hash} at journal sequence {sequence}");
            }
        }
        BundleUpdate::ApprovalRequired(summary) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "status": "approval_required",
                        "summary": summary_json(&summary),
                    }))?
                );
            } else {
                print_summary(&summary);
                println!("update_approval_required: nothing changed; rerun with --approve");
            }
        }
    }
    Ok(())
}

/// `id world program policy`: set how the install follows later versions.
async fn set_policy(dir: &Path, policy: ProgramPolicyArg, json: bool) -> Result<()> {
    let policy = install_policy(policy);
    let changed = id_worlds::world_store::set_world_install_policy(dir, policy).await?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "dir": dir.display().to_string(),
                "policy": policy_name(policy),
                "changed": changed,
            }))?
        );
    } else if changed {
        println!("policy: {}", policy_name(policy));
    } else {
        println!("policy: {} (unchanged)", policy_name(policy));
    }
    Ok(())
}

/// `id world program history`: the bundle installs the journal records.
fn history(dir: &Path, json: bool) -> Result<()> {
    let history = id_worlds::world_store::world_bundle_install_history(dir)?;
    if json {
        let installs: Vec<_> = history
            .installs
            .iter()
            .map(|install| {
                serde_json::json!({
                    "sequence": install.sequence,
                    "identity": install.provenance.program,
                    "policy": policy_name(install.provenance.policy),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "dir": dir.display().to_string(),
                "installs": installs,
                "complete": history.complete,
            }))?
        );
    } else {
        for install in &history.installs {
            let at = install.sequence.map_or_else(
                || "before the last checkpoint".to_owned(),
                |s| format!("at {s}"),
            );
            println!(
                "install: {} {} ({})",
                identity_line(&install.provenance.program),
                at,
                policy_name(install.provenance.policy)
            );
        }
        if history.installs.is_empty() {
            println!("no bundle installs recorded");
        }
        if !history.complete {
            println!("earlier installs were compacted out of the journal");
        }
    }
    Ok(())
}
