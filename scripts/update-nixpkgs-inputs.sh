#!/usr/bin/env bash
# Wrapper: runs the .py via its uv shebang when uv is available,
# otherwise via python3. The interpreter is chosen up front (#23897):
# deciding by exit code (126/127) cannot distinguish "uv missing"
# from a genuine update failure with that code, and rerunning then
# masks the first failure with the rerun's result.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$SCRIPT_DIR/update-nixpkgs-inputs.py"

if [[ -x $SCRIPT ]] && command -v uv >/dev/null 2>&1; then
  exec "$SCRIPT" "$@"
fi
exec python3 "$SCRIPT" "$@"
