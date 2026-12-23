//! `repo-queue verify-disposition` (#10611): the readback a terminal
//! completion must carry. Ported onto the split client (#8588).

use serde_json::{Map, Value, json};

use super::*;

fn gh_api(gh: &GhRunner, path: String) -> Result<Value, String> {
    gh.json(&["api".to_string(), path])
}

/// `owner/name` and number of a follow-up issue given as a number
/// (`9400`, `#9400`) or a GitHub issue URL. Only issues in the same
/// repository are accepted: their `Refs #n` links are only
/// meaningful there.
fn is_valid_repo_slug(repo: &str) -> bool {
    let mut parts = repo.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(name), None) => {
            !owner.is_empty()
                && !name.is_empty()
                && !repo.contains("..")
                && !repo.chars().any(|c| c.is_whitespace() || c.is_control())
        }
        _ => false,
    }
}

fn follow_up_issue_number(raw: &str, repo: &str) -> Result<i64, String> {
    let t = raw.trim();
    if let Ok(n) = t.strip_prefix('#').unwrap_or(t).parse::<i64>() {
        if n > 0 {
            return Ok(n);
        }
        return Err(format!(
            "argument --follow-up-issue: issue number must be positive, got {raw:?}"
        ));
    }
    let rest = t
        .strip_prefix("https://github.com/")
        .or_else(|| t.strip_prefix("http://github.com/"))
        .or_else(|| t.strip_prefix("github.com/"));
    let prefix = format!("{repo}/issues/");
    match rest.and_then(|s| s.strip_prefix(&prefix)) {
        Some(after) => {
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            let tail = &after[digits.len()..];
            let clean_tail = tail.is_empty()
                || tail.starts_with('/')
                || tail.starts_with('?')
                || tail.starts_with('#');
            if !clean_tail {
                return Err(format!(
                    "argument --follow-up-issue: trailing characters after issue number in {raw:?}"
                ));
            }
            let n = digits
                .parse::<i64>()
                .map_err(|_| format!("argument --follow-up-issue: no issue number in {raw:?}"))?;
            if n <= 0 {
                return Err(format!(
                    "argument --follow-up-issue: issue number must be positive, got {raw:?}"
                ));
            }
            Ok(n)
        }
        None => Err(format!(
            "argument --follow-up-issue: {raw:?} is not an issue number or an issue URL in {repo}"
        )),
    }
}

/// `verify-disposition` (#10611): build the verified-disposition record
/// a terminal completion must carry, by reading GitHub back now — never
/// from a remembered claim. Prints the record `complete --result` wants
/// (`--json` for the raw object, a summary otherwise). Exits 1 when the
/// record would not pass the broker's gate, so a lane cannot paste a
/// record it did not check. A follow-up task is checked by the broker
/// at completion (only the queue knows whether it is live).
pub(super) fn cmd_verify_disposition(rest: &[String]) -> i32 {
    let args = parse_verb_args(
        "verify-disposition",
        rest,
        &[
            "repo",
            "pr",
            "follow-up-task",
            "follow-up-issue",
            "follow-up-pr",
            "reason",
            "staleness-seconds",
        ],
        &["json"],
    );
    reject_extra_pos("verify-disposition", &args, 1);
    let issue = args.pos_i64(0, "issue");
    if issue <= 0 {
        die(2, "verify-disposition: issue number must be positive");
    }
    let repo = args
        .get("repo")
        .map(|r| r.trim().to_string())
        .unwrap_or_else(|| {
            die(
                2,
                "verify-disposition: --repo owner/name is required (the readback \
                 is only meaningful against a named repository)",
            )
        });
    if !is_valid_repo_slug(&repo) {
        die(
            2,
            &format!("verify-disposition: --repo must be in owner/name form, got {repo:?}"),
        );
    }
    let staleness = args
        .get_i64("staleness-seconds")
        .unwrap_or(crate::disposition::DEFAULT_STALENESS_SECONDS);
    if staleness <= 0 {
        die(2, "argument --staleness-seconds: must be positive");
    }

    // `--pr 12,34` — the parser rejects duplicate flags, so the linked
    // set is one comma-separated value (#10611 provenance column).
    let mut linked: Vec<i64> = Vec::new();
    if let Some(raw) = args.get("pr") {
        for part in raw.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let n = part
                .strip_prefix('#')
                .unwrap_or(part)
                .parse::<i64>()
                .unwrap_or_else(|_| die(2, &format!("argument --pr: invalid PR number {part:?}")));
            if n <= 0 {
                die(
                    2,
                    &format!("argument --pr: PR number must be positive, got {part:?}"),
                );
            }
            if !linked.contains(&n) {
                linked.push(n);
            }
        }
    }

    let gh = GhRunner::system();
    // The REST issue carries `closed_by`, which the broker needs to
    // tell an authorized close from an automated one.
    let issue_json = gh_api(&gh, format!("repos/{repo}/issues/{issue}")).unwrap_or_else(|e| {
        die(
            1,
            &format!("verify-disposition: cannot read issue #{issue} in {repo}: {e}"),
        )
    });
    let prs_json = gh
        .json(&[
            "pr".to_string(),
            "list".to_string(),
            "--repo".to_string(),
            repo.clone(),
            "--state".to_string(),
            "all".to_string(),
            "--limit".to_string(),
            "300".to_string(),
            "--json".to_string(),
            "number,state,isDraft,mergedAt,body".to_string(),
        ])
        .unwrap_or_else(|e| {
            die(
                1,
                &format!("verify-disposition: cannot list PRs in {repo}: {e}"),
            )
        });
    // The 300 newest PRs are not the whole history: #9245 — a draft
    // that still carries the #9155 work — sits below that window. Ask
    // search for bodies naming the issue (a failed search is not
    // evidence of absence, so it never aborts the readback), union by
    // number, then fetch any explicitly linked PR the union lacks.
    let mut prs: Vec<Value> = prs_json.as_array().cloned().unwrap_or_default();
    let has = |prs: &[Value], n: i64| {
        prs.iter()
            .any(|p| p.get("number").and_then(|x| x.as_i64()) == Some(n))
    };
    if let Ok(found) = gh.json(&[
        "pr".to_string(),
        "list".to_string(),
        "--repo".to_string(),
        repo.clone(),
        "--state".to_string(),
        "all".to_string(),
        "--search".to_string(),
        format!("{issue} in:body"),
        "--limit".to_string(),
        "100".to_string(),
        "--json".to_string(),
        "number,state,isDraft,mergedAt,body".to_string(),
    ]) {
        for item in found.as_array().cloned().unwrap_or_default() {
            if let Some(n) = item.get("number").and_then(|n| n.as_i64()) {
                if !has(&prs, n) {
                    prs.push(item);
                }
            }
        }
    }
    let successor = args.get("follow-up-pr").map(|raw| {
        let t = raw.trim();
        let n = t
            .strip_prefix('#')
            .unwrap_or(t)
            .parse::<i64>()
            .unwrap_or_else(|_| {
                die(
                    2,
                    &format!("argument --follow-up-pr: invalid PR number {raw:?}"),
                )
            });
        if n <= 0 {
            die(
                2,
                &format!("argument --follow-up-pr: PR number must be positive, got {raw:?}"),
            );
        }
        n
    });
    // A named successor must be read back like any linked PR.
    let mut wanted = linked.clone();
    if let Some(n) = successor {
        if !wanted.contains(&n) {
            wanted.push(n);
        }
    }
    // #16645: an explicitly named PR is the completion's claim, so
    // its readback row must be the authoritative single-PR read —
    // never a possibly stale list/search union row (the union is
    // first-wins above, and search rows lag merges). Always fetch
    // wanted PRs fresh and replace any union row for them.
    for n in &wanted {
        match gh.json(&[
            "pr".to_string(),
            "view".to_string(),
            n.to_string(),
            "--repo".to_string(),
            repo.clone(),
            "--json".to_string(),
            "number,state,isDraft,mergedAt,body".to_string(),
        ]) {
            Ok(item) => {
                prs.retain(|p| p.get("number").and_then(|x| x.as_i64()) != Some(*n));
                prs.push(item);
            }
            Err(e) => die(
                1,
                &format!("verify-disposition: cannot read linked PR #{n} in {repo}: {e}"),
            ),
        }
    }
    let prs_json = Value::Array(prs);

    let reason = args
        .get("reason")
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    let any_target = args.get("follow-up-task").is_some()
        || args.get("follow-up-issue").is_some()
        || successor.is_some();
    if any_target && reason.is_none() {
        die(
            2,
            "verify-disposition: a follow-up needs a non-blank --reason (why the remainder \
             belongs there)",
        );
    }
    let mut follow_up = Map::new();
    if let Some(raw) = args.get("follow-up-issue") {
        let n = follow_up_issue_number(&raw, &repo).unwrap_or_else(|e| die(2, &e));
        if n == issue {
            die(
                2,
                &format!("argument --follow-up-issue: issue #{n} cannot be its own follow-up"),
            );
        }
        let readback = gh_api(&gh, format!("repos/{repo}/issues/{n}")).unwrap_or_else(|e| {
            die(
                1,
                &format!("verify-disposition: cannot read follow-up issue #{n} in {repo}: {e}"),
            )
        });
        let url = format!("https://github.com/{repo}/issues/{n}");
        if let Value::Object(map) =
            crate::disposition::follow_up_issue(&url, &readback, reason.as_deref().unwrap_or(""))
        {
            follow_up.extend(map);
        }
    }
    if let Some(task) = args.get("follow-up-task") {
        match task.trim().parse::<i64>() {
            Ok(n) if n > 0 => {
                follow_up.insert("task_id".to_string(), json!(n));
            }
            Ok(_) => die(
                2,
                &format!("argument --follow-up-task: task id must be positive, got {task:?}"),
            ),
            Err(_) => die(
                2,
                &format!("argument --follow-up-task: invalid int value {task:?}"),
            ),
        }
    }
    if let Some(n) = successor {
        follow_up.insert("successor_pr".to_string(), json!(n));
    }
    if let Some(reason) = reason {
        if any_target {
            follow_up.insert("reason".to_string(), json!(reason));
        }
    }
    // #16645: the successor is a linked PR for readback purposes —
    // from_gh keeps only linked or body-marked PRs, and a successor
    // whose body carries no marker for the issue was silently
    // dropped, after which the gate rejected the record for the
    // very absence this builder caused ("successor PR is not in
    // the readback").
    let mut effective_linked = linked.clone();
    if let Some(n) = successor {
        if !effective_linked.contains(&n) {
            effective_linked.push(n);
        }
    }
    let record = crate::disposition::from_gh(
        &issue_json,
        &prs_json,
        &effective_linked,
        if follow_up.is_empty() {
            None
        } else {
            Some(Value::Object(follow_up))
        },
        &utcnow_iso(),
    );

    let checked = crate::disposition::parse_record(&record).and_then(|rec| {
        crate::disposition::check(
            &rec,
            Some(issue),
            &linked,
            now_micros() / 1_000_000,
            staleness,
        )
    });

    if args.has("json") {
        print_json(&record);
    } else {
        let verdict = s(&record, "verdict");
        let pulls = record
            .get("pulls")
            .and_then(|p| p.as_array())
            .map(|p| {
                p.iter()
                    .map(|x| {
                        format!(
                            "#{} {} {}",
                            x.get("number").and_then(|n| n.as_i64()).unwrap_or(0),
                            s(x, "state"),
                            if x.get("is_draft").and_then(|d| d.as_bool()).unwrap_or(false) {
                                "draft"
                            } else {
                                ""
                            }
                        )
                        .trim_end()
                        .to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!(
            "issue #{issue} in {repo}: {}",
            record["issue"]["state"].as_str().unwrap_or("?")
        );
        println!("verdict: {verdict}");
        println!(
            "pulls: {}",
            if pulls.is_empty() {
                "none".to_string()
            } else {
                pulls
            }
        );
        println!("checked_at: {}", s(&record, "checked_at"));
        match &checked {
            Ok(()) => println!("gate: would pass (a follow-up task is checked by the broker)"),
            Err(e) => println!("gate: would REJECT — {e}"),
        }
    }
    match checked {
        Ok(()) => 0,
        Err(e) => {
            eprint(&format!("verify-disposition: {e}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{follow_up_issue_number, is_valid_repo_slug};

    #[test]
    fn follow_up_issue_is_a_number_or_a_same_repo_url() {
        assert_eq!(follow_up_issue_number("9400", "o/r"), Ok(9400));
        assert_eq!(follow_up_issue_number("#9400", "o/r"), Ok(9400));
        assert_eq!(
            follow_up_issue_number("https://github.com/o/r/issues/9400", "o/r"),
            Ok(9400)
        );
        assert!(follow_up_issue_number("https://github.com/x/y/issues/9400", "o/r").is_err());
    }

    #[test]
    fn follow_up_issue_rejects_non_positive_spoofed_host_and_trailing_junk() {
        assert!(follow_up_issue_number("0", "o/r").is_err());
        assert!(follow_up_issue_number("-5", "o/r").is_err());
        assert!(follow_up_issue_number("##9400", "o/r").is_err());
        assert!(
            follow_up_issue_number("https://evil.example/github.com/o/r/issues/9400", "o/r")
                .is_err()
        );
        assert!(
            follow_up_issue_number("https://github.com/o/r/issues/9400junk", "o/r").is_err()
        );
        assert_eq!(
            follow_up_issue_number("https://github.com/o/r/issues/9400#issuecomment-1", "o/r"),
            Ok(9400)
        );
    }

    #[test]
    fn repo_slug_rejects_traversal_and_malformed_inputs() {
        assert!(is_valid_repo_slug("developing-today/code"));
        assert!(!is_valid_repo_slug(""));
        assert!(!is_valid_repo_slug("onlyowner"));
        assert!(!is_valid_repo_slug("a/b/c"));
        assert!(!is_valid_repo_slug("../code"));
        assert!(!is_valid_repo_slug("owner/repo name"));
    }
}
