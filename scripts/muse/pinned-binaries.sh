#!/usr/bin/env bash
# pinned-binaries.sh — read-only reader for the independent
# pinned-source table (scripts/muse/pinned-binaries.tsv, #18344 U5).
#
#   scripts/muse/pinned-binaries.sh [--table <path>] [--bin-dir <dir>]
#                                    (--validate | --report [--stage-dir <dir>] |
#                                     --stage --stage-dir <new-dir>)
#
# --validate checks the table's shape only: one exact first header row, unique
# binary names, and for every pinned row a semver version, an https
# source URL, a 64-hex SHA-256 and a known artifact format; an
# unpinned row must carry "-" in version/url/sha256/format. Exits 0
# when the table is well-formed, 1 with one error line per defect.
#
# --report prints one census-readable line per binary:
#   binary=<name> pin=<version|unpinned> running=<version|none>
#   status=<match|drift|missing|unpinned> pending=<version|none>
#   pending_status=<not-checked|pin-match|mismatch|missing|unreadable|unverified|integrity-mismatch|unpinned>
# Running/pending versions come from executing the installed/staged
# binary with the row's version_args and taking the first X.Y.Z token.
# The report NEVER downloads, swaps, or restarts anything: it is the
# read-only pin/running/pending leg the drift census (#14134 / #18344)
# reads for the binaries the fleet keeper does not cover. Pass --stage-dir
# to inspect a stage created by --stage; without it pending is not checked.
# A pending candidate is executed only when its bytes match the stage-time
# SHA-256 recorded in .pinned-binaries.sha256. Missing manifest entries report
# unverified; changed bytes report integrity-mismatch. This detects post-stage
# mutation, not malicious rewriting of both a binary and its manifest.
# Binaries are looked up in --bin-dir when given, else on PATH.
#
# --stage --stage-dir <new-dir> downloads each pinned artifact, verifies its
# SHA-256 and reported version, and extracts binaries into a new directory.
# It never touches installed binaries; the destination is published only
# after every artifact succeeds and must not already exist.
#
# Command line: the options above, each at most once, in either
# --opt value or --opt=value form; exactly one of --validate/--report/--stage;
# --stage requires --stage-dir; --report may use it to read an existing stage;
# --validate forbids it; no positionals. Checked before any subprocess
# (doc/agents/operator-script-argument-contract.md, #3352).
set -euo pipefail

usage() {
  printf '%s\n' 'Usage: pinned-binaries.sh [--table <path>] [--bin-dir <dir>] (--validate | --report [--stage-dir <dir>] | --stage --stage-dir <new-dir>)'
}
die_usage() {
  echo "pinned-binaries: $1" >&2
  exit 2
}

TABLE=""
BIN_DIR=""
STAGE_DIR=""
STAGING_DIR=""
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
  --table | --bin-dir | --stage-dir)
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
    --stage-dir)
      [ -z "$STAGE_DIR" ] || die_usage "duplicate --stage-dir"
      STAGE_DIR="$val"
      ;;
    esac
    ;;
  --table=* | --bin-dir=* | --stage-dir=*)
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
    --stage-dir)
      [ -z "$STAGE_DIR" ] || die_usage "duplicate --stage-dir"
      STAGE_DIR="$val"
      ;;
    esac
    ;;
  --validate | --report | --stage)
    [ -z "$MODE" ] || die_usage "exactly one of --validate/--report/--stage"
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
[ -n "$MODE" ] || die_usage "exactly one of --validate/--report/--stage is required"
[ "$MODE" = stage ] && [ -z "$STAGE_DIR" ] && die_usage "--stage requires --stage-dir"
[ "$MODE" = validate ] && [ -n "$STAGE_DIR" ] && die_usage "--stage-dir is not used by --validate"
if [ "$MODE" = report ] && [ -n "$STAGE_DIR" ] && [ ! -d "$STAGE_DIR" ]; then
  echo "pinned-binaries: report stage directory not found: $STAGE_DIR" >&2
  exit 1
fi

if [ -z "$TABLE" ]; then
  # Resolve the script file itself first (#24011): dirname of the
  # invocation path anchors to a symlink's tree, so a symlinked
  # invocation would read a decoy pin table beside the link.
  # Explicit --table is unchanged. Fail closed if unresolvable.
  _self="$(readlink -f -- "${BASH_SOURCE[0]}")" || _self=""
  if [ -z "$_self" ] || [ ! -f "$_self" ]; then
    echo "pinned-binaries: cannot resolve script path ${BASH_SOURCE[0]}" >&2
    exit 1
  fi
  TABLE="$(dirname "$_self")/pinned-binaries.tsv"
fi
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
    elif [[ $line == binary$'\t'* ]]; then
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

stage_digest() {
  # A --stage publication includes a digest for every extracted executable.
  # Reject missing/duplicate/malformed entries rather than trusting a path
  # supplied to --report --stage-dir.
  local manifest="$1/.pinned-binaries.sha256" binary=$2
  [ -f "$manifest" ] || return 1
  awk -F '\t' -v name="$binary" '
    $2 == name { count++; digest=$1; if (NF != 2 || digest !~ /^[0-9a-f]{64}$/) invalid=1 }
    END { if (count == 1 && !invalid) print digest; else exit 1 }
  ' "$manifest"
}

version_from_path() {
  # $1 = binary path, $2 = version_args (single word in the table).
  local path=$1 vargs=$2 out
  [ -x "$path" ] || return 1
  out="$(timeout 10 "$path" "$vargs" 2>/dev/null | head -n 5)" || out=""
  printf '%s' "$out" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1
}

running_version() {
  # $1 = binary name, $2 = version_args (single word in the table).
  local name=$1 vargs=$2 path
  if [ -n "$BIN_DIR" ]; then
    path="$BIN_DIR/$name"
    [ -x "$path" ] || return 1
  else
    path="$(command -v "$name" 2>/dev/null)" || return 1
    [ -n "$path" ] || return 1
  fi
  version_from_path "$path" "$vargs"
}

report() {
  local binary version url sha256 format vargs extra running status pin pending pending_status staged_version local_digest actual_digest
  while IFS=$'\t' read -r binary version url sha256 format vargs extra; do
    pending="none"
    pending_status="not-checked"
    if [ "$version" = "-" ]; then
      pin="unpinned"
      status="unpinned"
      pending_status="unpinned"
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
      if [ -n "$STAGE_DIR" ]; then
        if [ ! -x "$STAGE_DIR/$binary" ]; then
          pending_status="missing"
        else
          local_digest="$(stage_digest "$STAGE_DIR" "$binary" || true)"
          actual_digest="$(sha256sum "$STAGE_DIR/$binary" | awk '{print $1}')"
          if [ -z "$local_digest" ]; then
            pending_status="unverified"
          elif [ "$local_digest" != "$actual_digest" ]; then
            pending_status="integrity-mismatch"
          else
            staged_version="$(version_from_path "$STAGE_DIR/$binary" "$vargs" || true)"
            if [ -z "$staged_version" ]; then
              pending_status="unreadable"
            else
              pending="$staged_version"
              if [ "$staged_version" = "$version" ]; then
                pending_status="pin-match"
              else
                pending_status="mismatch"
              fi
            fi
          fi
        fi
      fi
    fi
    printf 'binary=%s pin=%s running=%s status=%s pending=%s pending_status=%s\n' \
      "$binary" "$pin" "$running" "$status" "$pending" "$pending_status"
  done < <(rows)
}

stage() {
  local parent binary version url sha256 format vargs extra archive staged_version
  validate || return 1
  [ ! -e "$STAGE_DIR" ] || {
    echo "pinned-binaries: stage destination already exists: $STAGE_DIR" >&2
    return 1
  }
  parent=$(dirname "$STAGE_DIR")
  mkdir -p "$parent"
  # || STAGING_DIR="" keeps the guard reachable under set -e. An empty
  # result must fail by name (#24180): derived paths would otherwise
  # anchor at the filesystem root (/.pinned-binaries-download.*, /<bin>).
  STAGING_DIR=$(mktemp -d "$parent/.pinned-binaries-stage.XXXXXX") || STAGING_DIR=""
  if [ -z "$STAGING_DIR" ] || [ ! -d "$STAGING_DIR" ]; then
    echo "pinned-binaries: mktemp -d failed creating the staging directory under $parent; refusing to stage through an empty path" >&2
    return 1
  fi
  trap 'rm -rf "${STAGING_DIR:-}"' EXIT
  while IFS=$'\t' read -r binary version url sha256 format vargs extra; do
    [ "$version" != "-" ] || continue
    archive=$(mktemp "$STAGING_DIR/.pinned-binaries-download.XXXXXX") || archive=""
    if [ -z "$archive" ] || [ ! -f "$archive" ]; then
      echo "pinned-binaries: mktemp failed creating the download temp file for $binary; refusing to download through an empty path" >&2
      return 1
    fi
    if ! curl --fail --silent --show-error --location --retry 4 --retry-delay 2 \
      -o "$archive" "$url"; then
      rm -f "$archive"
      echo "pinned-binaries: $binary: download failed" >&2
      return 1
    fi
    if ! printf '%s  %s\n' "$sha256" "$archive" | sha256sum --check --status -; then
      rm -f "$archive"
      echo "pinned-binaries: $binary: sha256 mismatch" >&2
      return 1
    fi
    case "$format" in
    tgz | zip)
      python3 - "$archive" "$STAGING_DIR/$binary" "$binary" "$format" <<'PY'
import os
import sys
import tarfile
import zipfile

archive, destination, binary, fmt = sys.argv[1:]
if fmt == "zip":
    with zipfile.ZipFile(archive) as source:
        matches = [name for name in source.namelist()
                   if os.path.basename(name) == binary and not name.endswith("/")]
        if len(matches) != 1:
            raise SystemExit(f"expected one {binary} member in zip")
        data = source.read(matches[0])
else:
    with tarfile.open(archive, "r:gz") as source:
        matches = [member for member in source.getmembers()
                   if os.path.basename(member.name) == binary and member.isfile()]
        if len(matches) != 1:
            raise SystemExit(f"expected one {binary} member in tarball")
        stream = source.extractfile(matches[0])
        if stream is None:
            raise SystemExit(f"could not read {binary} from tarball")
        data = stream.read()
with open(destination, "wb") as output:
    output.write(data)
PY
      ;;
    bz2)
      bzip2 --decompress --stdout "$archive" >"$STAGING_DIR/$binary"
      ;;
    esac
    chmod 755 "$STAGING_DIR/$binary"
    staged_version="$(version_from_path "$STAGING_DIR/$binary" "$vargs" || true)"
    if [ "$staged_version" != "$version" ]; then
      rm -f "$archive"
      echo "pinned-binaries: $binary: staged version mismatch (expected $version, got ${staged_version:-unavailable})" >&2
      return 1
    fi
    printf '%s\t%s\n' "$(sha256sum "$STAGING_DIR/$binary" | awk '{print $1}')" "$binary" >>"$STAGING_DIR/.pinned-binaries.sha256"
    rm -f "$archive"
  done < <(rows)
  # A destination can appear while artifacts are downloading. GNU mv -n
  # leaves it untouched but returns success on that no-op, so confirm the
  # staging source was actually moved before disabling cleanup.
  if ! mv -nT "$STAGING_DIR" "$STAGE_DIR" || [ -e "$STAGING_DIR" ]; then
    echo "pinned-binaries: stage destination appeared before publication: $STAGE_DIR" >&2
    return 1
  fi
  STAGING_DIR=""
  trap - EXIT
  echo "pinned-binaries: staged verified binaries in $STAGE_DIR"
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
stage)
  stage
  ;;
esac
