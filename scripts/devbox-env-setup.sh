#!/usr/bin/env bash
# Idempotent devbox environment setup for developing-today/code.
#
# Argument contract (#3352):
#   Usage: bash scripts/devbox-env-setup.sh [--repo-root <path>] [--help]
#   - Accepts only --repo-root <path> / --repo-root=<path> and -h / --help.
#   - Any unknown flag, missing option value, or stray positional exits 2
#     before any subprocess, network request, or file write.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: bash scripts/devbox-env-setup.sh [--repo-root <path>] [--help]

Idempotently installs pinned/required tools for developing-today/code:
  roc (from pkgs/id/nix/roc-version), zig 0.16.0, bun (with Bun.YAML.parse),
  wrangler@4, typescript (tsc), tofu, turso, just, actionlint, shellcheck,
  and pkgs/id/hosted-worker devDependencies.
EOF
}

REPO_ROOT=""
while [[ $# -gt 0 ]]; do
  case "$1" in
  -h | --help)
    usage
    exit 0
    ;;
  --repo-root)
    if [[ $# -lt 2 || -z $2 ]]; then
      echo "devbox-env-setup: missing value for --repo-root" >&2
      usage >&2
      exit 2
    fi
    REPO_ROOT="$2"
    shift 2
    ;;
  --repo-root=*)
    val="${1#--repo-root=}"
    if [[ -z $val ]]; then
      echo "devbox-env-setup: missing value for --repo-root" >&2
      usage >&2
      exit 2
    fi
    REPO_ROOT="$val"
    shift
    ;;
  *)
    echo "devbox-env-setup: unknown argument: $1" >&2
    usage >&2
    exit 2
    ;;
  esac
done

if [[ -z $REPO_ROOT ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
fi

LOCAL_BIN="${HOME}/.local/bin"
LOCAL_OPT="${HOME}/.local/opt"
BUN_BIN="${HOME}/.bun/bin"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

mkdir -p "$LOCAL_BIN" "$LOCAL_OPT" "$BUN_BIN"

if [[ -f "${HOME}/.bashrc" ]]; then
  sed -i '/case \$- in/,/esac/d' "${HOME}/.bashrc" 2>/dev/null || true
else
  touch "${HOME}/.bashrc"
fi
export BUN_INSTALL="${HOME}/.bun"
BUN_INSTALL_LINE='export BUN_INSTALL="$HOME/.bun"'
PATH_LINE='export PATH="$HOME/.bun/bin:$HOME/.local/bin:$PATH"'
grep -qxF "$BUN_INSTALL_LINE" "${HOME}/.bashrc" || printf '\n%s\n' "$BUN_INSTALL_LINE" >>"${HOME}/.bashrc"
grep -qxF "$PATH_LINE" "${HOME}/.bashrc" || printf '%s\n' "$PATH_LINE" >>"${HOME}/.bashrc"
export PATH="${BUN_BIN}:${LOCAL_BIN}:${PATH}"

ensure_apt_pkg() {
  local cmd="$1"
  local pkg="${2:-$1}"
  if ! command -v "$cmd" >/dev/null 2>&1; then
    if command -v sudo >/dev/null 2>&1 && command -v apt-get >/dev/null 2>&1; then
      sudo DEBIAN_FRONTEND=noninteractive apt-get update -qq
      sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$pkg"
    fi
  fi
}

ensure_apt_pkg xz xz-utils
ensure_apt_pkg unzip unzip
ensure_apt_pkg shellcheck shellcheck

# 1. Pinned Roc nightly compiler (reads pkgs/id/nix/roc-version + roc.nix SRI hash)
ROC_VERSION_FILE="${REPO_ROOT}/pkgs/id/nix/roc-version"
ROC_NIX_FILE="${REPO_ROOT}/pkgs/id/nix/roc.nix"
ROC_TAG="$(tr -d '[:space:]' <"$ROC_VERSION_FILE")"
if [[ ! $ROC_TAG =~ ^nightly-[A-Za-z0-9._-]+$ ]]; then
  echo "devbox-env-setup: malformed roc-version pin" >&2
  exit 1
fi
ROC_SUFFIX="${ROC_TAG#nightly-}"
ROC_DIR="${HOME}/.local/share/plaza-tools/roc/${ROC_TAG}/roc_nightly-linux_x86_64-${ROC_SUFFIX}"
ROC_BIN="${ROC_DIR}/roc"
if [[ ! -x $ROC_BIN ]]; then
  echo "Installing Roc ${ROC_TAG}..."
  ROC_ASSET="roc_nightly-linux_x86_64-${ROC_SUFFIX}.tar.gz"
  ROC_URL="https://github.com/roc-lang/nightlies/releases/download/${ROC_TAG}/${ROC_ASSET}"
  curl -fsSL "$ROC_URL" -o "${TMP_DIR}/${ROC_ASSET}"
  # Stop at the platform's closing line, not the brace in the asset's
  # ${tagSuffix} interpolation. Require a single, matching SHA-256 pin.
  python3 - "$ROC_NIX_FILE" "${TMP_DIR}/${ROC_ASSET}" <<'PY'
import base64
import hashlib
import re
import sys
from pathlib import Path

source = Path(sys.argv[1]).read_text()
blocks = re.findall(r"^[ \t]*x86_64-linux\s*=\s*\{(.*?)^[ \t]*\};[ \t]*$", source, re.M | re.S)
if len(blocks) != 1:
    sys.exit("devbox-env-setup: missing or ambiguous x86_64-linux Roc source")
pins = re.findall(r"^[ \t]*hash\s*=\s*([^;]+);", blocks[0], re.M)
if len(pins) != 1 or not re.fullmatch(r'"sha256-[A-Za-z0-9+/]{43}="', pins[0].strip()):
    sys.exit("devbox-env-setup: missing, malformed or ambiguous Roc SHA-256 pin")
expected = pins[0].strip()[1:-1]
with open(sys.argv[2], "rb") as archive:
    digest = hashlib.sha256()
    for chunk in iter(lambda: archive.read(1024 * 1024), b""):
        digest.update(chunk)
actual = "sha256-" + base64.b64encode(digest.digest()).decode("ascii")
if actual != expected:
    sys.exit(f"devbox-env-setup: Roc tarball SRI mismatch: expected {expected}, got {actual}")
PY
  mkdir -p "$(dirname "$ROC_DIR")"
  tar -xzf "${TMP_DIR}/${ROC_ASSET}" -C "$(dirname "$ROC_DIR")"
  if [[ ! -x $ROC_BIN ]]; then
    FOUND_ROC="$(find "$(dirname "$ROC_DIR")" -maxdepth 2 -name roc -type f | head -n 1)"
    if [[ -n $FOUND_ROC ]]; then
      ROC_BIN="$FOUND_ROC"
      chmod +x "$ROC_BIN"
    else
      echo "ERROR: Could not locate extracted roc binary under $(dirname "$ROC_DIR")" >&2
      exit 1
    fi
  fi
fi
ln -sfn "$ROC_BIN" "${LOCAL_BIN}/roc"
roc --version

# 2. Pinned Zig 0.16.0 (matches minimum_zig_version in build.zig.zon files)
ZIG_VERSION="0.16.0"
ZIG_SHA256="70e49664a74374b48b51e6f3fdfbf437f6395d42509050588bd49abe52ba3d00"
ZIG_DIR="${LOCAL_OPT}/zig-x86_64-linux-${ZIG_VERSION}"
if [[ ! -x "${ZIG_DIR}/zig" ]]; then
  echo "Installing Zig ${ZIG_VERSION}..."
  ZIG_ASSET="zig-x86_64-linux-${ZIG_VERSION}.tar.xz"
  ZIG_URL="https://ziglang.org/download/${ZIG_VERSION}/${ZIG_ASSET}"
  curl -fsSL "$ZIG_URL" -o "${TMP_DIR}/${ZIG_ASSET}"
  echo "${ZIG_SHA256}  ${TMP_DIR}/${ZIG_ASSET}" | sha256sum -c -
  tar -xJf "${TMP_DIR}/${ZIG_ASSET}" -C "$LOCAL_OPT"
fi
ln -sfn "${ZIG_DIR}/zig" "${LOCAL_BIN}/zig"
zig version

# 3. Bun (upgrade if missing or lacks Bun.YAML.parse needed by pkgs/fleet tests)
if ! command -v bun >/dev/null 2>&1 || ! bun -e 'if (typeof Bun.YAML?.parse !== "function") process.exit(1)' >/dev/null 2>&1; then
  echo "Installing latest Bun into ${BUN_BIN}..."
  BUN_INSTALL="${HOME}/.bun" bash -c 'curl -fsSL https://bun.sh/install | bash' >/dev/null
  export PATH="${BUN_BIN}:${LOCAL_BIN}:${PATH}"
fi
bun --version

# 4. Wrangler v4 & TypeScript (tsc) globally + hosted-worker devDependencies
if ! command -v wrangler >/dev/null 2>&1 || ! command -v tsc >/dev/null 2>&1; then
  npm install -g --no-audit --no-fund wrangler@4 typescript
fi
wrangler --version
tsc --version

if [[ -d "${REPO_ROOT}/pkgs/id/hosted-worker" && ! -d "${REPO_ROOT}/pkgs/id/hosted-worker/node_modules" ]]; then
  npm --prefix "${REPO_ROOT}/pkgs/id/hosted-worker" install --no-audit --no-fund --no-package-lock
fi

resolve_latest_gh_tag() {
  local repo="$1"
  local fallback="$2"
  local effective_url tag
  effective_url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${repo}/releases/latest" 2>/dev/null || true)"
  tag="${effective_url##*/}"
  if [[ -z $tag || $tag == "latest" ]]; then
    tag="$fallback"
  fi
  printf '%s\n' "$tag"
}

# 5. OpenTofu (tofu)
if ! command -v tofu >/dev/null 2>&1; then
  TOFU_TAG="$(resolve_latest_gh_tag opentofu/opentofu v1.13.12)"
  TOFU_VER="${TOFU_TAG#v}"
  TOFU_ASSET="tofu_${TOFU_VER}_linux_amd64.tar.gz"
  curl -fsSL "https://github.com/opentofu/opentofu/releases/download/${TOFU_TAG}/${TOFU_ASSET}" -o "${TMP_DIR}/${TOFU_ASSET}"
  tar -xzf "${TMP_DIR}/${TOFU_ASSET}" -C "$TMP_DIR" tofu
  install -m 0755 "${TMP_DIR}/tofu" "${LOCAL_BIN}/tofu"
fi
tofu version | head -n 1

# 6. Turso CLI (turso)
if ! command -v turso >/dev/null 2>&1; then
  TURSO_TAG="$(resolve_latest_gh_tag tursodatabase/turso-cli v1.0.34)"
  TURSO_ASSET="turso-cli_Linux_x86_64.tar.gz"
  curl -fsSL "https://github.com/tursodatabase/turso-cli/releases/download/${TURSO_TAG}/${TURSO_ASSET}" -o "${TMP_DIR}/${TURSO_ASSET}"
  tar -xzf "${TMP_DIR}/${TURSO_ASSET}" -C "$TMP_DIR" turso
  install -m 0755 "${TMP_DIR}/turso" "${LOCAL_BIN}/turso"
fi
turso --version

# 7. just & actionlint
if ! command -v just >/dev/null 2>&1; then
  JUST_VER="$(resolve_latest_gh_tag casey/just 1.60.0)"
  JUST_ASSET="just-${JUST_VER}-x86_64-unknown-linux-musl.tar.gz"
  curl -fsSL "https://github.com/casey/just/releases/download/${JUST_VER}/${JUST_ASSET}" -o "${TMP_DIR}/${JUST_ASSET}"
  tar -xzf "${TMP_DIR}/${JUST_ASSET}" -C "$TMP_DIR" just
  install -m 0755 "${TMP_DIR}/just" "${LOCAL_BIN}/just"
fi
just --version

if ! command -v actionlint >/dev/null 2>&1; then
  AL_TAG="$(resolve_latest_gh_tag rhysd/actionlint v1.7.12)"
  AL_VER="${AL_TAG#v}"
  AL_ASSET="actionlint_${AL_VER}_linux_amd64.tar.gz"
  curl -fsSL "https://github.com/rhysd/actionlint/releases/download/${AL_TAG}/${AL_ASSET}" -o "${TMP_DIR}/${AL_ASSET}"
  tar -xzf "${TMP_DIR}/${AL_ASSET}" -C "$TMP_DIR" actionlint
  install -m 0755 "${TMP_DIR}/actionlint" "${LOCAL_BIN}/actionlint"
fi
actionlint --version | head -n 1

echo "devbox-env-setup complete."
