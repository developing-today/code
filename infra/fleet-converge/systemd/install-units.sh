#!/usr/bin/env bash
# Install the fleet-converge user systemd units on this machine (#28199).
#
# __FC_ROOT__ in the unit templates is replaced with the checkout root
# (two levels above infra/fleet-converge/, i.e. three levels above systemd/),
# or the path passed via --repo-root.
#
# Operator script argument contract (#3352):
#   Usage: install-units.sh [--dry-run] [--unit-dir <dir>] [--state-dir <dir>] [--repo-root <dir>] [-h|--help]
#
#   Options:
#     --dry-run           Print planned writes and systemctl commands without
#                         creating directories, writing files, or calling systemctl.
#     --unit-dir <dir>    Target directory for rendered unit files
#                         (default: $HOME/.config/systemd/user).
#     --state-dir <dir>   Directory for manifest.json and state.json placeholders
#                         (default: $HOME/.local/state/fleet-converge).
#     --repo-root <dir>   Checkout root substituted for __FC_ROOT__
#                         (default: resolved checkout root above systemd/).
#     -h, --help          Show this help text and exit 0.
#
#   Rejects unknown flags, duplicate options, --opt=value forms, missing/empty
#   option values, --, and stray positional arguments with exit 2 before any
#   path resolution, directory creation, file write, or subprocess runs.
#
# Exit codes:
#   0  success (install completed, --dry-run printed, or -h/--help shown)
#   1  runtime error (path resolution, missing template, IO, or systemctl failure)
#   2  usage / argument error
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: install-units.sh [--dry-run] [--unit-dir <dir>] [--state-dir <dir>] [--repo-root <dir>] [-h|--help]

Install the fleet-converge user systemd units and initialize empty
manifest.json / state.json placeholders only if absent.

Options:
  --dry-run           Print planned actions and systemctl commands without mutating anything.
  --unit-dir <dir>    Target unit directory (default: $HOME/.config/systemd/user).
  --state-dir <dir>   State directory for manifest/state JSON (default: $HOME/.local/state/fleet-converge).
  --repo-root <dir>   Checkout root substituted for __FC_ROOT__ (default: resolved checkout root).
  -h, --help          Show this help and exit 0.

Exit codes:
  0  ok
  1  runtime/systemctl error
  2  usage error
EOF
}

usage_err() {
  printf 'install-units.sh: usage error: %s\n' "$1" >&2
  exit 2
}

DRY_RUN=0
SHOW_HELP=0
UNIT_DIR=""
STATE_DIR=""
REPO_ROOT=""
SEEN_DRY_RUN=0
SEEN_HELP=0
SEEN_UNIT_DIR=0
SEEN_STATE_DIR=0
SEEN_REPO_ROOT=0

while [[ $# -gt 0 ]]; do
  arg="$1"
  case "$arg" in
    --dry-run)
      if [[ $SEEN_DRY_RUN -ne 0 ]]; then
        usage_err "duplicate option: --dry-run"
      fi
      SEEN_DRY_RUN=1
      DRY_RUN=1
      shift
      ;;
    -h | --help)
      if [[ $SEEN_HELP -ne 0 ]]; then
        usage_err "duplicate option: $arg"
      fi
      SEEN_HELP=1
      SHOW_HELP=1
      shift
      ;;
    --unit-dir)
      if [[ $SEEN_UNIT_DIR -ne 0 ]]; then
        usage_err "duplicate option: --unit-dir"
      fi
      if [[ $# -lt 2 ]]; then
        usage_err "--unit-dir requires a value"
      fi
      if [[ -z $2 ]]; then
        usage_err "--unit-dir requires a non-empty value"
      fi
      SEEN_UNIT_DIR=1
      UNIT_DIR="$2"
      shift 2
      ;;
    --state-dir)
      if [[ $SEEN_STATE_DIR -ne 0 ]]; then
        usage_err "duplicate option: --state-dir"
      fi
      if [[ $# -lt 2 ]]; then
        usage_err "--state-dir requires a value"
      fi
      if [[ -z $2 ]]; then
        usage_err "--state-dir requires a non-empty value"
      fi
      SEEN_STATE_DIR=1
      STATE_DIR="$2"
      shift 2
      ;;
    --repo-root)
      if [[ $SEEN_REPO_ROOT -ne 0 ]]; then
        usage_err "duplicate option: --repo-root"
      fi
      if [[ $# -lt 2 ]]; then
        usage_err "--repo-root requires a value"
      fi
      if [[ -z $2 ]]; then
        usage_err "--repo-root requires a non-empty value"
      fi
      SEEN_REPO_ROOT=1
      REPO_ROOT="$2"
      shift 2
      ;;
    --*=*)
      usage_err "--opt=value form is not supported: $arg"
      ;;
    --)
      usage_err "unexpected argument: --"
      ;;
    -*)
      usage_err "unknown option: $arg"
      ;;
    *)
      usage_err "unexpected positional argument: $arg"
      ;;
  esac
done

if [[ $SHOW_HELP -ne 0 ]]; then
  usage
  exit 0
fi

# Anchor on the resolved script path (#24250): invoking through a
# symlink must use the real tree, never the symlink's decoy tree.
script_path="$(readlink -f -- "$0" 2>/dev/null)" || script_path=""
if [[ -z $script_path ]]; then
  printf 'install-units.sh: cannot resolve script path\n' >&2
  exit 1
fi
SYSTEMD_DIR="$(dirname "$script_path")"
FC_DIR="$(cd "$SYSTEMD_DIR/.." && pwd -P)"
DEFAULT_REPO_ROOT="$(cd "$FC_DIR/../.." && pwd -P)"

if [[ -z $REPO_ROOT ]]; then
  REPO_ROOT="$DEFAULT_REPO_ROOT"
fi
# Strip trailing slashes (preserve bare "/").
while [[ $REPO_ROOT != "/" && $REPO_ROOT == */ ]]; do
  REPO_ROOT="${REPO_ROOT%/}"
done

if [[ -z $UNIT_DIR ]]; then
  if [[ -z ${HOME:-} ]]; then
    usage_err "HOME is unset; pass --unit-dir explicitly"
  fi
  UNIT_DIR="$HOME/.config/systemd/user"
fi
if [[ -z $STATE_DIR ]]; then
  if [[ -z ${HOME:-} ]]; then
    usage_err "HOME is unset; pass --state-dir explicitly"
  fi
  STATE_DIR="$HOME/.local/state/fleet-converge"
fi

UNITS=(fleet-converge.service fleet-converge.timer)
for u in "${UNITS[@]}"; do
  if [[ ! -f "$SYSTEMD_DIR/$u" ]]; then
    printf 'install-units.sh: missing unit template: %s\n' "$SYSTEMD_DIR/$u" >&2
    exit 1
  fi
done

render_unit() {
  local src="$1"
  local dst="$2"
  local root="$3"
  local unit_name="$4"
  python3 - "$src" "$dst" "$root" "$unit_name" <<'PYEOF'
import pathlib
import sys

src, dst, root, unit_name = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
text = pathlib.Path(src).read_text(encoding="utf-8")

# Escape literal "%" for systemd unit specifier handling.
safe_root = root.replace("%", "%%")

if unit_name.endswith(".service"):
    # Quote each ExecStart token containing __FC_ROOT__ if the path contains
    # whitespace, double quotes, or backslashes so systemd and shlex parse it
    # as a single argv element.
    needs_quote = any(ch.isspace() or ch in ('"', "\\") for ch in safe_root)
    if needs_quote:
        escaped_root = safe_root.replace("\\", "\\\\").replace('"', '\\"')
        out_lines = []
        for line in text.splitlines(keepends=True):
            if line.startswith("ExecStart="):
                prefix = "ExecStart="
                body = line[len(prefix):]
                newline = ""
                if body.endswith("\n"):
                    body = body[:-1]
                    newline = "\n"
                tokens = body.split(" ")
                new_tokens = []
                for tok in tokens:
                    if "__FC_ROOT__" in tok:
                        new_tokens.append('"' + tok.replace("__FC_ROOT__", escaped_root) + '"')
                    else:
                        new_tokens.append(tok)
                out_lines.append(prefix + " ".join(new_tokens) + newline)
            else:
                out_lines.append(line.replace("__FC_ROOT__", safe_root))
        rendered = "".join(out_lines)
    else:
        rendered = text.replace("__FC_ROOT__", safe_root)
else:
    rendered = text.replace("__FC_ROOT__", safe_root)

if "__FC_ROOT__" in rendered:
    sys.stderr.write(f"install-units.sh: unresolved __FC_ROOT__ left in {unit_name}\n")
    raise SystemExit(1)

if dst == "-":
    sys.stdout.write(rendered)
else:
    pathlib.Path(dst).write_text(rendered, encoding="utf-8")
PYEOF
}

STATE_FILES=(manifest.json state.json)

if [[ $DRY_RUN -ne 0 ]]; then
  printf 'dry-run: repo_root=%s\n' "$REPO_ROOT"
  printf 'dry-run: unit_dir=%s\n' "$UNIT_DIR"
  printf 'dry-run: state_dir=%s\n' "$STATE_DIR"
  printf 'dry-run: would mkdir -p %q %q\n' "$UNIT_DIR" "$STATE_DIR"
  for u in "${UNITS[@]}"; do
    printf 'dry-run: would write %s/%s from %s/%s\n' "$UNIT_DIR" "$u" "$SYSTEMD_DIR" "$u"
  done
  for f in "${STATE_FILES[@]}"; do
    if [[ -e "$STATE_DIR/$f" ]]; then
      printf 'dry-run: would preserve existing %s/%s\n' "$STATE_DIR" "$f"
    else
      printf 'dry-run: would initialize %s/%s with {"units": {}}\n' "$STATE_DIR" "$f"
    fi
  done
  printf 'dry-run: would run: systemctl --user daemon-reload\n'
  printf "dry-run: would run: systemctl --user enable --now fleet-converge.timer\n"
  printf "dry-run: would run: systemctl --user list-timers 'fleet-converge*' --no-pager\n"
  exit 0
fi

mkdir -p "$UNIT_DIR" "$STATE_DIR"

for u in "${UNITS[@]}"; do
  render_unit "$SYSTEMD_DIR/$u" "$UNIT_DIR/$u" "$REPO_ROOT" "$u"
  printf 'installed %s/%s\n' "$UNIT_DIR" "$u"
done

for f in "${STATE_FILES[@]}"; do
  target="$STATE_DIR/$f"
  if [[ -e $target ]]; then
    printf 'preserving existing %s\n' "$target"
  else
    if (
      set -C
      printf '{"units": {}}\n' >"$target"
    ) 2>/dev/null; then
      printf 'initialized %s\n' "$target"
    else
      if [[ -e $target ]]; then
        printf 'preserving existing %s\n' "$target"
      else
        printf 'install-units.sh: failed to initialize %s\n' "$target" >&2
        exit 1
      fi
    fi
  fi
done

systemctl --user daemon-reload
systemctl --user enable --now fleet-converge.timer
systemctl --user list-timers 'fleet-converge*' --no-pager
