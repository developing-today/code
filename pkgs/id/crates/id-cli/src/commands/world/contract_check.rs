//! Shell-contract transcript and conformance-suite checkers for `id world contract`.

use anyhow::{Context, Result, bail};

/// Check a transcript against the shell contract, returning a summary.
///
/// # Errors
///
/// Fails on an unreadable transcript, or with every violation listed.
pub(super) fn check_contract(text: &str) -> Result<String> {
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

/// Resolve a file named by a suite manifest without allowing it to escape the
/// manifest directory. Component checks reject rooted, prefixed, and parent
/// paths before canonical containment catches symlink escapes.
pub(super) fn resolve_suite_reference(
    base: &std::path::Path,
    relative: &str,
) -> std::io::Result<std::path::PathBuf> {
    use std::path::{Component, Path};

    let path = Path::new(relative);
    let mut has_normal = false;
    let mut valid = !relative.is_empty() && !path.is_absolute();
    for component in path.components() {
        match component {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                valid = false;
                break;
            }
        }
    }
    if !valid || !has_normal {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "suite path {relative:?} must be relative and contain no root, prefix, or parent components"
            ),
        ));
    }

    let root = base.canonicalize()?;
    let resolved = root.join(path).canonicalize()?;
    if resolved.strip_prefix(&root).is_err() || resolved == root {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("suite path {relative:?} resolves outside the manifest directory"),
        ));
    }
    Ok(resolved)
}

/// Run a conformance-suite manifest: every shell's capability
/// statement validated, every recorded session checked, in one
/// pass. Returns the per-shell report.
///
/// # Errors
///
/// Fails on an unreadable or invalid manifest, or with the full
/// report as the error when any shell fails the suite.
pub(super) fn check_suite_file(path: &std::path::Path, json_report: bool) -> Result<String> {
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
        let public = PublicShellSuite::parse(text, contract).map_err(anyhow::Error::msg)?;
        (public.as_shell_suite(), "strict-public/v1")
    } else {
        (
            ShellSuite::parse(text).map_err(anyhow::Error::msg)?,
            "legacy",
        )
    };
    let base = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let workflow_evidence_report = if profile == "strict-public/v1" {
        let relative = manifest_value["workflow_evidence"]
            .as_str()
            .context("strict public suite has no workflow_evidence path")?;
        let evidence_path = resolve_suite_reference(base, relative)
            .with_context(|| format!("resolve workflow evidence {relative}"))?;
        let evidence_bytes = std::fs::read(&evidence_path)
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
            shell
                .session
                .as_ref()
                .map(|relative| {
                    let full = resolve_suite_reference(base, relative)
                        .with_context(|| format!("resolve suite session {relative}"))?;
                    Ok(std::fs::read(&full)
                        .map_err(|error| format!("read {}: {error}", full.display())))
                })
                .transpose()
        })
        .collect::<Result<_>>()?;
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
            hasher.update(include_bytes!("../world.rs"));
            hasher.update(include_bytes!("contract_check.rs"));
            hasher.update(include_bytes!(
                "../../../../id-worlds/src/shell_contract.rs"
            ));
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
                    "artifact": manifest_shell.map_or(serde_json::Value::Null, |entry| entry["artifact"].clone()),
                    "target": manifest_shell.map_or(serde_json::Value::Null, |entry| entry["target"].clone()),
                    "statement": manifest_shell.map_or(serde_json::Value::Null, |entry| entry["statement"].clone()),
                    "exclusions": manifest_shell.map_or(serde_json::Value::Null, |entry| entry["exclusions"].clone()),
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
