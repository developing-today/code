//! Read-only default-branch CI health (`fleet ci status`).

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

const USAGE: &str =
    "Usage: fleet ci status [--repo OWNER/NAME] [--json] [--allow-fail] [--fixture PATH]";
const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const EXIT_ERROR: i32 = 3;
const EXIT_UNHEALTHY: i32 = 1;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    repo: String,
    json: bool,
    allow_fail: bool,
    fixture: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Option<Options>, String> {
    if (args.len() == 1 && matches!(args[0].as_str(), "--help" | "-h"))
        || (args.len() == 2 && args[0] == "status" && matches!(args[1].as_str(), "--help" | "-h"))
    {
        return Ok(None);
    }
    if args.first().map(String::as_str) != Some("status") {
        return Err(format!("expected 'status'\n{USAGE}"));
    }
    let mut options = Options {
        repo: "developing-today/code".to_string(),
        json: false,
        allow_fail: false,
        fixture: None,
    };
    let mut repo_seen = false;
    let mut fixture_seen = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--repo" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("--repo needs OWNER/NAME\n{USAGE}"))?;
                if repo_seen || !valid_repo(value) {
                    return Err(format!(
                        "invalid or repeated --repo value '{value}'\n{USAGE}"
                    ));
                }
                options.repo.clone_from(value);
                repo_seen = true;
                i += 2;
            }
            "--fixture" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("--fixture needs PATH\n{USAGE}"))?;
                if fixture_seen || value.is_empty() || value.starts_with('-') {
                    return Err(format!(
                        "invalid or repeated --fixture value '{value}'\n{USAGE}"
                    ));
                }
                options.fixture = Some(PathBuf::from(value));
                fixture_seen = true;
                i += 2;
            }
            "--json" if !options.json => {
                options.json = true;
                i += 1;
            }
            "--allow-fail" if !options.allow_fail => {
                options.allow_fail = true;
                i += 1;
            }
            other => return Err(format!("unexpected argument '{other}'\n{USAGE}")),
        }
    }
    Ok(Some(options))
}

fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let Some(owner) = parts.next() else {
        return false;
    };
    let Some(name) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && !owner.is_empty()
        && !name.is_empty()
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn gh_json(args: &[&str]) -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| format!("locate fleet executable: {e}"))?;
    let output = Command::new(exe)
        .arg("gh")
        .args(args)
        .output()
        .map_err(|e| format!("start fleet gh: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "fleet gh {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("fleet gh returned invalid JSON: {e}"))
}

fn live_inputs(repo: &str) -> Result<Value, String> {
    let workflows = gh_json(&[
        "workflow",
        "list",
        "--repo",
        repo,
        "--all",
        "--limit",
        "500",
        "--json",
        "id,name,path,state",
    ])?;
    let repo_info = gh_json(&["repo", "view", repo, "--json", "defaultBranchRef"])?;
    let default_branch = repo_info
        .get("defaultBranchRef")
        .and_then(|branch| branch.get("name"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("fleet gh repo view returned no default branch for {repo}"))?;
    let runs = gh_json(&[
        "run",
        "list",
        "--repo",
        repo,
        "--branch",
        default_branch,
        "--limit",
        "200",
        "--json",
        "databaseId,workflowName,conclusion,status,headBranch,createdAt,url",
    ])?;
    let issues = gh_json(&[
        "issue",
        "list",
        "--repo",
        repo,
        "--state",
        "open",
        "--label",
        "source/ci-watch",
        "--limit",
        "500",
        "--json",
        "number,title,url,labels,createdAt",
    ])?;
    Ok(json!({
        "default_branch": default_branch,
        "workflows": workflows,
        "runs": runs,
        "issues": issues,
    }))
}

fn arr<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn workflow_from_title(title: &str) -> Option<&str> {
    let rest = title.strip_prefix("main CI failure: ")?;
    let (workflow, run) = rest.rsplit_once(" (run ")?;
    let run = run.strip_suffix(')')?;
    (!workflow.is_empty() && !run.is_empty() && run.bytes().all(|b| b.is_ascii_digit()))
        .then_some(workflow)
}

fn run_time(run: &Value) -> &str {
    run.get("createdAt").and_then(Value::as_str).unwrap_or("")
}

fn run_id(run: &Value) -> i64 {
    run.get("databaseId").and_then(Value::as_i64).unwrap_or(0)
}

fn is_failure(conclusion: &str) -> bool {
    matches!(
        conclusion,
        "failure" | "timed_out" | "action_required" | "startup_failure"
    )
}

fn status_from_inputs(inputs: &Value) -> Value {
    let workflows = arr(inputs, "workflows");
    let runs = arr(inputs, "runs");
    let issues = arr(inputs, "issues");
    let default_branch = inputs
        .get("default_branch")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut names = BTreeSet::new();
    for workflow in workflows {
        if let Some(name) = workflow.get("name").and_then(Value::as_str) {
            names.insert(name.to_string());
        }
    }
    for run in runs {
        if let Some(name) = run.get("workflowName").and_then(Value::as_str) {
            names.insert(name.to_string());
        }
    }
    let mut trackers = BTreeMap::<String, Vec<Value>>::new();
    for issue in issues {
        let Some(title) = issue.get("title").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = workflow_from_title(title) else {
            continue;
        };
        names.insert(name.to_string());
        trackers.entry(name.to_string()).or_default().push(json!({
            "number": issue.get("number").cloned().unwrap_or(Value::Null),
            "title": title,
            "url": issue.get("url").cloned().unwrap_or(Value::Null),
        }));
    }

    let mut rows = Vec::new();
    for name in names {
        let matches: Vec<&Value> = workflows
            .iter()
            .filter(|workflow| workflow.get("name").and_then(Value::as_str) == Some(name.as_str()))
            .collect();
        let active: Vec<&Value> = matches
            .iter()
            .copied()
            .filter(|workflow| workflow.get("state").and_then(Value::as_str) == Some("active"))
            .collect();
        let unverified_reason = if active.len() == 1 {
            None
        } else if active.is_empty() && matches.is_empty() {
            Some("no workflow object matches this name")
        } else if active.is_empty() {
            Some("workflow exists only in a non-active state")
        } else {
            Some("workflow name matches multiple active workflows")
        };
        let id = (active.len() == 1)
            .then(|| active[0].get("id").cloned().unwrap_or(Value::Null))
            .unwrap_or(Value::Null);

        let mut completed: Vec<&Value> = runs
            .iter()
            .filter(|run| run.get("workflowName").and_then(Value::as_str) == Some(name.as_str()))
            .filter(|run| run.get("headBranch").and_then(Value::as_str) == Some(default_branch))
            .filter(|run| run.get("status").and_then(Value::as_str) == Some("completed"))
            .filter(|run| !run_time(run).is_empty())
            .collect();
        completed.sort_by(|a, b| {
            run_time(b)
                .cmp(run_time(a))
                .then_with(|| run_id(b).cmp(&run_id(a)))
        });
        let latest = completed.first().copied();
        let last_run = latest
            .map(|run| {
                json!({
                    "id": run.get("databaseId").cloned().unwrap_or(Value::Null),
                    "conclusion": run.get("conclusion").cloned().unwrap_or(Value::Null),
                    "created_at": run.get("createdAt").cloned().unwrap_or(Value::Null),
                    "url": run.get("url").cloned().unwrap_or(Value::Null),
                })
            })
            .unwrap_or(Value::Null);
        let green_since_failure = completed
            .iter()
            .take_while(|run| run.get("conclusion").and_then(Value::as_str) == Some("success"))
            .count();
        let conclusion = latest
            .and_then(|run| run.get("conclusion"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let missing_run_reason = (latest.is_none() && unverified_reason.is_none())
            .then_some("no completed default-branch run in the 200-run window");
        let failure = is_failure(conclusion);
        let inconclusive_reason = (latest.is_some() && !failure && conclusion != "success")
            .then_some("latest completed run has an inconclusive conclusion");
        let unverified_reason = unverified_reason
            .or(missing_run_reason)
            .or(inconclusive_reason);
        let mut row = json!({
            "name": name,
            "id": id,
            "last_run": last_run,
            "green_since_failure": green_since_failure,
            "open_trackers": trackers.remove(&name).unwrap_or_default(),
            "unverified": unverified_reason.is_some(),
            "failure": failure,
        });
        if let Some(reason) = unverified_reason {
            row["unverified_reason"] = Value::String(reason.to_string());
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| {
        let rank = |row: &Value| {
            if row["failure"].as_bool() == Some(true) {
                0
            } else if row["unverified"].as_bool() == Some(true) {
                1
            } else {
                2
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    let failures: Vec<Value> = rows
        .iter()
        .filter(|row| row["failure"].as_bool() == Some(true))
        .map(|row| {
            json!({
                "name": row["name"], "id": row["id"], "last_run": row["last_run"],
            })
        })
        .collect();
    json!({ "workflows": rows, "failures": failures })
}

fn render_text(status: &Value) -> String {
    let mut lines = Vec::new();
    for row in arr(status, "workflows") {
        let state = if row["failure"].as_bool() == Some(true) {
            "FAIL"
        } else if row["unverified"].as_bool() == Some(true) {
            "UNVERIFIED"
        } else {
            "OK"
        };
        let run = &row["last_run"];
        let run_text = if run.is_null() {
            "no completed default-branch run".to_string()
        } else {
            format!(
                "run {} {}",
                run["id"],
                run["conclusion"].as_str().unwrap_or("unknown")
            )
        };
        let trackers = arr(row, "open_trackers")
            .iter()
            .filter_map(|item| item["number"].as_i64())
            .map(|number| format!("#{number}"))
            .collect::<Vec<_>>()
            .join(",");
        let tracker_text = if trackers.is_empty() {
            String::new()
        } else {
            format!(" trackers={trackers}")
        };
        let reason = row
            .get("unverified_reason")
            .and_then(Value::as_str)
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        lines.push(format!(
            "{state:10} {} {run_text}{tracker_text}{reason}",
            row["name"].as_str().unwrap_or("?")
        ));
    }
    lines.join("\n")
}

pub fn run(args: &[String]) -> i32 {
    let options = match parse_args(args) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return EXIT_OK;
        }
        Err(error) => {
            eprintln!("fleet ci: {error}");
            return EXIT_USAGE;
        }
    };
    let inputs = if let Some(path) = options.fixture {
        match std::fs::read(&path)
            .map_err(|e| format!("read fixture {}: {e}", path.display()))
            .and_then(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|e| format!("parse fixture {}: {e}", path.display()))
            }) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("fleet ci: {error}");
                return EXIT_ERROR;
            }
        }
    } else {
        match live_inputs(&options.repo) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("fleet ci: {error}");
                return EXIT_ERROR;
            }
        }
    };
    let status = status_from_inputs(&inputs);
    if arr(&status, "workflows").is_empty() {
        eprintln!("fleet ci: no workflows returned; status is unverified");
        return EXIT_ERROR;
    }
    if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&status).unwrap_or_else(|_| "{}".to_string())
        );
    } else {
        println!("{}", render_text(&status));
    }
    let unhealthy = arr(&status, "workflows").iter().any(|row| {
        row["failure"].as_bool() == Some(true) || row["unverified"].as_bool() == Some(true)
    });
    if unhealthy && !options.allow_fail {
        EXIT_UNHEALTHY
    } else {
        EXIT_OK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/ci-status.json");

    // Oracle: ci-watch-reconcile's active-workflow resolver and the run-history verdict table.
    #[test]
    fn fixture_folds_latest_runs_joins_trackers_and_quarantines_unverified_names() {
        let inputs: Value = serde_json::from_str(FIXTURE).expect("fixture JSON parses");
        let status = status_from_inputs(&inputs);
        let workflows = arr(&status, "workflows");
        let by_name = |name| workflows.iter().find(|row| row["name"] == name).unwrap();
        assert_eq!(
            workflows[0]["name"], "Broken",
            "failing workflows sort first"
        );
        assert_eq!(by_name("Broken")["last_run"]["id"], 51);
        assert_eq!(by_name("Broken")["failure"], true);
        assert_eq!(by_name("Broken")["green_since_failure"], 0);
        assert_eq!(by_name("Broken")["open_trackers"][0]["number"], 302);
        assert_eq!(by_name("Build")["last_run"]["id"], 21);
        assert_eq!(by_name("Build")["green_since_failure"], 1);
        assert_eq!(by_name("Build")["open_trackers"][0]["number"], 301);
        assert!(
            workflows
                .iter()
                .any(|row| row["name"] == "Retired" && row["unverified"] == true)
        );
        assert!(
            workflows
                .iter()
                .any(|row| row["name"] == "Twin" && row["unverified"] == true)
        );
        assert_eq!(status["failures"][0]["name"], "Broken");
        assert!(render_text(&status).starts_with("FAIL       Broken"));
    }

    // Oracle: operator-script argument contract #3352; parse the whole argv before reads.
    #[test]
    fn command_line_is_declared_and_rejects_unaccounted_arguments() {
        assert!(
            parse_args(&[
                "status".into(),
                "--repo".into(),
                "owner/name".into(),
                "--json".into()
            ])
            .unwrap()
            .is_some()
        );
        assert!(parse_args(&["status".into(), "--bogus".into()]).is_err());
        assert!(parse_args(&["status".into(), "stray".into()]).is_err());
        assert!(parse_args(&["failures".into()]).is_err());
    }
}
