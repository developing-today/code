//! Lane 0640-FT scratch driver — NOT for landing.
//! Second real error-string trace for developing-today/code#16674,
//! run end-to-end through the landed C8-E interfaces only
//! (c8_fingerprint / c8_first_observed / c8_provenance / c8_unpushed).
//! Every input record below was gathered firsthand from live,
//! authorized sources (GitHub Actions + PR records via the fleet
//! route) on 2026-11-29/30; each cites its source inline.

use std::collections::BTreeSet;

use atlas_core::c8_fingerprint::{
    ErrorFingerprint, ErrorOccurrence, InvestigationFindings, RejectedCandidate,
    build_bundle_with_findings,
};
use atlas_core::c8_first_observed::{FirstObservedQuery, TelemetryOccurrence, search_first_observed};
use atlas_core::c8_provenance::{CommitRecord, PullRequestRecord, join_commit_provenance};
use atlas_core::c8_unpushed::{WorktreeStateReport, derive_unpushed_check};

/// The exact error string, verbatim from the failing job log
/// (dezren39/darwin-nix run 46315904481, job 141512737138,
/// log line timestamped 2026-11-29T22:31:30.7230670Z).
const QUERY: &str = "FAIL: agent wrapper store path not found in the install block";

#[test]
fn trace_16674_second_error_string() {
    // ---- Step 1: accept the string + its source record; fingerprint.
    let fingerprint = ErrorFingerprint::of(QUERY);
    let occurrence = ErrorOccurrence::new(
        QUERY,
        "github-actions:dezren39/darwin-nix/run/46315904481/job/141512737138",
        "2026-11-29T22:31:30.7230670Z",
    );

    // ---- Step 2: first-observed search over retained telemetry.
    // Gathered coverage: every dezren39/darwin-nix Actions run of the
    // mcpx-agent-restart check from the wiring change that created the
    // emitter (PR #2363, merged 2026-11-29T20:46:42Z) through the first
    // post-fix main run: jobs 141512737138 (FAIL, this occurrence),
    // 141522763593 (success, no occurrence), 141534011191 (success, no
    // occurrence). The retention floor is the emitter's birth: the
    // string cannot occur in this telemetry before the check existed
    // in this form.
    let scope = "github-actions:dezren39/darwin-nix".to_string();
    let records = vec![TelemetryOccurrence {
        occurrence: occurrence.clone(),
        scope: scope.clone(),
    }];
    let query = FirstObservedQuery {
        fingerprint: fingerprint.clone(),
        window_start: Some("2026-11-29T20:46:42Z".to_string()),
        window_end: Some("2026-11-30T00:00:00Z".to_string()),
        retention_floor: Some("2026-11-29T20:46:42Z".to_string()),
        authorized_scopes: BTreeSet::from([scope]),
    };
    let search = search_first_observed(&records, &query);
    println!("FIRST-OBSERVED-SEARCH {}", serde_json::to_string_pretty(&search).unwrap());

    // ---- Steps 3-4: provenance joins (commit -> PR -> issue).
    // PR records as read from the GitHub API (titles/bodies verbatim).
    let pr2363 = PullRequestRecord {
        repo: "dezren39/darwin-nix".to_string(),
        number: 2363,
        title: "fix(checks): keep mcpx-agent-restart from building the checked mcpx".to_string(),
        body: BODY_2363.to_string(),
        commit_shas: vec!["02441e3596f1b1668f5d167b1440bcb4ff6f84bd".to_string()],
        merge_commit_sha: Some("8ad83acffe9c042db4c0d687c0c6de95af756da8".to_string()),
    };
    let pr2364 = PullRequestRecord {
        repo: "dezren39/darwin-nix".to_string(),
        number: 2364,
        title: "fix(checks): realise the mcpx agent wrapper in the mcpx-agent-restart check".to_string(),
        body: BODY_2364.to_string(),
        commit_shas: vec!["2cbebd8ea3a263bd2f775ae3cb8ce282fa1f1e36".to_string()],
        merge_commit_sha: Some("07c27ad12391b91610d09cb16d79785fa9e557c7".to_string()),
    };
    let prs = vec![pr2363, pr2364];
    let authorized: BTreeSet<String> = BTreeSet::from([
        "dezren39/darwin-nix".to_string(),
        "developing-today/code".to_string(),
    ]);
    // Queue-task records (#9073-#9075 fields): none supplied — the
    // queue broker is unreachable from this seat (#16762), so queue
    // history is unavailable and the joins record that as gaps.
    // (a) The change the failing run was built from: main @ the merge
    //     of PR #2363 — the wiring change that introduced the failure.
    let introducing = CommitRecord {
        repo: "dezren39/darwin-nix".to_string(),
        sha: "8ad83acffe9c042db4c0d687c0c6de95af756da8".to_string(),
    };
    let join_a = join_commit_provenance(&introducing, &prs, &[], Some(&authorized));
    // (b) The fixing change: PR #2364's head commit.
    let fixing = CommitRecord {
        repo: "dezren39/darwin-nix".to_string(),
        sha: "2cbebd8ea3a263bd2f775ae3cb8ce282fa1f1e36".to_string(),
    };
    let join_b = join_commit_provenance(&fixing, &prs, &[], Some(&authorized));
    println!("JOIN-INTRODUCING {}", serde_json::to_string_pretty(&join_a).unwrap());
    println!("JOIN-FIXING {}", serde_json::to_string_pretty(&join_b).unwrap());

    let mut edges = join_a.edges.clone();
    edges.extend(join_b.edges.clone());
    let mut candidates = Vec::new();
    if let Some(c) = join_a.candidate_change(&introducing) {
        candidates.push(c);
    }
    if let Some(c) = join_b.candidate_change(&fixing) {
        candidates.push(c);
    }

    // ---- Step 5: unpushed-final-commit check, from the authoritative
    // source for the fixing worktree: GitHub's own PR record, whose
    // head was hosted on origin and whose merge commit is on main.
    let reports = vec![WorktreeStateReport {
        source: "github: pull request dezren39/darwin-nix#2364 head/merge record".to_string(),
        reported_at: "2026-11-30T00:03:23Z".to_string(),
        session_id: None,
        repo: Some("dezren39/darwin-nix".to_string()),
        head_commit: Some("2cbebd8ea3a263bd2f775ae3cb8ce282fa1f1e36".to_string()),
        head_pushed: Some(true),
    }];
    let feed = derive_unpushed_check(&reports, Some(&authorized));
    println!("UNPUSHED-FEED {}", serde_json::to_string_pretty(&feed).unwrap());

    // ---- Step 6: assemble the evidence bundle.
    let findings = InvestigationFindings {
        candidate_changes: candidates,
        rejected_candidates: vec![RejectedCandidate {
            candidate_id: "dezren39/darwin-nix:commit/51480c630".to_string(),
            reason: "the same tracker's other landed change (PR #2337, flock signature fix) was considered and rejected: it touches neither flake.nix check wiring nor the install block, and its provenance chain leads to the deploy-services flock failure, not to this error string".to_string(),
        }],
        unpushed_commit_check: feed.check.clone(),
        next_action: Some("none: the traced failure is fixed (PR #2364 merged 2026-11-29T22:51:47Z) and verified on main (run 46322572637, job 141534011191, all four scenarios pass); this bundle discharges #16674's remaining acceptance item".to_string()),
    };
    let bundle = build_bundle_with_findings(
        QUERY,
        &[occurrence],
        &edges,
        Some("2026-11-29T20:46:42Z"),
        &findings,
    );
    println!("EVIDENCE-BUNDLE {}", serde_json::to_string_pretty(&bundle).unwrap());
    println!("TRACE-16674-DONE");
}

const BODY_2363: &str = r###"Fixes #2362

## Root cause (from run 46289248644's log, read firsthand)

The run's only failed job was `nix build (aarch64-darwin) mcpx-agent-restart`. Two distinct mcpx derivations were in that job's build graph:

- `lza2ydn7…-mcpx.drv` — built **with** the full Go suite; `internal/e2e` hit `panic: test timed out after 30m0s` (the supervisor-attach hang, code#16797 cluster).
- `6d3ilshm…-mcpx.drv` — the `doCheck = false` runtime the check intends to use.

The check passes the host's activation script texts through `pkgs.writeText` **with their string context intact**, so the check's build graph includes every store path the whole host's activation scripts reference — the checked mcpx build enters through other references in the same texts (and openchamber-serve along with it), not through `services.mcpx.package`. The existing `doCheck = false` override therefore cannot keep the suite out of this check, which is exactly the failure the override's comment says it exists to prevent.

## Fix

- Write both activation texts with `builtins.unsafeDiscardStringContext`, so they carry no build dependencies. The test asserts on the text; its content is unchanged.
- Depend explicitly on the one path the test executes from: the install block copies from the (forced) `services.mcpx.package` output, so the build script references `${mcpx-runtime}` directly.

The separate mcpx check still runs the complete Go suite; nothing is skipped or disabled — this check simply stops building a duplicate of it. The test script itself is untouched.

## Verification

This PR's own flake-checks run is the verification of record: the `mcpx-agent-restart` job should now build only the unchecked runtime and pass, and its build log should show exactly one mcpx derivation. I will read that job's log before asking for merge.

<!-- pm-metadata:start -->
```json
{
  "direct_parent": null,
  "links": [],
  "lineage": {
    "design": null,
    "roadmap_item": null,
    "priority": null
  },
  "pm_meta": 1,
  "provenance": {
    "queue_id": null,
    "scheduled_start": null,
    "picked_up_at": null,
    "work_started_at": null,
    "created_at": "2026-11-29T19:02:04Z",
    "session_id": null,
    "lane": null,
    "host": "htch-runtime",
    "worktree": "/home/hatch",
    "model": null,
    "lane_start_issues": [],
    "workspace_ref": {
      "kind": "worktree",
      "id": "/home/hatch",
      "repo": "dezren39/darwin-nix",
      "branch": "main",
      "sha": "010b47d1c4cecdcd1b7d6ea260b7c9b0a61fb89e"
    },
    "auth_subject": "felix",
    "stamped_by": "fleet 0.1.0 (native)"
  }
}
```
<!-- pm-metadata:end -->
"###;
const BODY_2364: &str = r###"Fixes the `mcpx-agent-restart` check failure executed on current main in run 46315904481 (job 141512737138): `FAIL: agent wrapper store path not found in the install block`.

Root cause: the #2362 wiring writes the host's activation texts with `unsafeDiscardStringContext` and keeps only the runtime package realised, on the assumption that the install block copies from the package path. The module's install block (developing-today/code `pkgs/mcpx/modules/darwin.nix`) copies from `${agent}` — a `writeShellScript "mcpx"` wrapper — and `mcpx-agent-restart.test.sh` extracts that wrapper path and requires it to exist. Discarded context left the wrapper in nobody's closure, so the test dies in ~0.1s on a clean store.

Change (flake.nix, check wiring only): recover the wrapper's derivation from the extra-activation text's string context (`builtins.getContext`), keep only the `-mcpx.drv` entry, and re-attach just that context (`builtins.appendContext`) to the discarded text before `writeText`. The wrapper is a shell script over the already-realised (doCheck=false) runtime, so the host graph — and the second checked mcpx build behind the 30-minute Go timeout — stays out.

Verification: workflow_dispatch `flake checks build` run on this branch; the `nix build (aarch64-darwin) mcpx-agent-restart` job is the gate. Record on #2312 (claim 7263825214, red verdict 7263771596).

Refs dezren39/darwin-nix#2312.
"###;
