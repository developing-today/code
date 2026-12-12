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
# while the registry silently goes stale. An empty-body snapshot is
# a failed fetch, padded/control dir values and an empty HOME default
# are usage errors, and symlinked output paths are refused (#23955).
set -u
if (($# != 0)); then
  printf 'usage: bash scripts/model-deprecation-watch-sweep.sh\n' >&2
  exit 2
fi
if [[ ${MODEL_DEPRECATION_WATCH_DIR+x} == x && -z $MODEL_DEPRECATION_WATCH_DIR ]]; then
  printf 'model-deprecation-watch-sweep: MODEL_DEPRECATION_WATCH_DIR is set but empty\n' >&2
  exit 2
fi
if [[ ${MODEL_DEPRECATION_WATCH_DIR+x} == x ]]; then
  OUT_DIR="$MODEL_DEPRECATION_WATCH_DIR"
else
  # Empty/unset HOME must not default the sweep to /.local/... (#23955).
  if [[ -z ${HOME:-} ]]; then
    printf 'model-deprecation-watch-sweep: HOME is empty/unset and MODEL_DEPRECATION_WATCH_DIR is unset\n' >&2
    exit 2
  fi
  OUT_DIR="$HOME/.local/share/model-deprecation-watch"
fi
# Padded/control values create a look-alike tree and forge summary
# lines; they are never the directory the caller meant (#23955).
if [[ $OUT_DIR =~ ^[[:space:]] || $OUT_DIR =~ [[:space:]]$ || $OUT_DIR =~ [[:cntrl:]] ]]; then
  printf 'model-deprecation-watch-sweep: output dir must not be padded or contain control characters\n' >&2
  exit 2
fi
if ! mkdir -p "$OUT_DIR/snapshots"; then
  printf 'model-deprecation-watch-sweep: cannot create %s/snapshots\n' "$OUT_DIR" >&2
  exit 1
fi
# Symlinked outputs redirect writes outside the watch dir (#23955):
# curl -o and append redirection follow them while reporting ok.
for out_path in "$OUT_DIR/snapshots" "$OUT_DIR/sweep.log" "$OUT_DIR/sweep-errors.log"; do
  if [[ -L $out_path ]]; then
    printf 'model-deprecation-watch-sweep: refusing symlinked output path %s\n' "$out_path" >&2
    exit 1
  fi
done
STAMP="$(date +%Y%m%dT%H%M%S)"
failures=0
fetch() {
  local name="$1" url="$2"
  local target="$OUT_DIR/snapshots/${STAMP}-${name}.html"
  if [[ -L $target || ( -e $target && ! -f $target ) ]]; then
    echo "FAIL $name (snapshot path is a symlink or not a regular file)"
    failures=$((failures + 1))
    return
  fi
  if curl -fsSL --max-time 60 -A "Mozilla/5.0 (fleet-watch)" "$url" \
    -o "$target" 2>>"$OUT_DIR/sweep-errors.log" &&
    [[ -f $target && ! -L $target && -s $target ]]; then
    echo "ok $name"
  else
    # An empty-body success recorded nothing: it is a failed fetch,
    # never evidence the surface was captured (#23955).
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
