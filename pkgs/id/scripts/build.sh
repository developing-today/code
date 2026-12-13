#!/usr/bin/env bash
# Conditional build script for id project
# Usage: build.sh [variant] [profile]
#   variant: lib | web | assets (default: web)
#   profile: debug | release (default: debug)
#
# Variants:
#   lib    - Build Rust binary only (no web features)
#   web    - Build web assets + Rust binary with web features
#   assets - Build web assets only (no Rust compilation)
#
# Tracks build variant beside Cargo artifacts in CARGO_TARGET_DIR (or target/)
# to detect when a rebuild is needed due to variant change.

set -euo pipefail

usage() {
  echo "Usage: build.sh [variant] [profile]" >&2
  echo "  variant: lib | web | assets (default: web)" >&2
  echo "  profile: debug | release (default: debug)" >&2
}

if [[ $# -gt 2 ]]; then
  usage
  echo "Error: unaccounted argument(s): ${*:3}" >&2
  exit 1
fi

# Default log level to info unless explicitly set
export RUST_LOG="${RUST_LOG:-info}"

# Default only when omitted: an explicitly empty argument (a caller
# expanding an unset variable) must hit the validation below, not
# silently build the default variant/profile.
VARIANT="${1-web}"
PROFILE="${2-debug}"
# Same unset-variable rule for the environment: an explicitly empty
# CARGO_TARGET_DIR must refuse, not silently fall back to target/.
if [[ -z ${CARGO_TARGET_DIR+x} ]]; then
  TARGET_DIR="target"
elif [[ -z $CARGO_TARGET_DIR ]]; then
  echo "Error: CARGO_TARGET_DIR is set but empty" >&2
  exit 1
else
  TARGET_DIR="$CARGO_TARGET_DIR"
fi

# Validate inputs
if [[ $VARIANT != "lib" && $VARIANT != "web" && $VARIANT != "assets" ]]; then
  echo "Error: variant must be 'lib', 'web', or 'assets', got '$VARIANT'" >&2
  exit 1
fi

if [[ $PROFILE != "debug" && $PROFILE != "release" ]]; then
  echo "Error: profile must be 'debug' or 'release', got '$PROFILE'" >&2
  exit 1
fi

# Set paths based on profile
if [[ $PROFILE == "release" ]]; then
  BINARY="$TARGET_DIR/release/id"
  VARIANT_FILE="$TARGET_DIR/.build-variant-release"
  CARGO_FLAGS="--release"
else
  BINARY="$TARGET_DIR/debug/id"
  VARIANT_FILE="$TARGET_DIR/.build-variant"
  CARGO_FLAGS=""
fi

# Freshness-scan helpers (#23832). The scans below used to run `find`
# inside process substitution with stderr discarded, so a missing or
# unreadable source tree (wrong CWD, partial checkout) produced an
# empty scan and an "up to date" verdict on a binary whose sources
# were never seen. Capture the NUL-delimited file list to a temp file
# instead: find failures fail closed, and newline filenames survive.
now_epoch="$(date +%s)"
scan_list="$(mktemp)"
trap 'rm -f "$scan_list"' EXIT

scan_reset() { : >"$scan_list"; }
scan_find() {
  if ! find "$@" -print0 >>"$scan_list"; then
    echo "Error: source scan failed (find $*); refusing to certify freshness" >&2
    exit 1
  fi
}
# Print the first scanned file newer than $1 (epoch). Returns 0 when
# one is found, 1 when none is, 2 on a stat failure.
scan_newer_than() {
  local epoch="$1" f t
  while IFS= read -r -d '' f; do
    [[ -f $f ]] || continue
    t="$(stat -c %Y "$f")" || return 2
    if [[ $t -gt $epoch ]]; then
      printf '%s' "$f"
      return 0
    fi
  done <"$scan_list"
  return 1
}
# Require the tree markers this variant reads, so running from the
# wrong directory refuses instead of certifying whatever binary and
# marker happen to be under the caller's CWD.
require_tree() {
  local marker
  for marker in "$@"; do
    if [[ ! -e $marker ]]; then
      echo "Error: expected $marker under $(pwd); run build.sh from the pkgs/id root" >&2
      exit 1
    fi
  done
}
if [[ $VARIANT == "web" || $VARIANT == "assets" ]]; then
  require_tree web
fi
if [[ $VARIANT == "lib" || $VARIANT == "web" ]]; then
  require_tree Cargo.toml Cargo.lock src crates scripts/variant-features.sh
fi

# ─────────────────────────────────────────────────────────────────────────────
# Step 1: Build web assets if needed (for web and assets variants)
# ─────────────────────────────────────────────────────────────────────────────
needs_frontend=false
if [[ $VARIANT == "web" || $VARIANT == "assets" ]]; then
  needs_frontend=false

  if [[ ! -f web/dist/manifest.json ]]; then
    echo "[web] No manifest found, frontend build needed"
    needs_frontend=true
  elif ! grep -q '"main.js"' web/dist/manifest.json 2>/dev/null; then
    echo "[web] Manifest is empty or missing entries, frontend build needed"
    needs_frontend=true
  else
    manifest_time="$(stat -c %Y web/dist/manifest.json)" || {
      echo "Error: cannot stat web/dist/manifest.json" >&2
      exit 1
    }
    if [[ $manifest_time -gt $now_epoch ]]; then
      # A future-dated manifest (clock skew, restored backup) is
      # newer than every real edit forever; treat it as stale.
      echo "[web] Manifest is future-dated, frontend build needed"
      needs_frontend=true
    else
      # Check all .ts, .css, .json config files under web/ (excluding
      # dist/ and node_modules/), plus bun.lock for dependency changes.
      scan_reset
      scan_find web -type f \( -name '*.ts' -o -name '*.css' -o -name '*.json' -o -name 'bun.lock' \) \
        ! -path 'web/dist/*' ! -path 'web/node_modules/*'
      scan_rc=0
      newer="$(scan_newer_than "$manifest_time")" || scan_rc=$?
      if [[ $scan_rc -eq 0 ]]; then
        echo "[web] $newer is newer than manifest"
        needs_frontend=true
      elif [[ $scan_rc -ne 1 ]]; then
        echo "Error: cannot stat a web source file; refusing to certify freshness" >&2
        exit 1
      fi
    fi
  fi

  if [[ $needs_frontend == "true" ]]; then
    echo "[web] Building frontend assets..."
    (cd web && bun install && bun run build)
  else
    echo "[web] Frontend assets up to date"
  fi
fi

# Track whether frontend was just rebuilt — if so, Rust needs rebuild too
# (embedded assets changed) without re-scanning web/dist timestamps
frontend_just_built="$needs_frontend"

# Exit early for assets-only variant
if [[ $VARIANT == "assets" ]]; then
  exit 0
fi

# ─────────────────────────────────────────────────────────────────────────────
# Step 2: Build Rust binary if needed (for lib and web variants)
# ─────────────────────────────────────────────────────────────────────────────
needs_backend=false

if [[ ! -f $BINARY ]]; then
  echo "[rust] No binary found, build needed"
  needs_backend=true
elif [[ ! -f $VARIANT_FILE ]]; then
  # The marker is the only evidence of which variant the on-disk binary
  # is. A missing marker means the variant is UNKNOWN (partial target/
  # cleanup, a copied-in binary, an interrupted earlier build) — unknown
  # state must rebuild, never trust the binary (#6883).
  echo "[rust] No variant marker found, binary variant unknown, rebuilding as '$VARIANT'"
  needs_backend=true
elif [[ "$(cat "$VARIANT_FILE")" != "$VARIANT" ]]; then
  # Covers the other variant, an empty marker, and garbage content:
  # only an exact match for the requested variant may fall through to
  # the up-to-date path (#6883).
  echo "[rust] Variant marker ('$(cat "$VARIANT_FILE")') does not match '$VARIANT', rebuilding"
  needs_backend=true
elif [[ ${frontend_just_built:-false} == "true" ]]; then
  echo "[rust] Frontend assets were just rebuilt, need to re-embed"
  needs_backend=true
else
  binary_time="$(stat -c %Y "$BINARY")" || {
    echo "Error: cannot stat $BINARY" >&2
    exit 1
  }
  if [[ $binary_time -gt $now_epoch ]]; then
    # Same future-dated-artifact rule as the manifest: a binary from
    # the future is newer than every real source edit forever.
    echo "[rust] Binary is future-dated, rebuilding as '$VARIANT'"
    needs_backend=true
  else
    scan_reset
    scan_find src -name '*.rs' -type f
    # This package is a workspace root; extracted crate sources and
    # resources also affect the binary and must invalidate the cache.
    scan_find crates -type f
    printf '%s\0' Cargo.toml Cargo.lock >>"$scan_list"
    # For web variant, also check embedded assets (exclude .map files
    # - not embedded). Only scan web/dist when the frontend wasn't
    # just rebuilt (that case is handled above).
    if [[ $VARIANT == "web" ]]; then
      scan_find web/dist -type f ! -name '*.map'
    fi
    scan_rc=0
    newer="$(scan_newer_than "$binary_time")" || scan_rc=$?
    if [[ $scan_rc -eq 0 ]]; then
      echo "[rust] $newer is newer than binary"
      needs_backend=true
    elif [[ $scan_rc -ne 1 ]]; then
      echo "Error: cannot stat a source file; refusing to certify freshness" >&2
      exit 1
    fi
  fi
fi

if [[ $needs_backend == "true" ]]; then
  echo "[rust] Building $VARIANT $PROFILE variant..."

  # Pull the feature set from the one checked-in source; subtract root
  # defaults because cargo build keeps them enabled in these invocations.
  # Invoke through bash: lean nix check sandboxes have no /usr/bin/env,
  # so a direct exec fails with "bad interpreter" (#14665).
  feature_flags="$(bash ./scripts/variant-features.sh "$VARIANT" --minus-defaults)"
  if [[ -n "$feature_flags" ]]; then
    cargo build $CARGO_FLAGS --features "$feature_flags"
  else
    cargo build $CARGO_FLAGS
  fi

  # Touch binary so our timestamp check works even when cargo no-ops
  # (cargo doesn't re-link when only embedded assets changed but no .rs files did)
  touch "$BINARY"

  mkdir -p "$TARGET_DIR"
  # Write the marker atomically (temp file in the same directory +
  # rename), so an interrupted build cannot leave an empty or truncated
  # marker behind (#6883).
  marker_tmp="$(mktemp "$TARGET_DIR/.build-variant.tmp.XXXXXX")"
  echo "$VARIANT" >"$marker_tmp"
  mv "$marker_tmp" "$VARIANT_FILE"
else
  echo "[rust] $VARIANT $PROFILE variant up to date"
fi
