#!/usr/bin/env python3
"""Offline checks for the protected Hatch HOME profile, never a dispatcher."""

import argparse
import json
from pathlib import Path

from hatch_home_plan import PlanError, missing, oid

ENVIRONMENT = "hatch-home-archive-rehearsal"
MAX_PROFILE_SNAPSHOTS = 2


def check_environment(environment, policies):
    if environment.get("name") != ENVIRONMENT:
        raise PlanError("Dedicated rehearsal environment is missing")
    branches = environment.get("deployment_branch_policy") or {}
    if (
        branches.get("protected_branches") is not False
        or branches.get("custom_branch_policies") is not True
    ):
        raise PlanError("Environment must use an explicit branch policy")
    rules = policies.get("branch_policies", [])
    if policies.get("total_count") != 1 or len(rules) != 1:
        raise PlanError("Exactly one environment deployment ref is required")
    if rules[0].get("name") != "main" or rules[0].get("type") != "branch":
        raise PlanError("Only the main branch may deploy to this environment")
    reviewers = [
        rule
        for rule in environment.get("protection_rules", [])
        if rule.get("type") == "required_reviewers"
    ]
    if (
        len(reviewers) != 1
        or reviewers[0].get("prevent_self_review") is not True
        or not reviewers[0].get("reviewers")
    ):
        raise PlanError("Independent environment review must be required")
    # The reviewer must separately verify disabled admin bypass and leaf
    # credentials in GitHub's settings; absent REST metadata proves neither.


def backlog(
    manifest, source_config, archive_config, source_rows, archive_rows, approved
):
    if (
        not isinstance(approved, list)
        or not 1 <= len(approved) <= MAX_PROFILE_SNAPSHOTS
    ):
        raise PlanError("Rehearsal requires one or two full IDs")
    approvals = {oid(ident) for ident in approved}
    if len(approvals) != len(approved) or approvals != set(
        manifest.get("snapshots", {})
    ):
        raise PlanError("Rehearsal manifest does not exactly match its approvals")
    return missing(manifest, source_config, archive_config, source_rows, archive_rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("environment", type=Path)
    parser.add_argument("branch_policies", type=Path)
    args = parser.parse_args()
    try:
        check_environment(
            json.loads(args.environment.read_bytes()),
            json.loads(args.branch_policies.read_bytes()),
        )
    except PlanError as err:
        raise SystemExit(str(err)) from None
    except (ValueError, KeyError, TypeError, OSError) as err:
        raise SystemExit(f"Rehearsal gate failed: {type(err).__name__}") from None
    print(
        "Explicit main policy and independent reviewer verified; admin bypass and leaf credentials still require review."
    )


if __name__ == "__main__":
    main()
