#!/usr/bin/env bash
# Usage: bash scripts/check-design-19585.sh (no arguments).
# Contract: this guard accepts no arguments. It exits 0 only when the
# provider/disclosure design and cited source paths are present, and the
# branch contains only this guard plus the design note.
if (($# != 0)); then
  printf 'usage: bash scripts/check-design-19585.sh\n' >&2
  exit 2
fi
set -euo pipefail

REPO="$(git rev-parse --show-toplevel)"
DOC="$REPO/doc/2026-12-04_design_id6381_provider-disclosure.md"

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}
pass() { printf 'PASS: %s\n' "$1"; }

test -f "$DOC" || fail 'provider/disclosure design note is missing'

for phrase in \
  'GO: future inference uses the ID-managed, local-only Ollama route' \
  'POST http://127.0.0.1' \
  'OLLAMA_NO_CLOUD=1' \
  'one explicitly selected file' \
  '32 KiB' \
  'per-use consent' \
  'no remote fallback' \
  'client.file.read' \
  'world journal' \
  'set_if_absent' \
  'no autonomous mutation' \
  'Implementation follow-up'; do
  grep -qiF "$phrase" "$DOC" || fail "design note missing required phrase: $phrase"
done
pass 'decision and bounded disclosure contract present'

for ref in \
  'pkgs/id/crates/id-native-shell/src/providers.rs' \
  'pkgs/id/crates/id-caps/src/world_caps.rs' \
  'pkgs/id/crates/id-store/src/tags.rs' \
  'doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md'; do
  test -e "$REPO/$ref" || fail "referenced repository path does not resolve: $ref"
done

for source in \
  'docs.ollama.com/api/introduction' \
  'docs.ollama.com/api/chat' \
  'docs.ollama.com/faq' \
  'developers.openai.com/api/docs/guides/your-data'; do
  grep -qiF "$source" "$DOC" || fail "primary provider source missing: $source"
done
pass 'repository and primary provider sources cited'

merge_commit="$(git -C "$REPO" rev-list --first-parent --merges -n 1 HEAD)"
test -n "$merge_commit" || fail 'branch must include a merge-up from main before scope verification'
base="$(git -C "$REPO" rev-parse "$merge_commit^2")"
changed="$(git -C "$REPO" diff --name-only "$base...HEAD"; git -C "$REPO" status --short | awk '{print $2}')"
if printf '%s\n' "$changed" | grep -v '^$' | grep -vE '^(doc/2026-12-04_design_id6381_provider-disclosure\.md|scripts/check-design-19585\.sh)$' | grep -q .; then
  fail "out-of-scope files changed: $(printf '%s\n' "$changed" | tr '\n' ' ')"
fi
git -C "$REPO" diff --check "$base...HEAD" || fail 'branch diff contains whitespace errors'
pass 'branch remains design-only and diff is whitespace-clean'

printf 'OK: #19585 provider/disclosure design guard green\n'
