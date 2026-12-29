#!/usr/bin/env python3
"""test_deploy_dry_run.py — regression tests for #3474.

deploy.mjs checked --deploy-version before --dry-run, and the
deploy-version branch creates a deployment WITHOUT any dry-run preview,
so `deploy.mjs --dry-run --deploy-version <id>` — the apparent rollback
preview — performed a real 100% deployment. The fix rejects the
combination before any bws/cf invocation.

Drives the real deploy.mjs (node) with stubbed bws/cf/git
executables on PATH that log every invocation:

  --dry-run --deploy-version -> non-zero exit, error names the
                                combination, NO cf (and no bws)
                                invocation at all
  --deploy-version alone     -> exit 0, cf workers deployments
                                create at 100% invoked (rollback path
                                intact; the stub answers versions get
                                with a configured version, per #3475's
                                verify-before-deploy contract)
  --dry-run alone            -> exit 0, cf deploy --dry-run invoked,
                                no deployments create

Run: python3 infra/github-backup/tests/test_deploy_dry_run.py
"""

import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
DEPLOY = os.path.abspath(os.path.join(HERE, "..", "worker", "deploy.mjs"))

# #14267: these tests drive the real deploy.mjs with node. On a host
# without node (e.g. the fleet-command executor image) skip with a named
# reason instead of dying on FileNotFoundError and aborting every later
# test file. CI sets GITHUB_BACKUP_REQUIRE_NODE=1 so a missing node
# fails there rather than skipping.
if shutil.which("node") is None:
    if os.environ.get("GITHUB_BACKUP_REQUIRE_NODE") == "1":
        print(
            "FAIL test_deploy_dry_run.py: node is not on PATH and GITHUB_BACKUP_REQUIRE_NODE=1"
        )
        sys.exit(1)
    print(
        "SKIP test_deploy_dry_run.py: node is not on PATH; it drives the real deploy.mjs"
    )
    sys.exit(0)

PASS = []


def check(name, ok):
    PASS.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name)


STUB = """#!/bin/sh
echo "$(basename "$0") $@" >> "$STUB_LOG"
case "$(basename "$0")" in
  bws) echo '[{"key":"cloudflare.api-token-day-to-day","value":"stub-token"}]';;
  cf) case "$1 $2 $3" in
              "workers versions get") echo '{"bindings":[{"name":"DRAIN_BEARER","type":"secret_text"},{"name":"GITHUB_WEBHOOK_SECRET","type":"secret_text"}]}';;
              *) echo '{}';;
            esac;;
  git) echo '0123456789abcdef0123456789abcdef01234567';;
esac
exit 0
"""


def run_deploy(args):
    root = tempfile.mkdtemp(prefix="ghb-deploy-test-")
    stub_bin = os.path.join(root, "bin")
    os.makedirs(stub_bin)
    for name in ("bws", "cf", "git"):
        path = os.path.join(stub_bin, name)
        with open(path, "w") as f:
            f.write(STUB)
        os.chmod(path, 0o755)
    log = os.path.join(root, "stub.log")
    env = {
        **os.environ,
        "PATH": stub_bin + os.pathsep + os.environ["PATH"],
        "CLOUDFLARE_ACCOUNT_ID": "stub-account",
        "STUB_LOG": log,
    }
    proc = subprocess.run(
        ["node", DEPLOY, *args], env=env, capture_output=True, text=True, timeout=60
    )
    calls = ""
    if os.path.exists(log):
        with open(log) as f:
            calls = f.read()
    return proc, calls


# 1. the dangerous combination is rejected before anything runs
proc, calls = run_deploy(["--dry-run", "--deploy-version", "version-stub"])
check("combo: non-zero exit", proc.returncode != 0)
check(
    "combo: error names --dry-run and --deploy-version",
    "--dry-run" in proc.stderr and "--deploy-version" in proc.stderr,
)
check("combo: no cf invocation", "cf " not in calls)
check("combo: no bws invocation", "bws" not in calls)

# 2. argument order does not matter
proc, calls = run_deploy(["--deploy-version", "version-stub", "--dry-run"])
check("combo-reversed: non-zero exit", proc.returncode != 0)
check("combo-reversed: no cf invocation", "cf " not in calls)

# 3. the ordinary rollback path is unchanged
proc, calls = run_deploy(["--deploy-version", "version-stub"])
check("rollback: exit 0", proc.returncode == 0)
check(
    "rollback: deployments create at 100%",
    "cf workers deployments create" in calls
    and '"version_id":"version-stub"' in calls
    and '"percentage":100' in calls,
)

# 4. plain --dry-run still validates without deploying
proc, calls = run_deploy(["--dry-run"])
check("dry-run: exit 0", proc.returncode == 0)
check(
    "dry-run: cf deploy --dry-run invoked", "cf deploy --dry-run" in calls
)
check("dry-run: no deployments create", "deployments create" not in calls)

print(f"\n{sum(1 for _, ok in PASS if ok)}/{len(PASS)} checks passed")
sys.exit(0 if all(ok for _, ok in PASS) else 1)
