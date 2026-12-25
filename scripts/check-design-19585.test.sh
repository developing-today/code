#!/usr/bin/env bash
# Contract test for check-design-19585.sh (#23823): cited refs must be
# regular files; directories/FIFOs/symlinks must not certify the scope.
set -euo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
source_script="$(cd "$(dirname "$0")" && pwd)/check-design-19585.sh"
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/doc" \
  "$tmp/pkgs/id/crates/id-native-shell/src" \
  "$tmp/pkgs/id/crates/id-caps/src" \
  "$tmp/pkgs/id/crates/id-store/src"
cp "$repo_root/doc/2026-12-04_design_id6381_provider-disclosure.md" "$tmp/doc/"
git -C "$tmp" init -q -b main
refs=(
  pkgs/id/crates/id-native-shell/src/providers.rs
  pkgs/id/crates/id-caps/src/world_caps.rs
  pkgs/id/crates/id-store/src/tags.rs
  doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md
)
for ref in "${refs[@]}"; do echo '// fixture' >"$tmp/$ref"; done
(cd "$tmp" && bash "$source_script" >/dev/null)
for ref in "${refs[@]}"; do
  rm "$tmp/$ref"
  mkdir "$tmp/$ref"
  if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
    echo "unexpected success: directory at $ref" >&2
    exit 1
  fi
  rmdir "$tmp/$ref"
  mkfifo "$tmp/$ref"
  if (cd "$tmp" && timeout 5 bash "$source_script" >/dev/null 2>&1); then
    echo "unexpected success: FIFO at $ref" >&2
    exit 1
  fi
  rm "$tmp/$ref"
  ln -s /etc/hostname "$tmp/$ref"
  if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
    echo "unexpected success: symlink at $ref" >&2
    exit 1
  fi
  rm "$tmp/$ref"
  echo '// fixture' >"$tmp/$ref"
done
if bash "$source_script" extra >/dev/null 2>&1; then
  echo "unexpected success: extra argument" >&2
  exit 1
fi
# Redirected git env (#24071): decoy repo must not be certified instead.
mkdir -p "$tmp/decoy" && git -C "$tmp/decoy" init -q -b main
(cd "$tmp" && GIT_DIR="$tmp/decoy/.git" GIT_WORK_TREE="$tmp/decoy" GIT_COMMON_DIR="$tmp/decoy/.git" bash "$source_script" >/dev/null)

echo 'check-design-19585 tests passed'
