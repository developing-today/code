#!/usr/bin/env bash
cd "$(dirname "$0")"
echo VERIFY_17818_START
python3 -c "import yaml, json; yaml.safe_load(open('.github/workflows/id-browser-conformance.yml')); d=json.load(open('.github/test-suite-registry.json')); e=[s for s in d['suites'] if s['id']=='id.browser.indexeddb-conformance']; assert len(e)==1 and e[0]['status']=='mapped'; print('WORKFLOW_AND_REGISTRY_OK')"
test -f pkgs/id/browser/test/indexeddb_conformance.test.ts && echo FILE_ASSERT_OK
cd pkgs/id/browser
nix --extra-experimental-features "nix-command flakes" shell --inputs-from .. nixpkgs#nodejs nixpkgs#chromium --command bash -c "export CHROMIUM_BIN=\$(command -v chromium); node --experimental-transform-types --test test/indexeddb_conformance.test.ts"
echo "SUITE_EXIT=$?"
cd ../..
bash .github/scripts/check-suite-registry.sh . > registry-check-out.txt 2>&1 || true
head -1 registry-check-out.txt
grep "indexeddb_conformance" registry-check-out.txt && echo "STILL_FLAGGED" || echo "INDEXEDDB_NO_LONGER_FLAGGED"
echo VERIFY_17818_DONE
