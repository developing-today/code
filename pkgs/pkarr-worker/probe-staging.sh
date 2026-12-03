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
