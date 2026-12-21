#!/usr/bin/env bash
# bootstrap-laptop-service.sh — bootstrap a 'laptop-service' fleet seat (developing-today/code, #12236).
# Delegates to scripts/fleet/bootstrap.sh --seat laptop-service; rejects --seat overrides (#3352).
set -euo pipefail
# Resolve the script file itself first (#24010): dirname of the
# invocation path anchors to a symlink's tree, so a symlinked
# wrapper would exec a decoy bootstrap.sh beside the link.
SELF_PATH="$(readlink -f -- "${BASH_SOURCE[0]}")" || SELF_PATH=""
if [[ -z $SELF_PATH || ! -f $SELF_PATH ]]; then
  echo "fleet-bootstrap: error: cannot resolve script path ${BASH_SOURCE[0]}" >&2
  exit 1
fi
SELF_DIR="$(dirname "$SELF_PATH")"
for arg in "$@"; do
  case "$arg" in
  --seat | --seat=*)
    echo "fleet-bootstrap: usage error: ${0##*/} pins --seat laptop-service; do not pass $arg" >&2
    exit 2
    ;;
  esac
done
exec bash "$SELF_DIR/bootstrap.sh" --seat laptop-service "$@"
