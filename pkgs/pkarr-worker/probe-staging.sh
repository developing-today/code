set +e
echo "NODE=$(node --version) NPM=$(npm --version)"
release="$RUNNER_TEMP/pkarr-release"
mkdir -p "$release"
cd pkgs/pkarr-worker || echo CD_FAIL=$?
cp -- gha-toolchain/package.json gha-toolchain/package-lock.json "$release/"
cp -- cloudflare.config.ts wrangler.jsonc tsconfig.json gha-publish.mjs "$release/"
cp -R -- src "$release/src"
cd "$release" || echo CD2_FAIL=$?
npm ci --ignore-scripts --no-audit --no-fund; echo NPMCI_RC=$?
./node_modules/.bin/cf --version; echo CFVER_RC=$?
GITHUB_SHA=probe ./node_modules/.bin/cf -q build; echo CFBUILD_Q_RC=$?
echo "--- staged .cloudflare inventory ---"
find .cloudflare -type f 2>/dev/null | head -n 40; echo FIND_RC=$?
echo "--- staged ls -a ---"; ls -a
echo "=== non-quiet build ==="
GITHUB_SHA=probe ./node_modules/.bin/cf build; echo CFBUILD_RC=$?
echo "--- staged .cloudflare inventory after non-quiet ---"
find .cloudflare -type f 2>/dev/null | head -n 40
echo "=== v1 jq gates (the #18906 fix) ==="
which jq; echo WHICH_JQ_RC=$?
jq -e '. == {"buildContext":{"isPreview":false}}' .cloudflare/output/v1/config.json > /dev/null; echo GATE1_RC=$?
jq -e '.name == "pkarr"' .cloudflare/output/v1/workers/default/worker.config.json > /dev/null; echo GATE2_RC=$?
echo "--- v1 config.json ---"; cat .cloudflare/output/v1/config.json
echo "--- v1 worker.config.json (head) ---"; head -c 400 .cloudflare/output/v1/workers/default/worker.config.json; echo
echo "=== corrected gate1 (buildContext field) ==="
jq -e '.buildContext == {"isPreview":false}' .cloudflare/output/v1/config.json > /dev/null; echo GATE1B_RC=$?
