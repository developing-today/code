#!/usr/bin/env bash
# check-suite-registry.sh — the coverage ratchet (#6188, Phase 4 of
# the #6185 test-suite coverage contract, rule 5).
#
# Compares the on-disk suite inventory against the registry
# (.github/test-suite-registry.json) and the venues' contents, and
# fails — naming the offender — when:
#   (a) a test suite exists on disk inside the registry's stated
#       in-scope boundary but no registry entry's paths cover it
#       (an unwired/unregistered suite);
#   (b) a mapped suite's venue no longer names the suite: neither
#       the workflow file nor, for flake-check venues, flake.nix
#       mentions any anchor of the entry (its id, an invocation
#       file, its job-step tokens, or its paths);
#   (c) a registry row dangles: a suite path glob matches nothing
#       on disk, an excluded-suite path matches nothing, or a
#       venue workflow file no longer exists.
# Waivered suites are registry entries carrying a reason (a suite
# entry with a non-empty "waiver", an excluded_suites row, or a
# top-level waivers entry naming the suite id or a path glob) —
# never exceptions coded into this check.
#
# Rule 2's enablement half (Actions API state) is deliberately NOT
# checked here: it cannot be read from inside the tree and is
# audited separately (Phase 3 of #6185).
#
# Usage: check-suite-registry.sh [REPO_ROOT]
# Exit: 0 = registry and tree agree; 1 = violations (named on stdout);
#       2 = usage error.
#
# A misshapen registry is a violation, never a vacuous pass (#23701):
# an empty registry, a scope with no in-scope boundary, an in-scope
# boundary root that does not exist, or wrong-typed rows must fail
# naming the offender instead of certifying a tree the check never
# scanned (or leaking a Python traceback). The registry, venue
# workflows and flake.nix must be regular files — a FIFO there hangs
# the read forever instead of refusing.
set -euo pipefail

if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && [ -z "$1" ]; }; then
  echo "usage: check-suite-registry.sh [REPO_ROOT]" >&2
  echo "check-suite-registry: usage error: expected at most one non-empty REPO_ROOT argument" >&2
  exit 2
fi
# Resolve symlinks before anchoring (#23948): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [ "$#" -eq 1 ]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [ -z "$script_path" ]; then
    echo "check-suite-registry: usage error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi

exec python3 - "$ROOT" <<'PYEOF'
import fnmatch, json, re, sys
from pathlib import Path

root = Path(sys.argv[1])
reg_path = root / ".github/test-suite-registry.json"
if not root.is_dir():
    print(f"FAIL registry: repo root {root} is not a directory")
    sys.exit(1)
if not reg_path.is_file():
    print(f"FAIL registry: {reg_path} is not a regular file")
    sys.exit(1)
def no_duplicate_keys(pairs):
    # Duplicate keys last-win in plain json.loads, so a row saying
    # "status":"uncovered","status":"mapped" would certify coverage
    # the registry does not unambiguously state (#23906).
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate key {key!r} in registry JSON")
        obj[key] = value
    return obj


try:
    reg = json.loads(reg_path.read_text(),
                     object_pairs_hook=no_duplicate_keys)
except Exception as e:
    print(f"FAIL registry: cannot read {reg_path}: {e}")
    sys.exit(1)

# ---- registry shape validation (#23701) -----------------------------
# Everything below indexes into reg assuming this shape; validate it
# up front so a misshapen registry is a named FAIL, not a traceback
# and not a vacuous OK over zero suites / zero boundary roots.
shape_errors = []

def nonempty_str(v):
    return isinstance(v, str) and bool(v.strip())

def rel_path_ok(v):
    return nonempty_str(v) and not v.startswith("/") \
        and ".." not in v.split("/")

def check_str_fields(row, fields, where):
    for f in fields:
        if f in row and row[f] is not None and not isinstance(row[f], str):
            shape_errors.append(f"{where}: {f} must be a string")

if not isinstance(reg, dict):
    shape_errors.append("top level must be an object")
    reg = {}

suites = reg.get("suites")
if not isinstance(suites, list) or not suites:
    shape_errors.append("suites must be a non-empty list")
    suites = []
seen_ids = set()
for i, s in enumerate(suites):
    where = f"suites[{i}]"
    if not isinstance(s, dict):
        shape_errors.append(f"{where} must be an object")
        continue
    if not nonempty_str(s.get("id")):
        shape_errors.append(f"{where}: id must be a non-empty string")
    elif s["id"] in seen_ids:
        shape_errors.append(f"{where}: duplicate suite id {s['id']}")
    else:
        seen_ids.add(s["id"])
        where = f"suite {s['id']}"
    paths = s.get("paths")
    if not isinstance(paths, list) or not paths \
            or not all(rel_path_ok(p) for p in paths):
        shape_errors.append(
            f"{where}: paths must be a non-empty list of relative paths")
    check_str_fields(s, ["invocation", "status", "waiver"], where)
    # A typo'd status must not exempt the suite from the venue check
    # below, which runs only for "mapped" (#23791): the value set is
    # closed, and a missing status is the same silent exemption.
    if s.get("status") not in ("mapped", "uncovered", "uncovered-in-fact"):
        shape_errors.append(
            f"{where}: status must be mapped, uncovered or "
            f"uncovered-in-fact, got {s.get('status')!r}")
    if "waiver" in s and s["waiver"] is not None \
            and not nonempty_str(s["waiver"]):
        shape_errors.append(f"{where}: waiver must be a non-empty reason")
    venue = s.get("venue")
    if venue is not None:
        if not isinstance(venue, dict):
            shape_errors.append(f"{where}: venue must be an object or null")
        else:
            check_str_fields(venue, ["workflow", "job_step", "state"], where)
            wf = venue.get("workflow")
            if wf is not None and not rel_path_ok(wf):
                shape_errors.append(
                    f"{where}: venue.workflow must be a relative path")

excluded = reg.get("excluded_suites", [])
if not isinstance(excluded, list):
    shape_errors.append("excluded_suites must be a list")
    excluded = []
for i, e in enumerate(excluded):
    if not isinstance(e, dict) or not rel_path_ok(e.get("path")):
        shape_errors.append(
            f"excluded_suites[{i}]: path must be a relative path string")
    elif not nonempty_str(e.get("reason")):
        # An exclusion without a reason is a silent exemption (#23791).
        shape_errors.append(
            f"excluded_suites[{i}]: reason must be a non-empty string")

waivers = reg.get("waivers", [])
if not isinstance(waivers, list):
    shape_errors.append("waivers must be a list")
    waivers = []
for i, w in enumerate(waivers):
    if not isinstance(w, dict):
        shape_errors.append(f"waivers[{i}] must be an object")
        continue
    check_str_fields(w, ["suite", "path", "reason"], f"waivers[{i}]")
    if not nonempty_str(w.get("suite")) and not nonempty_str(w.get("path")):
        shape_errors.append(
            f"waivers[{i}]: must name a suite or a path")
    if not nonempty_str(w.get("reason")):
        # A waiver without a reason is a silent exemption (#23791).
        shape_errors.append(
            f"waivers[{i}]: reason must be a non-empty string")

scope = reg.get("scope")
boundaries = scope.get("boundaries") if isinstance(scope, dict) else None
if not isinstance(boundaries, list) or not boundaries:
    shape_errors.append("scope.boundaries must be a non-empty list")
    boundaries = []
in_scope = 0
for i, b in enumerate(boundaries):
    where = f"scope.boundaries[{i}]"
    if not isinstance(b, dict):
        shape_errors.append(f"{where} must be an object")
        continue
    decision = b.get("decision")
    if decision not in ("in_scope", "out_of_scope", "not_a_suite"):
        shape_errors.append(
            f"{where}: decision must be in_scope, out_of_scope or not_a_suite")
        continue
    if decision == "not_a_suite":
        continue
    if not rel_path_ok(b.get("path")):
        shape_errors.append(f"{where}: path must be a relative path string")
        continue
    if decision == "in_scope":
        in_scope += 1
        static = []
        for part in b["path"].split("/"):
            if any(c in part for c in "*?["):
                break
            static.append(part)
        base = root.joinpath(*static) if static else root
        if not base.is_dir():
            shape_errors.append(
                f"{where}: in-scope boundary {b['path']} root "
                f"{'/'.join(static) or '.'} is not a directory")
if boundaries and in_scope == 0:
    shape_errors.append("scope.boundaries must name at least one in_scope boundary")

if shape_errors:
    print(f"check-suite-registry: {len(shape_errors)} violation(s):")
    for e in shape_errors:
        print(f"  FAIL registry: {e}")
    sys.exit(1)

failures = []

def glob_match(pattern, path):
    pp, xp = pattern.split("/"), path.split("/")
    def rec(pi, xi):
        if pi == len(pp):
            return xi == len(xp)
        if pp[pi] == "**":
            return any(rec(pi + 1, k) for k in range(xi, len(xp) + 1))
        if xi >= len(xp):
            return False
        return fnmatch.fnmatchcase(xp[xi], pp[pi]) and rec(pi + 1, xi + 1)
    return rec(0, 0)

def any_match(patterns, path):
    return any(glob_match(p, path) for p in patterns)

waived_ids = {w.get("suite") for w in waivers if isinstance(w, dict) and w.get("suite")}
waived_paths = [w["path"] for w in waivers if isinstance(w, dict) and w.get("path")]

def is_waived(suite):
    return suite.get("id") in waived_ids or bool((suite.get("waiver") or "").strip())

# ---- (c) dangling registry rows -------------------------------------
def glob_any(p):
    try:
        return bool(list(root.glob(p)))
    except Exception:
        return False

for s in suites:
    for p in s.get("paths", []):
        if not glob_any(p):
            failures.append(f"dangling: suite {s['id']} path {p} matches nothing on disk")
    v = s.get("venue") or {}
    wf = v.get("workflow")
    if wf and not (root / wf).is_file():
        failures.append(f"dangling: suite {s['id']} venue workflow {wf} is not a regular file")
for e in excluded:
    if not glob_any(e["path"]):
        failures.append(f"dangling: excluded suite path {e['path']} matches nothing on disk")

# ---- (b) venue naming ------------------------------------------------
def anchors(s):
    out = {s["id"]}
    inv = s.get("invocation") or ""
    for tok in re.findall(r"[\w./-]+\.(?:sh|py|mjs|ts|js|go|rs|nix)\b", inv):
        out.add(Path(tok).name)
        out.add(tok)
    v = s.get("venue") or {}
    for tok in re.split(r"[^A-Za-z0-9_-]+", v.get("job_step") or ""):
        if len(tok) >= 5:
            out.add(tok)
    for p in s.get("paths", []):
        static = []
        for part in p.split("/"):
            if "*" in part or "?" in part:
                break
            static.append(part)
        if len(static) >= 2:
            out.add("/".join(static))
        if "*" not in p:
            out.add(p)
    return out

def live_text(text):
    # Venue evidence must be live lines, not comments (#23906): a
    # workflow whose only anchor mention is "# bash scripts/x.sh
    # (disabled)" names no suite. Drop full-line comments and
    # trailing comments (a # outside quotes, preceded by whitespace
    # or at line start, per YAML/Nix comment rules).
    out = []
    for line in text.splitlines():
        quote = None
        cut = len(line)
        for i, ch in enumerate(line):
            if quote:
                if ch == quote:
                    quote = None
            elif ch in ("'", '"'):
                quote = ch
            elif ch == "#" and (i == 0 or line[i - 1] in " \t"):
                cut = i
                break
        out.append(line[:cut])
    return "\n".join(out)


flake_file = root / "flake.nix"
flake_text = ""
if flake_file.exists() or flake_file.is_symlink():
    if flake_file.is_file():
        flake_text = live_text(flake_file.read_text(errors="replace"))
    else:
        failures.append("venue: flake.nix is not a regular file")
for s in suites:
    if s.get("status") != "mapped" or is_waived(s):
        continue
    v = s.get("venue") or {}
    wf = v.get("workflow")
    if not wf:
        failures.append(f"venue: suite {s['id']} is mapped but names no venue workflow")
        continue
    wf_path = root / wf
    if not wf_path.is_file():
        continue  # already reported as dangling
    text = live_text(wf_path.read_text(errors="replace"))
    if "flake check" in (s.get("invocation") or ""):
        text += "\n" + flake_text
    if not any(a in text for a in anchors(s)):
        failures.append(f"venue: suite {s['id']} is no longer named by its venue {wf}")

# ---- (a) unwired on-disk suites inside the stated boundary ----------
in_roots = [b["path"].replace("/**", "") for b in boundaries
            if b.get("path") and b.get("decision") == "in_scope"]
out_pats = [b["path"] for b in boundaries
            if b.get("path") and b.get("decision") == "out_of_scope"]
suite_pats = [p for s in suites for p in s.get("paths", [])]
excl_pats = [e["path"] for e in excluded]

TEST_RES = [
    re.compile(r"(^|/)tests?/.*\.rs$"),          # rust integration suites
    re.compile(r"_test\.go$"),                    # go suites
    re.compile(r"\.test\.(ts|tsx|js|mjs|cjs)$"),  # bun/node suites
    re.compile(r"\.spec\.(ts|tsx|js)$"),          # playwright/spec suites
    re.compile(r"(^|/)(test_[^/]*|[^/]*_test)\.py$"),
    re.compile(r"(^|/)(test_[^/]*|[^/]*_test)\.sh$"),
    re.compile(r"\.test\.sh$"),
]
# Fixtures, golden data, and test helpers are inputs to suites, not
# suites (the registry's own scope rule) — as are rust module files.
SKIP_DIRS = {"fixtures", "testdata", "test_data", "__fixtures__", "common", "support", "helpers"}

unwired = []
for r in in_roots:
    base = root / r
    if not base.is_dir():
        failures.append(f"boundary: in-scope root {r} is not a directory")
        continue
    for f in sorted(base.rglob("*")):
        if not f.is_file():
            continue
        rel = f.relative_to(root).as_posix()
        if any(part in SKIP_DIRS for part in f.relative_to(base).parts[:-1]):
            continue
        if f.name == "mod.rs":
            continue
        if not any(rx.search(rel) for rx in TEST_RES):
            continue
        if any_match(out_pats, rel) or any_match(excl_pats, rel):
            continue
        if any_match(waived_paths, rel):
            continue
        if any_match(suite_pats, rel):
            continue
        unwired.append(rel)
for rel in unwired:
    failures.append(f"unwired: test suite {rel} exists inside the registry boundary but no registry entry covers it")

if failures:
    print(f"check-suite-registry: {len(failures)} violation(s):")
    for f in failures:
        print(f"  FAIL {f}")
    sys.exit(1)
print(f"check-suite-registry: OK — {len(suites)} registry suites; "
      f"no dangling rows, every mapped venue still names its suite, "
      f"no unwired suites inside the boundary ({', '.join(in_roots)})")
PYEOF
