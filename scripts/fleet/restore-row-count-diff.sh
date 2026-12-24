#!/usr/bin/env bash
# lane-scratch: n/a (repo tool) — restore row-count diff gate (#6994)
#
# Post-restore row-count diff gate for selective (per-table) restores.
# Companion to doc/fleet/restore-procedure.md. The gate compares the
# export manifest against live per-table counts and fails (exit 1) on:
#   - a source-inventory table with no manifest row (silence is not a
#     disposition),
#   - an archive/retire row with no destination/reason note,
#   - a load table missing from the live counts,
#   - a load table whose live count is short of the source count by
#     more than its allowlisted explained delta,
#   - a load table that is non-empty in the source and empty live,
#     unless the shortfall is fully allowlisted.
# Live counts ABOVE source are reported as info (post-cutover writes
# are expected), never a failure.
#
# Inputs are TSV files so any store can feed the gate: run the query
# set in restore-row-count-queries.sql against the snapshot and the
# live store, or generate the same shapes from a pg_dump / Turso dump.
#
# Manifest TSV (header required):
#   table <TAB> source_count <TAB> disposition <TAB> allowed_delta <TAB> note
#   disposition: load | archive | retire
#   allowed_delta: explained missing rows for a load row (integer >= 0)
#   note: REQUIRED for archive (destination) and retire (reason);
#         the explanation for any allowed_delta > 0.
# Live counts TSV (header required):
#   table <TAB> live_count
# Inventory (optional, one table name per line): every source table in
#   scope; the manifest must cover each one.
#
# Usage:
#   restore-row-count-diff.sh --manifest MANIFEST.tsv --live LIVE.tsv #       [--inventory INVENTORY.txt]
# Exit: 0 = gate passes, 1 = gate fails, 2 = usage/input error.
# Input error includes malformed TSV (#22058): a wrong header, a row
# with missing fields, or a source_count / live_count / allowed_delta
# that is not a nonnegative integer. Malformed numbers are NEVER
# coerced to 0 — the gate refuses to run on them (exit 2).
# The command line is parsed strictly (#3352): a value option with no
# value, or with a value that is itself an option, is a usage error.
set -euo pipefail

usage() {
  echo "usage: restore-row-count-diff.sh --manifest M.tsv --live L.tsv [--inventory I.txt]" >&2
}

manifest=""
live=""
inventory=""
while [ $# -gt 0 ]; do
  case "$1" in
  --manifest | --live | --inventory)
    if [ $# -lt 2 ] || [ "${2#--}" != "$2" ]; then
      echo "option $1 requires a value" >&2
      usage
      exit 2
    fi
    case "$1" in
    --manifest) manifest="$2" ;;
    --live) live="$2" ;;
    --inventory) inventory="$2" ;;
    esac
    shift 2
    ;;
  *)
    echo "unknown argument: $1" >&2
    exit 2
    ;;
  esac
done
[ -n "$manifest" ] && [ -n "$live" ] || {
  usage
  exit 2
}
[ -f "$manifest" ] && [ -f "$live" ] || {
  echo "input file missing" >&2
  exit 2
}
# An empty counts export must never reach the comparison: with no live
# rows at all the gate has nothing to verify, and a failed export would
# otherwise be indistinguishable from a pass (Codex review, PR #8406).
[ -s "$live" ] || {
  echo "live counts file is empty: $live" >&2
  exit 2
}
[ -s "$manifest" ] || {
  echo "manifest file is empty: $manifest" >&2
  exit 2
}
if [ -n "$inventory" ] && [ ! -f "$inventory" ]; then
  echo "inventory file missing: $inventory" >&2
  exit 2
fi
if [ -n "$inventory" ] && [ ! -r "$inventory" ]; then
  echo "inventory file not readable: $inventory" >&2
  exit 2
fi

# The whole comparison is one awk pass: manifest and live counts are
# loaded first, the inventory check runs at END.
exec awk -v inventory="$inventory" '
  BEGIN { FS = "\t"; fails = 0; infos = 0; badinput = 0 }
  function fail(msg) { printf "FAIL  %s\n", msg; fails++ }
  function info(msg) { printf "INFO  %s\n", msg; infos++ }
  function bad(msg) { printf "INPUT ERROR  %s\n", msg > "/dev/stderr"; badinput++ }
  function is_count(s) { return (s ~ /^[0-9]+$/) }
  # Pass 1: live counts (the first file argument). Identified by
  # filename, not FNR == NR: with an empty first file the counters
  # never diverge and manifest rows would be parsed as live counts.
  FILENAME == ARGV[1] {
    if (FNR == 1) {
      if (!($1 == "table" && $2 == "live_count" && NF == 2)) {
        bad("live counts header must be exactly: table<TAB>live_count")
      }
      next
    }
    if (NF != 2 || $1 == "") {
      bad("live counts line " FNR ": expected exactly table<TAB>live_count")
      next
    }
    if (!is_count($2)) {
      bad($1 ": live_count is not a nonnegative integer: \"" $2 "\"")
      next
    }
    live[$1] = $2 + 0; seen_live[$1] = 1
    next
  }
  # Pass 2: the manifest.
  {
    if (FNR == 1) {
      if (!($1 == "table" && $2 == "source_count" && $3 == "disposition" && $4 == "allowed_delta")) {
        bad("manifest header must be: table<TAB>source_count<TAB>disposition<TAB>allowed_delta<TAB>note")
      }
      next
    }
    if (NF < 4 || $1 == "") {
      bad("manifest line " FNR ": expected at least table<TAB>source_count<TAB>disposition<TAB>allowed_delta")
      next
    }
    table = $1; disp = $3; note = $5
    if (!is_count($2)) {
      bad(table ": source_count is not a nonnegative integer: \"" $2 "\"")
      next
    }
    if (!is_count($4)) {
      bad(table ": allowed_delta is not a nonnegative integer: \"" $4 "\"")
      next
    }
    src = $2 + 0; allow = $4 + 0
    in_manifest[table] = 1
    if (disp == "archive" || disp == "retire") {
      if (note == "") {
        fail(table ": disposition " disp " has no destination/reason note")
      } else {
        info(table ": " disp " (" note ") — not loaded, by disposition")
      }
      next
    }
    if (disp != "load") {
      fail(table ": unknown disposition " disp)
      next
    }
    if (allow > 0 && note == "") {
      fail(table ": load row allowlists a delta of " allow " with no explanation note")
      next
    }
    if (!(table in seen_live)) {
      fail(table ": in manifest as load but missing from live counts")
      next
    }
    lv = live[table]
    if (src > 0 && lv == 0 && allow < src) {
      fail(table ": non-empty in source (" src ") but EMPTY live")
      next
    }
    if (lv < src - allow) {
      fail(table ": live " lv " is short of source " src " by " (src - lv) "; allowlisted delta is only " allow)
      next
    }
    if (lv < src) {
      info(table ": live " lv " vs source " src " — shortfall " (src - lv) " within allowlisted delta " allow " (" note ")")
    } else if (lv > src) {
      info(table ": live " lv " vs source " src " — +" (lv - src) " (post-cutover writes)")
    } else {
      info(table ": live " lv " == source " src)
    }
  }
  END {
    if (badinput > 0) {
      printf "----\nINPUT ERROR: %d malformed field(s) — gate not run\n", badinput > "/dev/stderr"
      exit 2
    }
    if (inventory != "") {
      inv_status = 0
      while ((inv_status = (getline line < inventory)) > 0) {
        if (line == "") continue
        if (!(line in in_manifest)) {
          fail(line ": in source inventory but MISSING from the manifest — silence is not a disposition")
        }
      }
      if (inv_status < 0) {
        fail("source inventory file could not be read: " inventory " — an unreadable inventory is not a pass")
      }
    }
    printf "----\n%s: %d failure(s), %d info line(s)\n", (fails > 0 ? "GATE FAILED" : "GATE PASSED"), fails, infos
    exit (fails > 0 ? 1 : 0)
  }
' "$live" "$manifest"
