# laptop-scratch-sweep — daily age-based reaping of test/build
# scratch that nothing else ages out (darwin-nix#373).
#
# Two trees grow without bound on the laptop because their writers
# create scratch and never reap it:
#   1. ~/.local/share/opencode/tmp — opencode test/build scratch:
#      ~7,500 new entries a day (core-test dirs ~2.4 GB each, cargo
#      target dirs, lane scratch). The 2026-11-11 disk catch deleted
#      15,493 entries older than 72h (~80 GB) by hand; this sweep is
#      that same rule, standing.
#   2. /tmp/mcpx-bin-* — per-run mcpx binary dirs; the catch applied
#      a 24h rule there.
#
# Rules (top-level entries only, by mtime):
#   - entries under ~/.local/share/opencode/tmp older than 72h
#   - /tmp/mcpx-bin-* directories older than 24h
#
# Safety: the managed roots are fixed paths; only entries strictly
# older than the threshold are removed; the roots themselves are
# never removed; ~/.local/state, the opencode session store (which
# lives directly under ~/.local/share/opencode, NOT in tmp/), and
# checkout working files are never touched — the find is depth-1
# inside the tmp root, and in /tmp matches only the mcpx-bin-
# prefix. No set -e: one stubborn entry must not stop the sweep;
# its rm error stays visible in the journal.
#
# Fail-closed guards (#1862): thresholds are decimal (10#) — a
# leading zero must not read as octal and widen the sweep (010
# would reap at 8h, 08 would error). Roots are compared canonical,
# so "$HOME//", "$HOME/.." or a symlink home cannot slip past.
# A non-numeric or non-positive age
# threshold must never widen the sweep — in shell arithmetic an
# unset name reads as 0, which would reap every entry regardless
# of age. An entry holding a .git directory is a durable clone,
# not scratch: its top-level mtime says nothing about nested
# activity, so it is never reaped here. A managed root that is /
# or $HOME itself is a misconfiguration, not a sweep target.
#
# Test seams: OPENCODE_TMP_DIR / MCPX_TMP_DIR override the roots,
# OPENCODE_TMP_MAX_AGE_HOURS / MCPX_MAX_AGE_HOURS the thresholds.
set -uo pipefail

OPENCODE_TMP="${OPENCODE_TMP_DIR:-$HOME/.local/share/opencode/tmp}"
OPENCODE_MAX_AGE_HOURS="${OPENCODE_TMP_MAX_AGE_HOURS:-72}"
MCPX_TMP="${MCPX_TMP_DIR:-/tmp}"
MCPX_MAX_AGE_HOURS="${MCPX_MAX_AGE_HOURS:-24}"

valid_age_hours() {
  case "$1" in
    '' | *[!0-9]* | ???????*) return 1 ;;
  esac
  [ "$1" -gt 0 ]
}

safe_root() {
  # Compare canonical paths: "$HOME/", "$HOME//", "$HOME/../$USER",
  # a relative ".", or a symlink to $HOME or / must not slip past
  # the string check and turn the sweep loose on a home tree.
  [ -d "$1" ] || return 1
  local canon home_canon
  canon="$(readlink -f -- "$1")" || return 1
  home_canon="$(readlink -f -- "$HOME")" || return 1
  [ -n "$canon" ] && [ "$canon" != "/" ] && [ "$canon" != "$home_canon" ]
}

sweep_opencode=0
if safe_root "$OPENCODE_TMP" && valid_age_hours "$OPENCODE_MAX_AGE_HOURS"; then
  while IFS= read -r -d '' entry; do
    # A durable clone is never scratch, however old its top-level
    # mtime looks (#1862).
    { [ -e "$entry/.git" ] || [ -L "$entry/.git" ]; } && continue
    if rm -rf -- "$entry"; then
      sweep_opencode=$((sweep_opencode + 1))
    fi
  done < <(find "$OPENCODE_TMP" -mindepth 1 -maxdepth 1 \
    -mmin "+$((10#$OPENCODE_MAX_AGE_HOURS * 60))" -print0)
elif [ -e "$OPENCODE_TMP" ]; then
  echo "laptop-scratch-sweep: refusing opencode sweep (root=$OPENCODE_TMP max_age_hours=$OPENCODE_MAX_AGE_HOURS)" >&2
fi

sweep_mcpx=0
if safe_root "$MCPX_TMP" && valid_age_hours "$MCPX_MAX_AGE_HOURS"; then
  while IFS= read -r -d '' entry; do
    { [ -e "$entry/.git" ] || [ -L "$entry/.git" ]; } && continue
    if rm -rf -- "$entry"; then
      sweep_mcpx=$((sweep_mcpx + 1))
    fi
  done < <(find "$MCPX_TMP" -mindepth 1 -maxdepth 1 -type d \
    -name 'mcpx-bin-*' -mmin "+$((10#$MCPX_MAX_AGE_HOURS * 60))" -print0)
elif [ -e "$MCPX_TMP" ]; then
  echo "laptop-scratch-sweep: refusing mcpx sweep (root=$MCPX_TMP max_age_hours=$MCPX_MAX_AGE_HOURS)" >&2
fi

echo "laptop-scratch-sweep: opencode-tmp removed=$sweep_opencode (>${OPENCODE_MAX_AGE_HOURS}h) mcpx-bin removed=$sweep_mcpx (>${MCPX_MAX_AGE_HOURS}h)"
