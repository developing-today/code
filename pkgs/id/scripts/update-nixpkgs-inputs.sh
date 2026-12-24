#!/usr/bin/env bash
# Wrapper: runs the .py via its uv shebang when uv is available,
# otherwise via python3. The interpreter is chosen up front (#23897):
# deciding by exit code (126/127) cannot distinguish "uv missing"
# from a genuine update failure with that code, and rerunning then
# masks the first failure with the rerun's result.
# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "update-nixpkgs-inputs: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
SCRIPT_DIR="$(cd "$(dirname "$script_path")" && pwd)"
SCRIPT="$SCRIPT_DIR/update-nixpkgs-inputs.py"

if [[ -x $SCRIPT ]] && command -v uv >/dev/null 2>&1; then
  exec "$SCRIPT" "$@"
fi
exec python3 "$SCRIPT" "$@"
