#!/usr/bin/env bash
# Regression test for #23218: the first push from a new worktree must
# publish the branch by explicit name. `git push -u origin HEAD` fails
# from a detached HEAD — the remote reads the destination as a branch
# literally named HEAD ("Did you mean to create a new branch by pushing
# to 'HEAD:refs/heads/HEAD'?"). The documented form
# (`git switch -c <branch>` if detached, then
# `git push -u origin "$(git branch --show-current)"`) publishes
# refs/heads/<branch> and creates no refs/heads/HEAD.
#
# Oracle: a local bare remote. No network, no GitHub.
set -euo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Seed repo with one commit, served through a bare remote.
git init -q "$tmp/seed"
cd "$tmp/seed"
git config user.email "worktree-first-push-test@example.invalid"
git config user.name "worktree-first-push test"
echo hi > file.txt
git add file.txt
git commit -qm "seed commit"
git init -q --bare -b main "$tmp/remote.git"
git push -q "$tmp/remote.git" HEAD:refs/heads/main

# A worktree checked out at a commit: HEAD detached, no local branch.
git clone -q "$tmp/remote.git" "$tmp/wt"
cd "$tmp/wt"
git config user.email "worktree-first-push-test@example.invalid"
git config user.name "worktree-first-push test"
git checkout -q --detach HEAD
if [ -n "$(git branch --show-current)" ]; then
  echo "FAIL: expected a detached HEAD, but a branch is checked out"
  exit 1
fi

# The broken form must fail with the #23218 hint and create nothing.
if git push -u origin HEAD >"$tmp/broken.log" 2>&1; then
  echo "FAIL: 'git push -u origin HEAD' from a detached HEAD unexpectedly succeeded"
  exit 1
fi
if ! grep -q "HEAD:refs/heads/HEAD" "$tmp/broken.log"; then
  echo "FAIL: broken push did not produce the expected HEAD:refs/heads/HEAD hint"
  cat "$tmp/broken.log"
  exit 1
fi
if git --git-dir="$tmp/remote.git" show-ref --verify --quiet "refs/heads/HEAD"; then
  echo "FAIL: refs/heads/HEAD exists on the remote"
  exit 1
fi

# The documented form: name the branch, then push it by explicit name.
git switch -q -c my-feature
git push -q -u origin "$(git branch --show-current)"
if ! git --git-dir="$tmp/remote.git" show-ref --verify --quiet "refs/heads/my-feature"; then
  echo "FAIL: refs/heads/my-feature missing on the remote after the documented push"
  exit 1
fi
if git --git-dir="$tmp/remote.git" show-ref --verify --quiet "refs/heads/HEAD"; then
  echo "FAIL: refs/heads/HEAD exists on the remote after the documented push"
  exit 1
fi

echo "PASS: detached-HEAD 'push -u origin HEAD' fails as in #23218; documented named-branch push publishes refs/heads/my-feature with no refs/heads/HEAD"
