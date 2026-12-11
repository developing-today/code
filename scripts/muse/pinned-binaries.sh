#!/usr/bin/env bash
# pinned-binaries.sh — read-only reader for the independent
# pinned-source table (scripts/muse/pinned-binaries.tsv, #18344 U5).
#
#   scripts/muse/pinned-binaries.sh [--table <path>] [--bin-dir <dir>]
#                                    (--validate | --report)
#
# --validate checks the table's shape only: one exact first header row, unique
# binary names, and for every pinned row a semver version, an https
# source URL, a 64-hex SHA-256 and a known artifact format; an
# unpinned row must carry "-" in version/url/sha256/format. Exits 0
# when the table is well-formed, 1 with one error line per defect.
#
# --report prints one census-readable line per binary:
#   binary=<name> pin=<version|unpinned> running=<version|none>
#   status=<match|drift|missing|unpinned>
# Running versions come from executing the installed binary with the
# row's version_args and taking the first X.Y.Z token of its output.
# The report NEVER downloads, swaps, or restarts anything: it is the
# read-only pin-vs-running leg the drift census (#14134 / #18344)
# reads for the binaries the fleet keeper does not cover. Binaries
# are looked up in --bin-dir when given, else on PATH.
#
# Command line: the options above, each at most once, in either
# --opt value or --opt=value form; exactly one of --validate/--report;
# no positionals. Checked before any subprocess
# (doc/agents/operator-script-argument-contract.md, #3352).
set -euo pipefail

usage() {
  printf '%s\n' 'Usage: pinned-binaries.sh [--table <path>] [--bin-dir <dir>] (--validate | --report)'
}
die_usage() {
  echo "pinned-binaries: $1" >&2
  exit 2
}

TABLE=""
BIN_DIR=""
MODE=""
while [ $# -gt 0 ]; do
  arg=$1
  shift
  case "$arg" in
  -h | --help)
    [ $# -eq 0 ] || die_usage "--help takes no further arguments"
    usage
    exit 0
    ;;
  --table | --bin-dir)
    [ $# -ge 1 ] || die_usage "$arg requires a non-empty value"
    val=$1
    shift
    [ -n "$val" ] || die_usage "$arg requires a non-empty value"
    case "$val" in
    -*) die_usage "$arg requires a value, not another option ($val)" ;;
    esac
    case "$arg" in
    --table)
      [ -z "$TABLE" ] || die_usage "duplicate --table"
      TABLE="$val"
      ;;
    --bin-dir)
      [ -z "$BIN_DIR" ] || die_usage "duplicate --bin-dir"
      BIN_DIR="$val"
      ;;
    esac
    ;;
  --table=* | --bin-dir=*)
    opt="${arg%%=*}"
    val="${arg#*=}"
    [ -n "$val" ] || die_usage "$opt requires a non-empty value"
    case "$opt" in
    --table)
      [ -z "$TABLE" ] || die_usage "duplicate --table"
      TABLE="$val"
      ;;
    --bin-dir)
      [ -z "$BIN_DIR" ] || die_usage "duplicate --bin-dir"
      BIN_DIR="$val"
      ;;
    esac
    ;;
  --validate | --report)
    [ -z "$MODE" ] || die_usage "exactly one of --validate/--report"
    MODE="${arg#--}"
    ;;
  -*)
    die_usage "unknown flag $arg"
    ;;
  *)
    die_usage "unexpected positional argument: $arg"
    ;;
  esac
done
[ -n "$MODE" ] || die_usage "exactly one of --validate/--report is required"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TABLE="${TABLE:-$SCRIPT_DIR/pinned-binaries.tsv}"
[ -f "$TABLE" ] || {
  echo "pinned-binaries: table not found: $TABLE" >&2
  exit 1
}

# Emit data rows as: binary<TAB>version<TAB>url<TAB>sha256<TAB>format<TAB>version_args
# Comment (#) and blank lines are skipped; the header row is skipped
# by its literal first field.
rows() {
  local line
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
    '' | \#*) continue ;;
    esac
    printf '%s\n' "$line"
  done <"$TABLE" | awk -F '\t' '$1 != "binary"'
}

validate_header() {
  local expected=$'binary\tversion\turl\tsha256\tformat\tversion_args'
  local line first=1 headers=0
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
    '' | \#*) continue ;;
    esac
    if [ "$first" -eq 1 ]; then
      first=0
      if [ "$line" != "$expected" ]; then
        echo "pinned-binaries: table must start with the expected tab-separated header" >&2
        return 1
      fi
    fi
    if [ "$line" = "$expected" ]; then
      headers=$((headers + 1))
      if [ "$headers" -gt 1 ]; then
        echo "pinned-binaries: repeated table header" >&2
        return 1
      fi
    elif [[ "$line" == binary$'\t'* ]]; then
      echo "pinned-binaries: malformed table header" >&2
      return 1
    fi
  done <"$TABLE"
  if [ "$headers" -ne 1 ]; then
    echo "pinned-binaries: expected exactly one table header" >&2
    return 1
  fi
}

validate_row_shape() {
  # Bash treats tabs as IFS whitespace and collapses adjacent delimiters.
  # Check raw TSV structure before `read` so empty columns cannot shift a
  # later value into a valid-looking field.
  awk -F '\t' '
    /^$/ || /^#/ { next }
    $1 == "binary" { next }
    {
      invalid = (NF != 6)
      for (i = 1; i <= NF; i++) {
        if ($i == "") invalid = 1
      }
      if (invalid) {
        printf "pinned-binaries: line %d: row must have exactly six non-empty tab-separated fields\n", NR > "/dev/stderr"
        errors++
      }
    }
    END { if (errors) exit 1 }
  ' "$TABLE"
}

validate() {
  local errors=0 seen="" binary version url sha256 format vargs extra
  validate_header || return 1
  validate_row_shape || return 1
  while IFS=$'\t' read -r binary version url sha256 format vargs extra; do
    if [ -n "${extra:-}" ]; then
      echo "pinned-binaries: $binary: too many fields" >&2
      errors=$((errors + 1))
      continue
    fi
    case "$binary" in
    *[!a-z0-9-]* | '')
      echo "pinned-binaries: bad binary name: '$binary'" >&2
      errors=$((errors + 1))
      continue
      ;;
    esac
    case " $seen " in
    *" $binary "*)
      echo "pinned-binaries: duplicate binary: $binary" >&2
      errors=$((errors + 1))
      continue
      ;;
    esac
    seen="$seen $binary"
    if [ -z "${vargs:-}" ]; then
      echo "pinned-binaries: $binary: version_args is empty" >&2
      errors=$((errors + 1))
      continue
    fi
    if [ "$version" = "-" ]; then
      if [ "$url" != "-" ] || [ "$sha256" != "-" ] || [ "$format" != "-" ]; then
        echo "pinned-binaries: $binary: unpinned row must carry '-' for url/sha256/format" >&2
        errors=$((errors + 1))
      fi
      continue
    fi
    if ! printf '%s' "$version" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
      echo "pinned-binaries: $binary: version is not X.Y.Z: '$version'" >&2
      errors=$((errors + 1))
    fi
    case "$url" in
    https://*) ;;
    *)
      echo "pinned-binaries: $binary: url is not https: '$url'" >&2
      errors=$((errors + 1))
      ;;
    esac
    if ! printf '%s' "$sha256" | grep -qE '^[0-9a-f]{64}$'; then
      echo "pinned-binaries: $binary: sha256 is not 64 lowercase hex" >&2
      errors=$((errors + 1))
    fi
    case "$format" in
    tgz | zip | bz2) ;;
    *)
      echo "pinned-binaries: $binary: unknown format: '$format'" >&2
      errors=$((errors + 1))
      ;;
    esac
  done < <(rows)
  [ "$errors" -eq 0 ]
}

running_version() {
  # $1 = binary name, $2 = version_args (single word in the table).
  local name=$1 vargs=$2 path out
  if [ -n "$BIN_DIR" ]; then
    path="$BIN_DIR/$name"
    [ -x "$path" ] || return 1
  else
    path="$(command -v "$name" 2>/dev/null)" || return 1
    [ -n "$path" ] || return 1
  fi
  out="$(timeout 10 "$path" "$vargs" 2>/dev/null | head -n 5)" || out=""
  printf '%s' "$out" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1
}

report() {
  local binary version url sha256 format vargs extra running status pin
  while IFS=$'\t' read -r binary version url sha256 format vargs extra; do
    if [ "$version" = "-" ]; then
      pin="unpinned"
      status="unpinned"
      running="$(running_version "$binary" "$vargs" || true)"
      [ -n "$running" ] || running="none"
    else
      pin="$version"
      running="$(running_version "$binary" "$vargs" || true)"
      if [ -z "$running" ]; then
        running="none"
        status="missing"
      elif [ "$running" = "$version" ]; then
        status="match"
      else
        status="drift"
      fi
    fi
    printf 'binary=%s pin=%s running=%s status=%s\n' "$binary" "$pin" "$running" "$status"
  done < <(rows)
}

case "$MODE" in
validate)
  if validate; then
    echo "pinned-binaries: table OK: $TABLE"
    exit 0
  fi
  exit 1
  ;;
report)
  validate || exit 1
  report
  ;;
esac
