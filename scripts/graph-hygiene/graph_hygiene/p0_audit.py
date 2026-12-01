"""Playbook P0.3, P0.4, and P0.7 forensic audit & decision-support planners.

- P0.3: Landed root bottlenecks (#9434, #9443, #9491) with optional read-only git proof
  on `main` and live direct/transitive unlock counts. NEVER auto-closes without explicit
  `--allow-close` + verified commit proof.
- P0.4: Parked root #8581 owner decision comment plan (never auto-closes) + closed #9084
  stale dependents (#10155, #10156, #10170, #10171, #10173, #10194, #10253).
- P0.7: Live status audit of all 22 Xaltha close-ready issues, all 10 personal ruleset
  issues, draft PR #16943, and Class [C] #16050 external R2 secret sync.
"""

from __future__ import annotations

from collections.abc import Callable
from datetime import datetime
from pathlib import Path
import subprocess
from typing import Any

from .models import GraphSnapshot, PlannedAction
from .safety import evaluate_issue_safety

P0_4_DECISION_MARKER = "Graph Hygiene Decision Request (`P0.4`)"


def verify_commit_on_main(
    repo_dir: str | Path,
    commit_sha: str,
    target_ref: str = "main",
    runner: Callable[..., subprocess.CompletedProcess[str]] | None = None,
) -> tuple[bool, str]:
    """Strictly read-only git check confirming `commit_sha` exists and is an ancestor of `target_ref`."""
    run = runner or subprocess.run
    repo_path = str(repo_dir)

    exists_proc = run(
        ["git", "-C", repo_path, "cat-file", "-e", f"{commit_sha}^{{commit}}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if exists_proc.returncode != 0:
        return False, f"commit {commit_sha} not found in {repo_path}"

    anc_proc = run(
        ["git", "-C", repo_path, "merge-base", "--is-ancestor", commit_sha, target_ref],
        capture_output=True,
        text=True,
        check=False,
    )
    if anc_proc.returncode == 0:
        return True, f"commit {commit_sha[:10]} verified as ancestor of {target_ref}"
    return False, f"commit {commit_sha[:10]} is NOT an ancestor of {target_ref}"


def plan_p0_3(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    repo_dir: str | Path | None = None,
    allow_close: bool = False,
    git_runner: Callable[..., subprocess.CompletedProcess[str]] | None = None,
) -> list[PlannedAction]:
    """Forensic verification & optional gated close plan for P0.3 landed root bottlenecks."""
    p0_3 = manifest.get("p0_3") or {}
    actions: list[PlannedAction] = []

    for entry in p0_3.get("landed_roots") or []:
        issue_num = int(entry["issue"])
        pr_num = int(entry["pr"])
        commit_sha = str(entry["commit"])
        issue = snapshot.get_issue(issue_num)

        if issue is None or not issue.is_open:
            actions.append(
                PlannedAction(
                    playbook_id="P0.3",
                    action_type="audit_only",
                    issue_number=issue_num,
                    issue_id=issue.id if issue else "",
                    summary=f"P0.3: #{issue_num} is already CLOSED (PR #{pr_num}, {commit_sha[:9]})",
                    params={"state": "CLOSED", "pr": pr_num, "commit": commit_sha},
                    mutates=False,
                    phase=50,
                )
            )
            continue

        direct, transitive = snapshot.transitive_unlocks(issue_num)
        commit_verified = False
        commit_detail = "local --repo-dir not provided (git proof skipped)"
        if repo_dir is not None:
            commit_verified, commit_detail = verify_commit_on_main(
                repo_dir, commit_sha, runner=git_runner
            )

        if allow_close and commit_verified:
            safety = evaluate_issue_safety(
                issue,
                "close_issue",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.3",
                    action_type="close_issue",
                    issue_number=issue_num,
                    issue_id=issue.id,
                    summary=(
                        f"P0.3: close verified landed root #{issue_num} (PR #{pr_num}, "
                        f"{commit_sha[:9]} on main; unlocks {len(direct)} direct / "
                        f"{len(transitive)} transitive open issues)"
                    ),
                    params={
                        "state_reason": "COMPLETED",
                        "pr": pr_num,
                        "commit": commit_sha,
                        "commit_verified": True,
                        "commit_detail": commit_detail,
                        "direct_unlocks": direct,
                        "transitive_unlocks": transitive,
                    },
                    reversible=True,
                    mutates=True,
                    safety=safety,
                    phase=50,
                )
            )
        else:
            gate_note = (
                "requires --allow-close and verified --repo-dir git proof before closing"
                if not allow_close
                else f"close BLOCKED: {commit_detail}"
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.3",
                    action_type="audit_only",
                    issue_number=issue_num,
                    issue_id=issue.id,
                    summary=(
                        f"P0.3: forensic audit #{issue_num} (PR #{pr_num}, {commit_sha[:9]}; "
                        f"{commit_detail}; unlocks {len(direct)} direct / {len(transitive)} "
                        f"transitive open issues) — {gate_note}"
                    ),
                    params={
                        "pr": pr_num,
                        "commit": commit_sha,
                        "commit_verified": commit_verified,
                        "commit_detail": commit_detail,
                        "direct_unlock_count": len(direct),
                        "transitive_unlock_count": len(transitive),
                        "direct_unlocks": direct,
                        "transitive_unlocks": transitive,
                        "allow_close_requested": allow_close,
                    },
                    mutates=False,
                    phase=50,
                )
            )

    return actions


def plan_p0_4(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    post_decision_comment: bool = False,
) -> list[PlannedAction]:
    """Plan P0.4 owner decision comment for #8581 and audit closed #9084 dependents."""
    p0_4 = manifest.get("p0_4") or {}
    actions: list[PlannedAction] = []

    parked_num = int(p0_4.get("parked_root", 8581))
    parked_issue = snapshot.get_issue(parked_num)
    if parked_issue is not None and parked_issue.is_open:
        direct, transitive = snapshot.transitive_unlocks(parked_num)
        comment_body = (
            f"### {P0_4_DECISION_MARKER}\n\n"
            f"`#{parked_num}` is currently parked while natively blocking "
            f"**{len(direct)} direct** ({', '.join(f'#{n}' for n in direct)}) and "
            f"**{len(transitive)} transitive** open issues.\n\n"
            f"Please choose one path (automation will not auto-close this issue):\n"
            f"1. **Unpark** `#{parked_num}` and assign an active execution slice.\n"
            f"2. **Decouple** downstream issues that do not strictly require `#{parked_num}`.\n"
            f"3. **Close / Supersede** `#{parked_num}` if already replaced by a newer tracker.\n"
        )
        already_posted = any(
            P0_4_DECISION_MARKER in c.body for c in parked_issue.comments
        )
        if post_decision_comment and already_posted:
            actions.append(
                PlannedAction(
                    playbook_id="P0.4",
                    action_type="audit_only",
                    issue_number=parked_num,
                    issue_id=parked_issue.id,
                    summary=(
                        f"P0.4: owner decision comment already posted on parked root #{parked_num} "
                        "(idempotent skip)"
                    ),
                    params={
                        "already_posted": True,
                        "marker": P0_4_DECISION_MARKER,
                        "direct_unlock_count": len(direct),
                        "transitive_unlock_count": len(transitive),
                        "direct_unlocks": direct,
                        "transitive_unlocks": transitive,
                    },
                    mutates=False,
                    phase=50,
                )
            )
        elif post_decision_comment:
            safety = evaluate_issue_safety(
                parked_issue,
                "add_comment",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                allow_user_review_non_destructive=True,
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.4",
                    action_type="add_comment",
                    issue_number=parked_num,
                    issue_id=parked_issue.id,
                    summary=(
                        f"P0.4: post owner decision options comment on parked root #{parked_num} "
                        f"(blocks {len(direct)} direct / {len(transitive)} transitive)"
                    ),
                    params={
                        "body": comment_body,
                        "direct_unlocks": direct,
                        "transitive_unlocks": transitive,
                    },
                    reversible=False,
                    mutates=True,
                    safety=safety,
                    phase=50,
                )
            )
        else:
            actions.append(
                PlannedAction(
                    playbook_id="P0.4",
                    action_type="audit_only",
                    issue_number=parked_num,
                    issue_id=parked_issue.id,
                    summary=(
                        f"P0.4: parked root #{parked_num} blocks {len(direct)} direct / "
                        f"{len(transitive)} transitive open issues (owner decision comment ready; "
                        "pass --post-decision-comment to post)"
                    ),
                    params={
                        "direct_unlock_count": len(direct),
                        "transitive_unlock_count": len(transitive),
                        "direct_unlocks": direct,
                        "transitive_unlocks": transitive,
                        "prepared_comment": comment_body,
                    },
                    mutates=False,
                    phase=50,
                )
            )

    closed_root = int(p0_4.get("closed_root", 9084))
    for dep_num in (int(n) for n in (p0_4.get("closed_root_dependents") or [])):
        dep_issue = snapshot.get_issue(dep_num)
        if dep_issue is None or not dep_issue.is_open:
            continue
        has_stale_closed_root = any(
            b.number == closed_root and b.is_closed for b in dep_issue.blocked_by
        )
        open_blockers = [b.number for b in dep_issue.open_blockers]
        actions.append(
            PlannedAction(
                playbook_id="P0.4",
                action_type="audit_only",
                issue_number=dep_num,
                issue_id=dep_issue.id,
                summary=(
                    f"P0.4: #{dep_num} dependent of closed #{closed_root} — "
                    f"stale_edge={has_stale_closed_root}, open_blockers={open_blockers} "
                    f"({'silently unblocked -> P0.5/P1.2' if not open_blockers else 'still blocked -> P1.2 prune only'})"
                ),
                params={
                    "closed_root": closed_root,
                    "has_stale_closed_root_edge": has_stale_closed_root,
                    "open_blockers": open_blockers,
                    "silently_unblocked": len(open_blockers) == 0,
                },
                mutates=False,
                phase=50,
            )
        )

    return actions


def plan_p0_7(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
) -> list[PlannedAction]:
    """Live status audit for P0.7 Xaltha close-ready, personal rulesets, PR #16943, and #16050."""
    p0_7 = manifest.get("p0_7") or {}
    actions: list[PlannedAction] = []

    for num in (int(x) for x in (p0_7.get("xaltha_close_ready_issues") or [])):
        issue = snapshot.get_issue(num)
        if issue is None or not issue.is_open:
            actions.append(
                PlannedAction(
                    playbook_id="P0.7",
                    action_type="audit_only",
                    issue_number=num,
                    issue_id=issue.id if issue else "",
                    summary=f"P0.7: Xaltha close-ready #{num} already CLOSED",
                    params={"category": "xaltha_close_ready", "state": "CLOSED"},
                    mutates=False,
                    phase=50,
                )
            )
        else:
            has_review = "user/review" in issue.label_set
            actions.append(
                PlannedAction(
                    playbook_id="P0.7",
                    action_type="audit_only",
                    issue_number=num,
                    issue_id=issue.id,
                    summary=(
                        f"P0.7: Xaltha close-ready #{num} still OPEN"
                        + (
                            " [user/review — DO NOT auto-close]"
                            if has_review
                            else " [audit-only]"
                        )
                    ),
                    params={
                        "category": "xaltha_close_ready",
                        "state": "OPEN",
                        "user_review": has_review,
                        "labels": issue.labels,
                    },
                    mutates=False,
                    phase=50,
                )
            )

    for num in (int(x) for x in (p0_7.get("personal_ruleset_issues") or [])):
        issue = snapshot.get_issue(num)
        state = "OPEN" if (issue is not None and issue.is_open) else "CLOSED"
        actions.append(
            PlannedAction(
                playbook_id="P0.7",
                action_type="audit_only",
                issue_number=num,
                issue_id=issue.id if issue else "",
                summary=f"P0.7: personal ruleset record #{num} is {state}",
                params={"category": "personal_ruleset", "state": state},
                mutates=False,
                phase=50,
            )
        )

    for pr_entry in p0_7.get("draft_prs") or []:
        pr_num = int(pr_entry["pr"])
        pr_obj = snapshot.pull_requests.get(pr_num)
        pr_state = pr_obj.get("state", "UNKNOWN") if pr_obj else "NOT_IN_OPEN_SNAPSHOT"
        is_draft = bool(pr_obj.get("is_draft", True)) if pr_obj else None
        actions.append(
            PlannedAction(
                playbook_id="P0.7",
                action_type="audit_only",
                issue_number=pr_num,
                issue_id=str(pr_obj.get("id", "")) if pr_obj else "",
                summary=(
                    f"P0.7: PR #{pr_num} (refs #{pr_entry.get('refs_issue')}) "
                    f"state={pr_state}, is_draft={is_draft}"
                ),
                params={
                    "category": "draft_pr",
                    "pr": pr_num,
                    "refs_issue": pr_entry.get("refs_issue"),
                    "downstream": pr_entry.get("downstream") or [],
                    "state": pr_state,
                    "is_draft": is_draft,
                },
                mutates=False,
                phase=50,
            )
        )

    secret_num = int(p0_7.get("external_secret_sync_issue", 16050))
    secret_issue = snapshot.get_issue(secret_num)
    secret_state = (
        "OPEN" if (secret_issue is not None and secret_issue.is_open) else "CLOSED"
    )
    actions.append(
        PlannedAction(
            playbook_id="P0.7",
            action_type="audit_only",
            issue_number=secret_num,
            issue_id=secret_issue.id if secret_issue else "",
            summary=(
                f"P0.7: #{secret_num} (Class [C] external R2 secret sync) is {secret_state} "
                "— requires repo-admin secrets update, never auto-mutate"
            ),
            params={"category": "class_c_external_secret_sync", "state": secret_state},
            mutates=False,
            phase=50,
        )
    )

    return actions


def plan_p0_audit(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    repo_dir: str | Path | None = None,
    allow_close: bool = False,
    post_decision_comment: bool = False,
    git_runner: Callable[..., subprocess.CompletedProcess[str]] | None = None,
) -> list[PlannedAction]:
    """Run all P0.3, P0.4, and P0.7 audit planners."""
    actions: list[PlannedAction] = []
    actions.extend(
        plan_p0_3(
            snapshot,
            manifest,
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            repo_dir=repo_dir,
            allow_close=allow_close,
            git_runner=git_runner,
        )
    )
    actions.extend(
        plan_p0_4(
            snapshot,
            manifest,
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            post_decision_comment=post_decision_comment,
        )
    )
    actions.extend(plan_p0_7(snapshot, manifest))
    return actions
