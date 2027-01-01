#!/usr/bin/env bash
# check-workflows.sh — generic workflow validation (#5743).
#
# The basic-tier gate for .github/workflows/** and .github/actions/**:
# mcpx.yml's actionlint leg covers only .github/workflows/mcpx*.yml
# (#1996), so workflow and composite-action changes elsewhere could
# merge with no validator at all. This script is that validator:
#
#   - workflow files: actionlint (syntax, expressions, action
#     references and their inputs), with shellcheck over run: blocks
#     at -S warning when shellcheck is available (same severity as
#     the mcpx leg).
#   - action metadata (action.yml / action.yaml): actionlint parses
#     every file it is given as a workflow, so composite-action
#     metadata gets a dedicated shape validation instead (below).
#
# Usage:
#   check-workflows.sh                lint the full repo set
#   check-workflows.sh FILE [FILE..]  lint exactly these files
#                                     (used by the contract tests)
#
# actionlint is taken from $ACTIONLINT_BIN when set, else from PATH.
# The workflow-lint workflow installs the pinned release (with
# checksum verification) before calling this script.
set -euo pipefail

# Resolve symlinks before anchoring (#23948): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  # %q everywhere a caller path is named below: a newline-bearing
  # argument/path must not forge a verdict or workflow-command line
  # at column 0 (#24189). Plain paths print unchanged under %q.
  printf 'check-workflows: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
  exit 2
fi
SCRIPT_DIR="$(cd "$(dirname "$script_path")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
CALLER_DIR="$PWD"
cd "$REPO_ROOT"

# Explicit FILE args must be named regular files: empty or option-like
# arguments are usage errors, and an existing non-regular file (FIFO,
# directory) is refused before anything opens it. A missing file keeps
# the existing cannot-read diagnostic path below.
for f in "$@"; do
  case "$f" in
  "" | -*)
    printf 'check-workflows: unexpected argument %q\n' "$f" >&2
    echo "usage: check-workflows.sh [FILE...]" >&2
    exit 2
    ;;
  esac
  case "$f" in
  /*) resolved="$f" ;;
  *) resolved="$CALLER_DIR/$f" ;;
  esac
  if { [ -e "$resolved" ] || [ -L "$resolved" ]; } && [ ! -f "$resolved" ]; then
    printf 'check-workflows: %q is not a regular file\n' "$f" >&2
    exit 2
  fi
done

# The same file named twice would be linted and counted twice
# (#23883); refuse duplicate explicit arguments (by resolved path).
if [ "$#" -gt 0 ]; then
  declare -A seen_files=()
  for f in "$@"; do
    case "$f" in
    /*) resolved="$f" ;;
    *) resolved="$CALLER_DIR/$f" ;;
    esac
    if [[ -n ${seen_files[$resolved]:-} ]]; then
      printf 'check-workflows: duplicate file argument: %q\n' "$f" >&2
      exit 2
    fi
    seen_files[$resolved]=1
  done
fi

ACTIONLINT="${ACTIONLINT_BIN:-actionlint}"
if ! command -v "$ACTIONLINT" >/dev/null 2>&1; then
  echo "check-workflows: actionlint not found (set ACTIONLINT_BIN or put it on PATH)" >&2
  exit 1
fi

# actionlint shellcheck integration: same severity as mcpx.yml.
if command -v shellcheck >/dev/null 2>&1; then
  SHELLCHECK_OPT=(-shellcheck "shellcheck -S warning")
else
  echo "check-workflows: shellcheck not on PATH; run: blocks are not shellchecked" >&2
  SHELLCHECK_OPT=(-shellcheck "")
fi

# validate_action_metadata FILE — shape-check one action.yml.
# Oracle: the GitHub composite/action metadata schema — a mapping
# with name + description, a runs mapping whose using is one of the
# supported runtimes, steps for composite actions, and no unknown
# top-level keys (a typo'd `run:` for `runs:` is the failure this
# catches). PyYAML gives a real parse when importable, and the full
# contract — per-runtime required fields (docker runs.image, node
# runs.main) and composite step shapes (mapping steps, each with
# run or uses, shell on run steps) — is enforced on that branch.
# The structural fallback (no PyYAML) enforces a REDUCED contract:
# top-level keys and a supported runs.using only; it does not check
# per-runtime fields or step shapes (#6871).
validate_action_metadata() {
  local file="$1"
  if [ ! -r "$file" ]; then
    # A missing or unreadable file is a read failure, not a shape
    # failure: name it as one here, before the PyYAML branch can call
    # it "invalid YAML" or the fallback can invent an empty key (#6872).
    local reason="Permission denied"
    [ -e "$file" ] || reason="No such file or directory"
    printf '%q: cannot read action file: %s\n' "$file" "$reason" >&2
    return 1
  fi
  if python3 -c 'import yaml' >/dev/null 2>&1; then
    python3 - "$file" <<'PYEOF'
import sys
import yaml

path = sys.argv[1]

class UniqueLoader(yaml.SafeLoader):
    pass

def _unique_mapping(loader, node, deep=False):
    # Duplicate keys must not last-win (#23883): a second runs: block
    # would silently replace an invalid first one.
    mapping = {}
    for key_node, value_node in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in mapping:
            raise ValueError(f"duplicate key {key!r}")
        mapping[key] = loader.construct_object(value_node, deep=deep)
    return mapping

UniqueLoader.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _unique_mapping)

try:
    with open(path, encoding="utf-8") as fh:
        doc = yaml.load(fh, Loader=UniqueLoader)
except OSError as exc:  # cannot read the file at all: say so, plainly
    print(f"{path!r}: cannot read action file: {exc!r}", file=sys.stderr)
    sys.exit(1)
except Exception as exc:  # YAML syntax error: fail with the parser's words
    print(f"{path!r}: invalid YAML: {exc!r}", file=sys.stderr)
    sys.exit(1)

errors = []
if not isinstance(doc, dict):
    errors.append("top level is not a mapping")
else:
    allowed = {"name", "author", "description", "inputs", "outputs", "runs", "branding"}
    for key in doc:
        if key not in allowed:
            errors.append(f"unexpected top-level key {key!r}")
    for key in ("name", "description"):
        if not isinstance(doc.get(key), str) or not doc[key].strip():
            errors.append(f"{key!r} must be a non-empty string")
    runs = doc.get("runs")
    if not isinstance(runs, dict):
        errors.append("'runs' must be a mapping")
    else:
        using = runs.get("using")
        if using not in ("composite", "docker", "node16", "node20", "node24"):
            errors.append(f"runs.using {using!r} is not a supported runtime")
        elif using == "composite":
            steps = runs.get("steps")
            if not isinstance(steps, list) or not steps:
                errors.append("composite action must declare a non-empty runs.steps list")
            else:
                for i, step in enumerate(steps):
                    if not isinstance(step, dict):
                        errors.append(f"runs.steps[{i}] must be a mapping")
                        continue
                    has_run = isinstance(step.get("run"), str) and bool(step["run"].strip())
                    has_uses = isinstance(step.get("uses"), str) and bool(step["uses"].strip())
                    if has_run and has_uses:
                        errors.append(f"runs.steps[{i}] must declare only one of 'run' or 'uses'")
                    elif not has_run and not has_uses:
                        errors.append(f"runs.steps[{i}] must declare 'run' or 'uses'")
                    elif has_run and not (
                        isinstance(step.get("shell"), str) and step["shell"].strip()
                    ):
                        errors.append(f"runs.steps[{i}] with 'run' must declare 'shell'")
        elif using == "docker":
            if not isinstance(runs.get("image"), str) or not runs["image"].strip():
                errors.append("docker action must declare runs.image")
        elif using in ("node16", "node20", "node24"):
            main = runs.get("main")
            if not isinstance(main, str) or not main.strip():
                errors.append(f"{using} action must declare runs.main as a non-empty string")
            elif main.startswith("/") or ".." in main.split("/"):
                errors.append(f"{using} action runs.main must be a relative path inside the action directory")
for err in errors:
    print(f"{path!r}: {err}", file=sys.stderr)
sys.exit(1 if errors else 0)
PYEOF
  else
    printf 'check-workflows: PyYAML not importable; structural fallback for %q\n' "$file" >&2
    local keys using key
    raw_keys="$(grep -oE '^[A-Za-z][A-Za-z0-9_-]*:' "$file" | tr -d ':')"
    keys="$(printf '%s\n' "$raw_keys" | sort -u)"
    if [ "$(printf '%s\n' "$raw_keys" | grep -c .)" -ne "$(printf '%s\n' "$keys" | grep -c .)" ]; then
      printf '%q: duplicate top-level key\n' "$file" >&2
      return 1
    fi
    local allowed=" name author description inputs outputs runs branding "
    while IFS= read -r key; do
      case "$allowed" in
      *" $key "*) ;;
      *)
        printf "%q: unexpected top-level key '%s'\n" "$file" "$key" >&2
        return 1
        ;;
      esac
    done <<<"$keys"
    for key in name description runs; do
      if ! grep -qx "$key" <<<"$keys"; then
        printf "%q: missing top-level key '%s'\n" "$file" "$key" >&2
        return 1
      fi
    done
    # Exact value match (#23883): substring matching certified
    # using: notdocker / composite-evil in the fallback.
    using="$(awk '/^runs:/{in_runs=1; next} /^[A-Za-z]/{in_runs=0} in_runs && /^[[:space:]]*using:/{sub(/^[[:space:]]*using:[[:space:]]*/,""); gsub(/["'\''[:space:]]/,""); print; exit}' "$file")"
    case "$using" in
    composite | docker | node16 | node20 | node24) ;;
    *)
      printf '%q: runs.using is missing or not a supported runtime\n' "$file" >&2
      return 1
      ;;
    esac
  fi
}

classify() { # classify FILE -> workflow|action
  case "$(basename "$1")" in
  action.yml | action.yaml) echo action ;;
  *) echo workflow ;;
  esac
}

declare -a WORKFLOWS=() ACTIONS=()
if [ "$#" -gt 0 ]; then
  for f in "$@"; do
    # Explicit FILE args are the caller's paths: resolve relative ones
    # against the caller's working directory, not the repo root this
    # script cd'ed to above (#6872).
    case "$f" in
    /*) ;;
    *) f="$CALLER_DIR/$f" ;;
    esac
    if [ "$(classify "$f")" = action ]; then ACTIONS+=("$f"); else WORKFLOWS+=("$f"); fi
  done
else
  # Discovery must not pass vacuously: missing roots or an empty
  # discovered set mean the gate scanned nothing, and a discovered
  # non-regular file (FIFO, directory) must be refused before the
  # linter opens it, exactly like an explicit argument.
  for root in .github/workflows .github/actions; do
    if [ ! -d "$root" ]; then
      echo "check-workflows: discovery root is missing or not a directory: $root" >&2
      exit 1
    fi
  done
  while IFS= read -r f; do WORKFLOWS+=("$f"); done < <(
    find .github/workflows -maxdepth 1 \( -name '*.yml' -o -name '*.yaml' \) | sort
  )
  while IFS= read -r f; do ACTIONS+=("$f"); done < <(
    find .github/actions -name 'action.yml' -o -name 'action.yaml' | sort
  )
  if [ "${#WORKFLOWS[@]}" -eq 0 ] && [ "${#ACTIONS[@]}" -eq 0 ]; then
    echo "check-workflows: no workflow or action files discovered — refusing to pass vacuously" >&2
    exit 1
  fi
  for f in "${WORKFLOWS[@]}" "${ACTIONS[@]}"; do
    if [ ! -f "$f" ]; then
      printf 'check-workflows: discovered file is not a regular file: %q\n' "$f" >&2
      exit 1
    fi
  done
fi

status=0
if [ "${#WORKFLOWS[@]}" -gt 0 ]; then
  # Check the exact queue fields omitted by actionlint's parser (#2845).
  # Keep linting the original files, including every other concurrency key.
  if [[ -f .github/actionlint.yaml ]]; then
    python3 - "${WORKFLOWS[@]}" <<'PYEOF' || status=1
from pathlib import Path
import sys

config = Path(".github/actionlint.yaml").read_text()
files = {Path(arg).resolve() for arg in sys.argv[1:]}
if not any(path.name in config for path in files):
    sys.exit(0)

import yaml


class UniqueLoader(yaml.SafeLoader):
    def construct_mapping(self, node, deep=False):
        fields = super().construct_mapping(node, deep=deep)
        if len(fields) != len(node.value):
            raise ValueError(f"duplicate key at line {node.start_mark.line + 1}")
        return fields


def check_queue(scope):
    concurrency = scope.get("concurrency")
    if not isinstance(concurrency, dict) or "queue" not in concurrency:
        return 0
    group = concurrency.get("group")
    if not isinstance(group, str) or not group.strip():
        raise ValueError("queue requires a nonempty concurrency group")
    queue = concurrency["queue"]
    if queue not in ("single", "max"):
        raise ValueError("queue must be single or max")
    if queue == "max" and concurrency.get("cancel-in-progress", False) is not False:
        raise ValueError("queue max requires cancel-in-progress to be false or omitted")
    return 1


rule = '^unexpected key "queue" for "concurrency" section[.] expected one of "cancel-in-progress", "group"$'
for name, settings in yaml.load(config, Loader=UniqueLoader)["paths"].items():
    file = Path(name)
    patterns = settings.get("ignore", [])
    if any(not isinstance(pattern, str) or not pattern.strip() for pattern in patterns):
        sys.exit(f"{file}: actionlint ignores must be nonempty scalar expressions")
    if rule not in patterns or file.resolve() not in files:
        continue
    if patterns != [rule]:
        sys.exit(f"{file}: unexpected extra actionlint exception for a queue workflow")
    try:
        workflow = yaml.load(file.read_text(), Loader=UniqueLoader)
        count = check_queue(workflow)
        count += sum(check_queue(job) for job in workflow.get("jobs", {}).values())
        if not count:
            raise ValueError("unused concurrency queue exception")
    except (ValueError, TypeError, AttributeError, yaml.YAMLError) as error:
        sys.exit(f"{file}: invalid concurrency queue: {error}")
    print(f"check-workflows: checked {count} concurrency queue(s) in {file}")
PYEOF
  fi
  echo "check-workflows: actionlint over ${#WORKFLOWS[@]} workflow file(s)"
  "$ACTIONLINT" "${SHELLCHECK_OPT[@]}" "${WORKFLOWS[@]}" || status=1
fi
for f in "${ACTIONS[@]}"; do
  printf 'check-workflows: validating action metadata %q\n' "$f"
  validate_action_metadata "$f" || status=1
done
if [ "$status" -eq 0 ]; then
  echo "check-workflows: OK"
fi
exit "$status"
