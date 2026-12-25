#!/usr/bin/env bash
# Usage: bash scripts/check-runtimeclass-admission.sh (no arguments).
# Contract (#24689): this guard accepts no arguments. It exits 0 only
# when every sandboxed RuntimeClass manifest in the repo — handler
# `runsc` (gVisor) or `kata-qemu` / `kata-clh` (Kata) — defines both
# `scheduling.nodeSelector` (non-empty) and calibrated
# `overhead.podFixed` with both `cpu` and `memory` entries, so a
# sandboxed class cannot drift into node overcommit or
# CreateContainerError from missing overhead accounting.
if (($# != 0)); then
  printf 'usage: bash scripts/check-runtimeclass-admission.sh\n' >&2
  exit 2
fi
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# certify/operate on some other tree than the cwd worktree (#24071).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

REPO="$(git rev-parse --show-toplevel)"

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}

violations="$(
  cd "$REPO" && python3 - <<'PY'
import os, re, sys

root = os.getcwd()
SANDBOXED = {'runsc', 'kata-qemu', 'kata-clh'}
violations = []
manifests = []
for dirpath, dirnames, filenames in os.walk(root):
    dirnames[:] = [d for d in dirnames if d not in ('.git', 'target')]
    for name in filenames:
        if name.endswith(('.yaml', '.yml')):
            manifests.append(os.path.join(dirpath, name))

def field(doc, key):
    m = re.search(rf'^\s*{re.escape(key)}:\s*(\S.*?)\s*$', doc, re.M)
    return m.group(1).strip('\'"') if m else None

def block(doc, key):
    # Return the indented block following a top-level-ish `key:` line.
    lines = doc.splitlines()
    for i, line in enumerate(lines):
        m = re.match(r'^(\s*)' + re.escape(key) + r':\s*$', line)
        if m:
            indent = len(m.group(1))
            out = []
            for nxt in lines[i + 1:]:
                if nxt.strip() and len(nxt) - len(nxt.lstrip()) <= indent:
                    break
                out.append(nxt)
            return '\n'.join(out)
    return ''

for path in sorted(manifests):
    rel = os.path.relpath(path, root)
    with open(path, encoding='utf-8', errors='replace') as f:
        text = f.read()
    for doc in re.split(r'^---\s*$', text, flags=re.M):
        if not re.search(r'^\s*kind:\s*RuntimeClass\s*$', doc, re.M):
            continue
        handler = field(doc, 'handler')
        if handler not in SANDBOXED:
            continue
        name = field(doc, 'name') or '<unnamed>'
        sched = block(doc, 'scheduling')
        if not re.search(r'nodeSelector:\s*\n\s+\S+:', sched):
            violations.append(
                f'{rel}: RuntimeClass {name} (handler {handler}) lacks '
                f'scheduling.nodeSelector')
        overhead = block(doc, 'overhead')
        pod_fixed = block(overhead, 'podFixed') if overhead else ''
        for res in ('cpu', 'memory'):
            if not re.search(rf'^\s*{res}:\s*\S+', pod_fixed, re.M):
                violations.append(
                    f'{rel}: RuntimeClass {name} (handler {handler}) '
                    f'lacks overhead.podFixed.{res}')

for v in violations:
    print(v)
sys.exit(1 if violations else 0)
PY
)" || fail "RuntimeClass admission violations:
$violations"

printf 'PASS: every sandboxed RuntimeClass defines scheduling.nodeSelector and overhead.podFixed cpu+memory\n'
