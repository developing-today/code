#!/usr/bin/env bash
# Sources the Worker URL + bearer from Bitwarden BY NAME at runtime
# (names: github-app.backup-worker-url / github-app.backup-worker-bearer;
# see ../config.json). Values pass through the environment only and are
# never written to disk.
set -euo pipefail
# Bitwarden access: the laptop's bws reads ~/.config/bws/access-token
# itself (verified: bare `bws secret list` works there). Export it when
# present; only if a bare bws call would fail, fall back to sourcing a
# bws-env.sh (sandbox convention) — non-fatally.
if [ -z "${BWS_ACCESS_TOKEN:-}" ] && [ -f ~/.config/bws/access-token ]; then
  export BWS_ACCESS_TOKEN="$(cat ~/.config/bws/access-token)"
fi
if ! bws secret list >/dev/null 2>&1; then
  for f in ~/tools/bws-env.sh ~/hatch/tools/bws-env.sh; do
    if [ -f "$f" ]; then source "$f" || true; fi
  done
  if ! bws secret list >/dev/null 2>&1; then
    echo "drain-wrapper: no working Bitwarden (bws) credential: BWS_ACCESS_TOKEN unset, no ~/.config/bws/access-token, and no usable ~/tools/bws-env.sh or ~/hatch/tools/bws-env.sh" >&2
    exit 1
  fi
fi
# Anchor on the resolved script path (#24250): invoking through a
# symlink must run the real tree's drain_queue.py, never a decoy tree's.
script_path="$(readlink -f -- "$0" 2>/dev/null)" || script_path=""
if [[ -z "$script_path" ]]; then
  echo "drain-wrapper.sh: cannot resolve script path" >&2
  exit 1
fi
exec python3 - "$(dirname "$script_path")/../bin/drain_queue.py" <<'PY'
import json, os, subprocess, sys
lst = json.loads(subprocess.run(["bws", "secret", "list"],
                                capture_output=True, text=True).stdout or "[]")
ids = {s["key"]: s["id"] for s in lst}
def get(name):
    r = subprocess.run(["bws", "secret", "get", ids[name]],
                       capture_output=True, text=True)
    return json.loads(r.stdout)["value"]
env = os.environ.copy()
env["GHB_WORKER_URL"] = get("github-app.backup-worker-url")
env["GHB_WORKER_BEARER"] = get("github-app.backup-worker-bearer")
os.execve(sys.executable, [sys.executable, sys.argv[1]], env)
PY
