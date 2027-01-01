#!/usr/bin/env bash
# Usage: bash scripts/devbox-roc-pin.test.sh (no arguments).
# Oracle: the real installer must verify the x86_64 pin before extraction.
# Use synthetic archive bytes only. No setup, network or installation runs.
set -euo pipefail
if (($#)); then
  printf 'devbox-roc-pin.test.sh takes no arguments; unexpected: %q\n' "$1" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")/.."
python3 - <<'PY'
import base64
import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tempfile

installer = Path("scripts/devbox-env-setup.sh").read_text()
marker = """python3 - "$ROC_NIX_FILE" "${TMP_DIR}/${ROC_ASSET}" <<'PY'"""
start = installer.index(marker) + len(marker)
end = installer.index("\nPY\n", start)
if end > installer.index('tar -xzf "${TMP_DIR}/${ROC_ASSET}"'):
    sys.exit("verification must precede extraction")
validator = installer[start:end]
source = Path("pkgs/id/nix/roc.nix").read_text()
payload = b"offline fixture"
sri = "sha256-" + base64.b64encode(hashlib.sha256(payload).digest()).decode()
# Replace every pin in the real package so that a missing x86 pin must not
# fall back to a valid arm64 pin. Keep the interpolated asset name intact.
pinned = re.sub(r'sha256-[A-Za-z0-9+/]+=', sri, source)

with tempfile.TemporaryDirectory() as folder:
    nix = Path(folder) / "roc.nix"
    archive = Path(folder) / "roc.tar.gz"

    def check(name, config, data, error=None):
        nix.write_text(config)
        archive.write_bytes(data)
        result = subprocess.run([sys.executable, "-", nix, archive], input=validator,
                                text=True, capture_output=True)
        if error is None:
            good = result.returncode == 0
        else:
            good = result.returncode != 0 and error in result.stderr
        if not good:
            sys.exit(f"{name}: exit {result.returncode}: {result.stderr}")
        print("PASS", name)

    check("matching interpolated source", pinned, payload)
    check("changed archive", pinned, payload + b"!", "SRI mismatch")
    check("missing x86_64", pinned.replace("x86_64-linux =", "other ="), payload, "x86_64-linux Roc source")
    check("malformed pin", pinned.replace(sri, "sha256-malformed", 1), payload, "Roc SHA-256 pin")
    check("duplicate pin", pinned.replace("hash =", f'hash = "{sri}";\n      hash =', 1), payload, "Roc SHA-256 pin")
PY
