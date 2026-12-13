#!/usr/bin/env bash
# Source-snapshot integrity guard for the id workflow (#1569).
#
# Run 40617526037 (2026-10-28) built a torn copy of pkgs/id/src/directory.rs
# that git does not contain: 7 flake checks failed with phantom parse errors
# while the committed file parses and every other workflow on the head
# passed. The divergence point (checkout -> nix flake source copy -> build)
# was never identified, so this guard makes the next occurrence fail fast
# and by name instead of reading as independent code failures:
#
#   snapshot  — at checkout time, record a sha256 manifest of the pkgs/id
#               tree (the git-tracked file set, which is what a flake in a
#               git worktree copies).
#   verify    — after nix is installed, digest the flake source copy in
#               the nix store (the copy the build actually receives) and
#               compare it against the manifest. Any differing, missing,
#               or extra file aborts the job with
#               "source snapshot mismatch" naming the file(s).
#
# Usage:
#   check-id-source-snapshot.sh snapshot <repo-root> <manifest-file>
#   check-id-source-snapshot.sh verify   <repo-root> <manifest-file> <flake-source-dir>/pkgs/id
#
# The verify step's <flake-source-dir> is the pkgs/id subtree of the
# flake source copy. Derive it with getFlake's outPath — the workflow
# previously used `nix flake metadata --json ./pkgs/id | jq -r .path`,
# whose .path is null under Determinate Nix in CI (#1569 wiring fix):
#   nix eval --impure --raw --expr \
#     "(builtins.getFlake \"git+file://$GITHUB_WORKSPACE?dir=pkgs/id\").outPath"
set -euo pipefail
# Caller-set git redirection variables would make every git call below
# operate on some other tree than the intended checkout (#24094, the
# #24071 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

cmd="${1:-}"
root="${2:-}"
manifest="${3:-}"
src="${4:-}"

case "$cmd" in
snapshot) [ "$#" -eq 3 ] || {
  printf 'usage: %q snapshot <repo-root> <manifest-file>\n' "$0" >&2
  exit 2
} ;;
verify) [ "$#" -eq 4 ] || {
  printf 'usage: %q verify <repo-root> <manifest-file> <flake-source-dir>\n' "$0" >&2
  exit 2
} ;;
*)
  printf 'usage: %q snapshot|verify <repo-root> <manifest-file> [flake-source-dir]\n' "$0" >&2
  exit 2
  ;;
esac
if [ -z "$root" ] || [ -z "$manifest" ]; then
  printf 'usage: %q snapshot|verify <repo-root> <manifest-file> [flake-source-dir]\n' "$0" >&2
  exit 2
fi

# Resolve paths before snapshot changes directory, so a relative root is
# interpreted from the caller's working directory, not from pkgs/id.
if ! root="$(cd "$root" 2>/dev/null && pwd -P)"; then
  printf 'source snapshot guard: repo root %q is not a directory\n' "$root" >&2
  exit 2
fi
manifest_dir="$(dirname -- "$manifest")"
manifest_base="$(basename -- "$manifest")"
if ! manifest_dir="$(cd "$manifest_dir" 2>/dev/null && pwd -P)"; then
  printf 'source snapshot guard: manifest directory %q not found\n' "$manifest_dir" >&2
  exit 2
fi
manifest="$manifest_dir/$manifest_base"

id_tree="$root/pkgs/id"
if [ ! -d "$id_tree" ]; then
  printf 'source snapshot guard: %q not found\n' "$id_tree" >&2
  exit 2
fi

# Emit "sha256  relpath" lines (or "LINK target  relpath" for symlinks)
# for every file in the given tree, sorted by path.
digest_tree() {
  local tree="$1"
  (
    cd "$tree"
    # Non-regular entries (FIFO/socket/device) are divergence too: name
    # them instead of silently skipping them in the manifest compare.
    if ! find . ! -type d ! -type l ! -type f -print | grep -q .; then
      :
    else
      find . ! -type d ! -type l ! -type f -print | LC_ALL=C sort | while IFS= read -r p; do
        printf 'source snapshot guard: non-regular entry in %q: %q\n' "$tree" "${p#./}" >&2
      done
      return 1
    fi
    find . -type l -o -type f | LC_ALL=C sort | while IFS= read -r p; do
      rel="${p#./}"
      if [ -L "$p" ]; then
        printf 'LINK %s  %s\n' "$(readlink "$p")" "$rel"
      else
        if ! digest="$(sha256sum -- "$p")"; then
          printf 'source snapshot guard: failed to digest %q\n' "$tree/$rel" >&2
          return 1
        fi
        printf '%s\n' "$digest" | sed 's|  \./|  |'
      fi
    done
  )
}

case "$cmd" in
snapshot)
  # A manifest target that exists but is not a regular file (directory,
  # FIFO, dangling symlink) must refuse up front (#23764): mv would drop
  # the tmp manifest INTO a directory and report success with no manifest
  # at the named path.
  if { [ -e "$manifest" ] || [ -L "$manifest" ]; } && [ ! -f "$manifest" ]; then
    printf 'source snapshot guard: manifest target %q exists and is not a regular file\n' "$manifest" >&2
    exit 2
  fi
  # The flake source copy contains the git-tracked files of pkgs/id;
  # manifest exactly that set so ignored build residue in a dirty local
  # tree cannot false-positive. In CI the checkout is clean, so this is
  # simply every file git knows about under pkgs/id.
  tmp_manifest="$(mktemp "$manifest.tmp.XXXXXX")" || {
    printf 'source snapshot guard: cannot create temporary manifest beside %q\n' "$manifest" >&2
    exit 2
  }
  trap 'rm -f -- "$tmp_manifest"' EXIT
  if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    (
      cd "$id_tree"
      git -C "$root" ls-files -- pkgs/id | sed 's|^pkgs/id/||' | LC_ALL=C sort |
        while IFS= read -r rel; do
          [ -n "$rel" ] || continue
          if [ ! -e "$rel" ] && [ ! -L "$rel" ]; then
            printf 'source snapshot guard: tracked file missing from worktree: %q\n' "$id_tree/$rel" >&2
            exit 1
          fi
          if [ -L "$rel" ]; then
            printf 'LINK %s  %s\n' "$(readlink "$rel")" "$rel"
          elif [ ! -f "$rel" ]; then
            # Tracked path replaced by a FIFO/socket/device in the
            # worktree: sha256sum would hang forever (#23764).
            printf 'source snapshot guard: tracked file is not a regular file: %q\n' "$id_tree/$rel" >&2
            exit 1
          else
            if ! sha256sum -- "$rel"; then
              printf 'source snapshot guard: failed to digest tracked file %q\n' "$id_tree/$rel" >&2
              exit 1
            fi
          fi
        done
    ) >"$tmp_manifest" || exit 1
  else
    digest_tree "$id_tree" >"$tmp_manifest" || exit 1
  fi
  if [ "$(wc -l <"$tmp_manifest")" -eq 0 ]; then
    printf 'source snapshot guard: snapshot recorded no files from %q; refusing an empty manifest\n' "$id_tree" >&2
    exit 1
  fi
  mv -- "$tmp_manifest" "$manifest"
  trap - EXIT
  printf 'source snapshot: recorded %s files from %q\n' "$(wc -l <"$manifest")" "$id_tree"
  ;;
verify)
  if [ -z "$src" ] || [ ! -d "$src" ]; then
    printf 'source snapshot guard: flake source dir %q not found\n' "$src" >&2
    exit 2
  fi
  # The source dir must be the nix store copy, never the checkout
  # tree itself (#23946): verifying pkgs/id against its own snapshot
  # certifies nothing about the copy the build receives, and a
  # mis-derived store path (the #1569 wiring-slip family) would pass
  # vacuously. Resolve symlinks (pwd -P, as root already is) so the
  # symlink spelling of the checkout is refused too.
  if ! src="$(cd "$src" 2>/dev/null && pwd -P)"; then
    printf 'source snapshot guard: flake source dir %q not found\n' "$src" >&2
    exit 2
  fi
  case "$src" in
  "$id_tree" | "$id_tree"/*)
    printf 'source snapshot guard: flake source dir %q is the checkout tree itself — refusing to verify the checkout against its own snapshot\n' "$src" >&2
    exit 2
    ;;
  esac
  if [ ! -f "$manifest" ]; then
    printf 'source snapshot guard: manifest %q missing — run snapshot first\n' "$manifest" >&2
    exit 2
  fi
  if [ "$(wc -l <"$manifest")" -eq 0 ]; then
    printf 'source snapshot guard: manifest %q is empty; refusing to verify an empty snapshot\n' "$manifest" >&2
    exit 2
  fi
  # Guard the mktemp result before use and clean up after (#23946):
  # an empty result under quota turns the redirect into a confusing
  # failure, and an untrapped tmp manifest leaks on every verify.
  actual="$(mktemp)" || actual=""
  if [ -z "$actual" ] || [ ! -f "$actual" ]; then
    echo "source snapshot guard: cannot create temporary manifest for verify" >&2
    exit 2
  fi
  trap 'rm -f -- "$actual" "$actual.diff"' EXIT
  digest_tree "$src" >"$actual"
  if ! diff -u "$manifest" "$actual" >"$actual.diff"; then
    echo "::error::source snapshot mismatch — the nix build source copy of pkgs/id differs from the checkout snapshot:" >&2
    # Name the differing files plainly (paths from both sides of the diff).
    grep -E '^[+-]' "$actual.diff" | grep -vE '^(\+\+\+|---)' |
      sed -E 's/^[+-]([0-9a-f]{64}|LINK [^ ]*)  /  /' | LC_ALL=C sort -u >&2 || true
    printf 'source snapshot mismatch: build copy at %q does not match checkout at %q (see differing files above). This is a CI source-integrity failure (#1569), not a code failure — re-run the job; if it recurs, preserve the manifest and the store path for investigation.\n' "$src" "$id_tree" >&2
    exit 1
  fi
  echo "source snapshot: build source copy verified against checkout ($(wc -l <"$manifest") files)"
  ;;
*)
  printf 'usage: %q snapshot|verify <repo-root> <manifest-file> [flake-source-dir]\n' "$0" >&2
  exit 2
  ;;
esac
