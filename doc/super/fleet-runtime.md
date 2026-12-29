# Super verification on Fleet

Use the [Node 24 Bookworm image from the verified run](https://github.com/dezren39/fleet/actions/runs/51287830438) for a SQLite and Chromium check. It includes the Git, curl, unzip and tar prerequisites for Fleet checkout. The default build image lacked npm, and the browser image tried earlier lacked unzip. The project pins playwright-core in `pkgs/id-explorer/package.json`. The image digest pins Node and the base operating system. Package repositories and transitive npm dependencies can still change.

Run from a clean checkout of a pushed commit. Check the runner pool and applicable caps before dispatch. Leave placement and concurrency enforcement enabled. If a pool is full, wait or use an eligible pool within the same policy. The command below uses the personal GitHub pool.

```sh
image=node:24-bookworm@sha256:94e2ee3f505eff24c7ce2b866a6df9285f9652c42c9beefd1070ec3effc13e1f
probe=$(cat <<'CHECKS'
set -eu
cd pkgs/id-explorer
for tool in git curl unzip tar node npm; do command -v "$tool"; done
node -v
npm -v
node -e "require('node:sqlite')"
for pass in cold warm; do
  start=$(date +%s%3N)
  if [ "$pass" = cold ]; then
    npm install --no-audit --no-fund --no-package-lock
    npx playwright-core install --with-deps chromium --only-shell
  else
    npm install --offline --no-audit --no-fund --no-package-lock
    npx --no-install playwright-core install chromium --only-shell
  fi
  run=$(date +%s%3N)
  node --test super/registration.test.mjs super/shell-cache.test.mjs
  node ../../doc/super/bench/shell-upgrade.mjs
  echo "$pass setup_ms=$((run-start)) checks_ms=$(($(date +%s%3N)-run))"
done
CHECKS
)
fleet queue dispatch --repo developing-today/code --surface fleet-personal \
  --runner github --container "$image" --ref "$(git rev-parse HEAD)" \
  --command "$probe" --dispatch --json
```

## Observations on 23 December 2026

Fleet ran revision `d884ea229ed29443b1e056bccc83ba7be4ddf9b7` on Linux with Node 24.24.0. GitHub recorded 15 seconds between workflow creation and job start, 16 seconds for container initialization and one second for the Fleet repository checkout. Target preparation and checkout took about 35 seconds from the start of the execution step until the first tool check. Post-job cleanup took another 47 seconds. These timings exclude coordinator placement before workflow creation.

| Same runner         | Dependency setup | SQLite and Chromium checks |
| ------------------- | ---------------: | -------------------------: |
| First installation  |         20.042 s |                    3.587 s |
| Cached dependencies |          1.302 s |                    3.289 s |

Each pass ran 16 tests with no skips. Chromium rejected a malformed upgrade, retained generation 28 offline and activated generation 29 after retry. The warm pass reused the working directory, npm cache and browser binaries. It measures reuse in a single job. Cross-run cache hit rates and deployment times need separate measurements.

For #27714 the Launchpad worker at `pkgs/id-explorer/store/sw.js` is explicitly included in Biome. On commit `08e5cbeb`, `treefmt --no-cache --fail-on-change pkgs/id-explorer/store/sw.js` processed one file without changes, and `lefthook run pre-commit --file pkgs/id-explorer/store/sw.js` passed. The hotel worker is `pkgs/id-explorer/super/sw.mjs`. Keep changes scoped to explicitly staged files. Verify the worker manifest and cache transition with the checks above, including when the formatting hook selects zero files.
