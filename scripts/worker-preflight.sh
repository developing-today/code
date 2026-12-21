#!/usr/bin/env bash
# Usage: worker-preflight.sh
# Operator preflight: verifies this Git worktree is safe for worker Git operations.
# Checks the origin/main shadow branch and the integrity of the tracked
# .opencode/opencode.jsonc working copy (conflict markers or a dramatically
# truncated file would silently disable every routed model; see #21937).
# Accepts no positional arguments.

set -euo pipefail

if [[ $# -ne 0 ]]; then
  # Do not echo the arguments: a newline-bearing argument would forge
  # a clean verdict line in this diagnostic (#23879).
  printf 'worker-preflight: usage error: unexpected argument(s)\n' >&2
  printf 'usage: worker-preflight.sh\n' >&2
  exit 2
fi

# Caller-set git redirection variables would make every check below
# certify some other tree than the cwd worktree (#23879).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

repo_root="$(git rev-parse --show-toplevel 2>/dev/null)" || {
  printf 'worker-preflight: must run inside a Git worktree\n' >&2
  exit 2
}

stray_ref='refs/heads/origin/main'
if git -C "$repo_root" show-ref --verify --quiet "$stray_ref"; then
  sha="$(git -C "$repo_root" rev-parse --verify "$stray_ref^{commit}" 2>/dev/null || printf 'unreadable')"
  printf 'worker-preflight: refusing to continue: local branch %s exists at %s and shadows refs/remotes/origin/main; stop and escalate before doing Git-based work.\n' "$stray_ref" "$sha" >&2
  exit 1
else
  status=$?
  if [[ $status -ne 1 ]]; then
    printf 'worker-preflight: could not verify %s (git show-ref exited %s)\n' "$stray_ref" "$status" >&2
    exit 2
  fi
fi

# Config-integrity guard (#21937): an unparseable stub (for example a stash-pop
# merge-conflict casualty) disables the route plugin and makes every routed
# model fail with provider.no-route. Fail loudly here instead of at session time.
config_rel='.opencode/opencode.jsonc'
config_abs="$repo_root/$config_rel"
# A missing or non-regular config is the casualty class this guard
# exists to catch, not a clean tree: certifying it would silently
# disable every routed model. Fail closed.
if [[ -L $config_abs || ! -f $config_abs ]]; then
  printf 'worker-preflight: refusing to continue: %s is missing, a symlink, or not a regular file; a missing/stub config disables every routed model. Restore it from HEAD (git checkout HEAD -- %s) before doing Git-based work.\n' "$config_rel" "$config_rel" >&2
  exit 1
fi
if true; then
  grep_status=0
  grep -qE '^[[:space:]]*(<<<<<<<|>>>>>>>|\|\|\|\|\|\|\|)([[:space:]]|$)|^[[:space:]]*=======[[:space:]]*$' "$config_abs" || grep_status=$?
  if [[ $grep_status -gt 1 ]]; then
    printf 'worker-preflight: refusing to continue: %s could not be read (grep exited %s); failing closed.\n' "$config_rel" "$grep_status" >&2
    exit 1
  fi
  if [[ $grep_status -eq 0 ]]; then
    printf 'worker-preflight: refusing to continue: %s contains unresolved merge-conflict markers; a stub like this disables every routed model. Restore it from HEAD (git checkout HEAD -- %s) before doing Git-based work.\n' "$config_rel" "$config_rel" >&2
    exit 1
  fi

  actual_bytes="$(wc -c <"$config_abs" | tr -d '[:space:]')"
  if ! head_bytes="$(git -C "$repo_root" cat-file -s "HEAD:$config_rel" 2>/dev/null)"; then
    printf 'worker-preflight: refusing to continue: cannot read HEAD:%s size; failing closed instead of skipping the truncation check.\n' "$config_rel" >&2
    exit 1
  fi
  if true; then
    if ((actual_bytes * 2 < head_bytes)); then
      printf 'worker-preflight: refusing to continue: %s is %s bytes but HEAD holds %s bytes (less than half); this looks like a truncated stub that would disable routed models. Restore it from HEAD before doing Git-based work.\n' "$config_rel" "$actual_bytes" "$head_bytes" >&2
      exit 1
    fi
  fi
fi

# Content check (#23879): size and markers alone certify same-size
# garbage. The config must parse as a non-empty JSONC object
# (comments and trailing commas tolerated). Without python3, fall
# back to requiring an object-shaped document.
if command -v python3 >/dev/null 2>&1; then
  if ! python3 - "$config_abs" <<'PYEOF'
import json, re, sys
text = open(sys.argv[1], encoding="utf-8", errors="strict").read()
out, i, in_str = [], 0, False
while i < len(text):
    c = text[i]
    if in_str:
        out.append(c)
        if c == "\\" and i + 1 < len(text):
            out.append(text[i + 1]); i += 2; continue
        if c == '"':
            in_str = False
        i += 1; continue
    if c == '"':
        in_str = True; out.append(c); i += 1; continue
    if text.startswith("//", i):
        j = text.find("\n", i)
        i = len(text) if j < 0 else j
        continue
    if text.startswith("/*", i):
        j = text.find("*/", i + 2)
        if j < 0:
            sys.exit(1)
        i = j + 2; continue
    out.append(c); i += 1
cleaned = re.sub(r",\s*([}\]])", r"\1", "".join(out))
try:
    doc = json.loads(cleaned)
except Exception:
    sys.exit(1)
sys.exit(0 if isinstance(doc, dict) and doc else 1)
PYEOF
  then
    printf 'worker-preflight: refusing to continue: %s does not parse as a non-empty JSONC object; a stub like this disables every routed model. Restore it from HEAD (git checkout HEAD -- %s) before doing Git-based work.\n' "$config_rel" "$config_rel" >&2
    exit 1
  fi
else
  first="$(tr -d '[:space:]' <"$config_abs" | cut -c1)"
  if [[ $first != '{' ]]; then
    printf 'worker-preflight: refusing to continue: %s is not an object-shaped config; failing closed.\n' "$config_rel" >&2
    exit 1
  fi
fi

printf 'worker-preflight: clean (%s; no local %s)\n' "$repo_root" "$stray_ref"
