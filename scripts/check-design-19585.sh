#!/usr/bin/env bash
# Usage: bash scripts/check-design-19585.sh (no arguments).
# Contract: this guard accepts no arguments. It exits 0 only when the
# provider/disclosure design and cited source paths are present. Review
# the PR diff against main separately; Fleet's target checkout is shallow.
if (($# != 0)); then
  printf 'usage: bash scripts/check-design-19585.sh\n' >&2
  exit 2
fi
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# certify/operate on some other tree than the cwd worktree (#24071,
# the #24007/#23879 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

REPO="$(git rev-parse --show-toplevel)"
DOC="$REPO/doc/2026-12-04_design_id6381_provider-disclosure.md"

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  exit 1
}
pass() { printf 'PASS: %s\n' "$1"; }

# Cited paths must be regular files, not directories/FIFOs/devices or
# symlinks to unrelated files (#23823): test -e certifies any node.
if [ ! -f "$DOC" ] || [ -L "$DOC" ]; then
  fail 'provider/disclosure design note is missing or not a regular file'
fi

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
  if [ ! -f "$REPO/$ref" ] || [ -L "$REPO/$ref" ]; then
    fail "referenced repository path is not a regular file: $ref"
  fi
done

for source in \
  'docs.ollama.com/api/introduction' \
  'docs.ollama.com/api/chat' \
  'docs.ollama.com/faq' \
  'developers.openai.com/api/docs/guides/your-data'; do
  grep -qiF "$source" "$DOC" || fail "primary provider source missing: $source"
done
pass 'repository and primary provider sources cited'

pass 'provider/disclosure scope guard green'

printf 'OK: #19585 provider/disclosure design guard green\n'
