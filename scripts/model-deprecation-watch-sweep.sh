#!/usr/bin/env bash
# model-deprecation-watch weekly sweep (developing-today/code#14236, #7013).
# Re-fetches the provider lifecycle surfaces registered in
# doc/model-deprecation-watch.md, snapshots them, and appends a dated
# summary line. A human/lane reviews the log and updates the registry doc.
#
# Fail-closed contract (#23792): no arguments; an explicitly-empty
# MODEL_DEPRECATION_WATCH_DIR is a usage error (unset still defaults);
# every surface is attempted, and if any fetch fails the sweep exits
# nonzero — a run whose surfaces are all unreachable must not green
# while the registry silently goes stale.
set -u
if (($# != 0)); then
  printf 'usage: bash scripts/model-deprecation-watch-sweep.sh\n' >&2
  exit 2
fi
if [[ ${MODEL_DEPRECATION_WATCH_DIR+x} == x && -z $MODEL_DEPRECATION_WATCH_DIR ]]; then
  printf 'model-deprecation-watch-sweep: MODEL_DEPRECATION_WATCH_DIR is set but empty\n' >&2
  exit 2
fi
OUT_DIR="${MODEL_DEPRECATION_WATCH_DIR:-$HOME/.local/share/model-deprecation-watch}"
if ! mkdir -p "$OUT_DIR/snapshots"; then
  printf 'model-deprecation-watch-sweep: cannot create %s/snapshots\n' "$OUT_DIR" >&2
  exit 1
fi
STAMP="$(date +%Y%m%dT%H%M%S)"
failures=0
fetch() {
  local name="$1" url="$2"
  if curl -fsSL --max-time 60 -A "Mozilla/5.0 (fleet-watch)" "$url" \
    -o "$OUT_DIR/snapshots/${STAMP}-${name}.html" 2>>"$OUT_DIR/sweep-errors.log"; then
    echo "ok $name"
  else
    echo "FAIL $name"
    failures=$((failures + 1))
  fi
}
if ! {
  echo "=== sweep $STAMP ==="
  fetch anthropic-deprecations "https://platform.claude.com/docs/en/about-claude/model-deprecations"
  fetch openai-deprecations "https://platform.openai.com/docs/deprecations"
  fetch google-models "https://ai.google.dev/gemini-api/docs/models"
  fetch deepseek-pricing "https://api-docs.deepseek.com/quick_start/pricing"
  fetch mistral-models "https://docs.mistral.ai/getting-started/models/models_overview"
  echo "snapshots in $OUT_DIR/snapshots/${STAMP}-*"
} >>"$OUT_DIR/sweep.log" 2>&1; then
  printf 'model-deprecation-watch-sweep: cannot write %s/sweep.log\n' "$OUT_DIR" >&2
  exit 1
fi
if ((failures > 0)); then
  printf 'model-deprecation-watch-sweep: %d of 5 fetches failed (see %s/sweep.log)\n' \
    "$failures" "$OUT_DIR" >&2
  exit 1
fi
