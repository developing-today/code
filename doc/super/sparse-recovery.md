# Recovering a Super worktree

On 23 December 2026, two shallow clones with a blobless origin verified the object reported in #27957. In the isolated sparse clone, the object was absent before the origin fetch. The authoritative origin supplied a 5,061-byte blob. The shared checkout already held the same blob. Both copies reproduced the expected Git object ID. A previously unavailable object can become fetchable again.

## Check the source

Run from the affected repository. Inspect the configured names and fetch rules locally. Avoid printing credential-bearing remote URLs. Confirm that the selected origin points at developing-today/code. A remote named upstream or up is not necessarily a promisor.

```sh
git status --short --branch
git worktree list
git rev-parse --is-shallow-repository
git config --get-regexp '^remote\..*\.(promisor|partialclonefilter|fetch)$'
obj=b54a35919fc69cd23eee743934edd08c4e6244a7
git --no-lazy-fetch cat-file -t "$obj"
```

If that object is absent, use a verified remote. Fetching by object ID leaves branches and the current checkout untouched. The hash comparison checks the complete Git blob including its type and length.

```sh
git fetch --no-tags --no-write-fetch-head --refmap= origin "$obj" &&
  test "$(git --no-lazy-fetch cat-file -t "$obj")" = blob &&
  test "$(git --no-lazy-fetch cat-file blob "$obj" | git hash-object --stdin)" = "$obj"
```

If the server declines direct requests, fetch an advertised branch containing the object in a separate clean clone. Confirm its identity there. An explicit ref and empty refmap avoid stale drive-set mappings and competing updates to remote-tracking refs. Never ignore an unresolved merge input.

## Use a separate directory

Start with a new branch already published at the reviewed base. Supply its name in BRANCH and a fresh absolute directory in WORK. These paths support Super source, the ledger, preflight and repository hooks. Add other app or Android paths explicitly when editing them. Keep builds on Fleet.

```sh
set -eu
: "${BRANCH:?set a published task branch}" "${WORK:?set a new worktree path}"
git fetch --refmap= origin "$BRANCH"
git worktree add --no-checkout -b "$BRANCH" "$WORK" FETCH_HEAD
cd "$WORK"
git sparse-checkout set --cone .github .opencode doc/agents doc/super pkgs/id-explorer pkgs/fleet/doc/agents scripts
git checkout "$BRANCH"
bash scripts/worker-preflight.sh
git status --short --branch
git fetch --refmap= origin main
git merge --no-edit FETCH_HEAD
```

Resolve conflicts in this directory only, retaining new upstream assets and advancing the shell generation if a shipped module changes. After committing reviewed paths, use a normal push and re-fetch the branch. Compare the pushed revision with the Fleet checkout before merging.

```sh
git push origin "HEAD:refs/heads/$BRANCH"
git fetch --refmap= origin "$BRANCH"
test "$(git rev-parse HEAD)" = "$(git rev-parse FETCH_HEAD)"
```

If a ref changes concurrently, inspect the incoming commits and merge the new tip. Do not rewrite remote history, prune worktrees, alter another checkout or reset shared configuration to repair a single integration.
