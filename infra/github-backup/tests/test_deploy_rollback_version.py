#!/usr/bin/env python3
"""test_deploy_rollback_version.py — regression tests for #3475.

The original hazard: deploy.mjs's normal flow deployed the uploaded
version, then set the Worker secrets — and `wrangler secret put`
created and deployed a NEW version carrying the bindings, so the
version the script advertised was the PRE-secrets version: rolling
back to it would restore a Worker without the runtime configuration
its authenticated endpoints need. The --deploy-version (rollback)
path never provisioned secrets at all.

Converted to cf under the wrangler ban (#35124), the normal flow
uploads the version WITH its secrets (--secrets-file on
`cf workers versions create`, resolved from Bitwarden by name), so
the uploaded version is born configured and is itself the sound
rollback target — advertised only after a deployments re-read
confirms it at 100% (#6507: if the re-read cannot confirm it, the
run fails non-zero with the rollback target reported UNKNOWN). The
rollback path verifies BEFORE deploying (a version's bindings cannot
be added after the fact): a target missing the required secret
bindings is refused with the roll-forward remedy named; a configured
target deploys as-is via `cf workers deployments create`.

Drives the real deploy.mjs (node) with stubbed bws/cf/git
executables on PATH. The cf stub is stateful: `deployments create`
records the live version, and `deployments list` reports it — or,
under STUB_AFTER_DEPLOY, an empty / failing / split / garbage answer
for the #6507 cases. Mock secret values are stubs; a check asserts
they never reach stdout or stderr.

Run: python3 infra/github-backup/tests/test_deploy_rollback_version.py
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
            "FAIL test_deploy_rollback_version.py: node is not on PATH and GITHUB_BACKUP_REQUIRE_NODE=1"
        )
        sys.exit(1)
    print(
        "SKIP test_deploy_rollback_version.py: node is not on PATH; it drives the real deploy.mjs"
    )
    sys.exit(0)

PASS = []


def check(name, ok):
    PASS.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name)


BWS_STUB = """#!/bin/sh
echo "bws $@" >> "$STUB_LOG"
echo '[{"key":"cloudflare.api-token-day-to-day","value":"stub-token"},\
{"key":"github-app.backup-worker-bearer","value":"stub-bearer-value"},\
{"key":"github-app.backup-webhook-secret","value":"stub-webhook-value"}]'
exit 0
"""

CF_STUB = """#!/bin/sh
echo "cf $@" >> "$STUB_LOG"
case "$1 $2 $3" in
  "workers versions list")
    echo '[{"id":"uploaded-v1","annotations":{"workers/tag":"git-0123456789ab"},"created_on":"2026-01-01T00:00:00Z"}]';;
  "workers deployments create")
    echo "$@" | grep -o '"version_id":"[^"]*"' | head -1 | cut -d'"' -f4 > "$STUB_STATE/live"
    echo created;;
  "workers versions create")
    echo created;;
  "workers deployments list")
    live=$(cat "$STUB_STATE/live" 2>/dev/null)
    mode="${STUB_AFTER_DEPLOY-unset}"
    if [ "$mode" = "READFAIL" ]; then
      echo "stub: deployments list failed" >&2
      exit 1
    elif [ "$mode" = "SPLIT" ]; then
      echo '{"deployments":[{"created_on":"2026-01-02T00:00:00Z","versions":[{"version_id":"a","percentage":50},{"version_id":"b","percentage":50}]}]}'
    elif [ "$mode" = "GARBAGE" ]; then
      echo 'not json'
    elif [ "$mode" = "" ]; then
      echo '{"deployments":[]}'
    elif [ -n "$live" ]; then
      echo "{\\"deployments\\":[{\\"created_on\\":\\"2026-01-02T00:00:00Z\\",\\"versions\\":[{\\"version_id\\":\\"$live\\",\\"percentage\\":100}]}]}"
    else
      echo '{"deployments":[]}'
    fi;;
  "workers versions get")
    if [ "$4" = "old-v9" ] || [ "$4" = "uploaded-v1" ]; then
      echo '{"bindings":[{"name":"DRAIN_BEARER","type":"secret_text"},{"name":"GITHUB_WEBHOOK_SECRET","type":"secret_text"}]}'
    else
      echo '{"bindings":[]}'
    fi;;
esac
exit 0
"""

GIT_STUB = """#!/bin/sh
echo "git $@" >> "$STUB_LOG"
echo '0123456789abcdef0123456789abcdef01234567'
exit 0
"""


def run_deploy(args, extra_env=None):
    root = tempfile.mkdtemp(prefix="ghb-deploy-rollback-test-")
    stub_bin = os.path.join(root, "bin")
    state = os.path.join(root, "state")
    os.makedirs(stub_bin)
    os.makedirs(state)
    for name, body in (
        ("bws", BWS_STUB),
        ("cf", CF_STUB),
        ("git", GIT_STUB),
    ):
        path = os.path.join(stub_bin, name)
        with open(path, "w") as f:
            f.write(body)
        os.chmod(path, 0o755)
    log = os.path.join(root, "stub.log")
    env = {
        **os.environ,
        "PATH": stub_bin + os.pathsep + os.environ["PATH"],
        "CLOUDFLARE_ACCOUNT_ID": "stub-account",
        "STUB_LOG": log,
        "STUB_STATE": state,
        **(extra_env or {}),
    }
    proc = subprocess.run(
        ["node", DEPLOY, *args], env=env, capture_output=True, text=True, timeout=60
    )
    calls = ""
    if os.path.exists(log):
        with open(log) as f:
            calls = f.read()
    return proc, calls


# 1. normal deploy: the upload carries the secrets, so the uploaded
# version itself is the configured live version once confirmed.
proc, calls = run_deploy([])
check("normal: exit 0", proc.returncode == 0)
check(
    "normal: version uploaded with its secrets file",
    "cf workers versions create" in calls and "--secrets-file" in calls,
)
check(
    "normal: deployments create of the upload happened",
    "cf workers deployments create" in calls
    and '"version_id":"uploaded-v1"' in calls,
)
check(
    "normal: advertised live version is the uploaded (configured) version",
    "at version uploaded-v1" in proc.stdout,
)
check(
    "normal: no secret-put successor step exists anymore",
    "secret put" not in calls and "secrets update" not in calls,
)
check(
    "normal: no mock secret value in output",
    "stub-bearer-value" not in proc.stdout + proc.stderr
    and "stub-webhook-value" not in proc.stdout + proc.stderr,
)

# 2. rollback of a CONFIGURED version deploys as-is, verified first
proc, calls = run_deploy(["--deploy-version", "old-v9"])
check("rollback: exit 0", proc.returncode == 0)
check(
    "rollback: bindings verified before deploying",
    "cf workers versions get old-v9" in calls
    and calls.find("cf workers versions get old-v9")
    < calls.find("cf workers deployments create"),
)
check(
    "rollback: deployments create at 100%",
    "cf workers deployments create" in calls and '"version_id":"old-v9"' in calls,
)
check(
    "rollback: no secrets-file upload (a configured version needs none)",
    "versions create" not in calls,
)
check(
    "rollback: advertised live version is the target, verified",
    "at version old-v9" in proc.stdout and "verified" in proc.stdout,
)
check(
    "rollback: no mock secret value in output",
    "stub-bearer-value" not in proc.stdout + proc.stderr
    and "stub-webhook-value" not in proc.stdout + proc.stderr,
)

# 3. rollback of an UNCONFIGURED version is refused before any deploy
proc, calls = run_deploy(["--deploy-version", "bare-v1"])
check("unconfigured: non-zero exit", proc.returncode != 0)
check(
    "unconfigured: error names the missing bindings and the refusal",
    "DRAIN_BEARER" in proc.stderr and "refusing to roll back" in proc.stderr,
)
check("unconfigured: no deployments create happened", "deployments create" not in calls)
check("unconfigured: no versions create attempted", "versions create" not in calls)

# 4. #6507: when the post-deploy re-read cannot confirm the uploaded
# version as live, it must NOT be advertised as live or as the
# rollback target; the run fails non-zero naming the problem.
for label, mode in (
    ("empty deployments list", ""),
    ("deployments list read failure", "READFAIL"),
    ("no version at 100% (split rollout)", "SPLIT"),
    ("unparseable deployments output", "GARBAGE"),
):
    proc, calls = run_deploy([], {"STUB_AFTER_DEPLOY": mode})
    out = proc.stdout + proc.stderr
    check("indeterminate (%s): non-zero exit" % label, proc.returncode != 0)
    check(
        "indeterminate (%s): rollback target reported UNKNOWN" % label,
        "UNKNOWN" in proc.stderr,
    )
    check(
        "indeterminate (%s): no live: line advertising the upload" % label,
        not any(ln.startswith("live:") for ln in proc.stdout.splitlines()),
    )
    check(
        "indeterminate (%s): no mock secret value in output" % label,
        "stub-bearer-value" not in out and "stub-webhook-value" not in out,
    )

print(f"\n{sum(1 for _, ok in PASS if ok)}/{len(PASS)} checks passed")
sys.exit(0 if all(ok for _, ok in PASS) else 1)
