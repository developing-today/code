#!/usr/bin/env bash
# Regression test for #23218: the documented new-worktree bootstrap push
# must publish the named branch, never a branch literally called HEAD.
#
# Covers the canonical guidance in
# doc/agents/parallel-writers-and-subsessions.md ("Push the empty branch
# first") and doc/platform/worktrees.md ("Publish the branch first"):
# `git push -u origin <branch>`.
#
# The test builds a scratch source repo, a bare remote, and two worktrees:
#   1. a detached-HEAD worktree (the bootstrap shape behind the reported
#      failure) — `git push -u origin HEAD` there must NOT publish
#      anything: no refs/heads/HEAD and no refs/heads/<branch>;
#   2. a named-branch worktree — `git push -u origin <branch>` must
#      publish refs/heads/<branch> and still create no refs/heads/HEAD.
# It also asserts both docs state the explicit-branch command.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BRANCH="feature/worktree-push-first-test"

fail() { echo "FAIL: $*" >&2; exit 1; }

# 0. The canonical docs state the explicit-branch push command.
for doc in doc/agents/parallel-writers-and-subsessions.md doc/platform/worktrees.md; do
  grep -Fq 'git push -u origin <branch>' "$ROOT/$doc" \
    || fail "$doc does not state the explicit-branch push command"
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Scratch source repo with one commit, and a bare remote serving it.
src="$tmp/src"
git init -q -b main "$src"
git -C "$src" config user.email "worktree-push-first-test@example.invalid"
git -C "$src" config user.name "worktree-push-first-test"
printf 'hello\n' >"$src/hello.txt"
git -C "$src" add hello.txt
git -C "$src" commit -qm "seed"
remote="$tmp/remote.git"
git init -q --bare "$remote"
git --git-dir="$remote" symbolic-ref HEAD refs/heads/main
git -C "$src" remote add origin "$remote"
git -C "$src" push -q origin main

clone="$tmp/clone"
git clone -q "$remote" "$clone"

remote_branches() { git -C "$clone" ls-remote origin 'refs/heads/*' | awk '{print $2}'; }

# 1. Detached-HEAD worktree: the forbidden form must publish nothing.
git -C "$clone" worktree add -q --detach "$tmp/detached" origin/main
git -C "$tmp/detached" push -u origin HEAD >"$tmp/bad-push.log" 2>&1 || true
refs="$(remote_branches)"
echo "$refs" | grep -Fqx "refs/heads/main" || fail "bad push disturbed refs/heads/main: $refs"
echo "$refs" | grep -Fq "refs/heads/HEAD" && fail "bad push created refs/heads/HEAD: $refs"
echo "$refs" | grep -Fq "refs/heads/$BRANCH" && fail "bad push created refs/heads/$BRANCH: $refs"

# 2. Named-branch worktree: the documented form publishes the branch.
git -C "$clone" worktree add -q -b "$BRANCH" "$tmp/named" origin/main
git -C "$tmp/named" push -q -u origin "$BRANCH"
refs="$(remote_branches)"
echo "$refs" | grep -Fqx "refs/heads/$BRANCH" || fail "good push did not create refs/heads/$BRANCH: $refs"
echo "$refs" | grep -Fq "refs/heads/HEAD" && fail "good push created refs/heads/HEAD: $refs"
upstream="$(git -C "$tmp/named" rev-parse --abbrev-ref --symbolic-full-name '@{u}')"
[ "$upstream" = "origin/$BRANCH" ] || fail "upstream is $upstream, want origin/$BRANCH"

echo "PASS: explicit-branch push publishes refs/heads/$BRANCH with no refs/heads/HEAD"
