#!/usr/bin/env bash
# Usage: bash ci-app-browsers.sh (no arguments, inside the offline ID CI image)
set -euo pipefail
if (($# != 0)); then
  echo 'usage: bash ci-app-browsers.sh' >&2
  exit 2
fi

test "$(id -u)" = 1000
test -r "$FONTCONFIG_FILE"
test -r "$PYTHONTZPATH/America/Chicago"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$root"/{apps,contract,e2e,examples,nix,packages} "$work"/
cd "$work/e2e"
ln -s "$NODE_PATH" node_modules
version="$(node -p 'require("@playwright/test/package.json").version')"
test "$version" = "$(jq -er '.devDependencies["@playwright/test"]' package.json)"
grep -Fq "\"@playwright/test@$version\"" bun.lock
echo "Using preinstalled Playwright $version"

# Reading a page title alone passes without a usable font. Verify an
# unpadded inline element, a painted glyph and an actual pointer action.
node <<'JS'
const pw = require("playwright");
const assert = require("node:assert/strict");
(async () => {
  for (const name of ["chromium", "firefox"]) {
    const browser = await pw[name].launch();
    try {
      const page = await browser.newPage();
      await page.setContent('<title>ready</title><a href="#">Decline handoff</a>');
      assert.equal(await page.title(), "ready");
      const link = page.getByRole("link", { name: "Decline handoff" });
      const box = await link.boundingBox();
      assert(box && box.width > 0 && box.height > 0, name + ": empty text layout");
      const ink = await page.evaluate(async () => {
        await document.fonts.ready;
        const context = document.createElement("canvas").getContext("2d");
        context.font = "16px system-ui, sans-serif";
        context.fillText("Chicago", 1, 22);
        return context.getImageData(0, 0, 120, 30).data.some(x => x !== 0);
      });
      assert(ink, name + ": no text pixels");
      await link.evaluate(element => element.addEventListener("click", event => {
        event.preventDefault();
        element.textContent = "clicked";
      }));
      await link.click();
      assert.equal(await page.locator("a").textContent(), "clicked");
      console.log(name, browser.version(), "layout, paint and click passed");
    } finally {
      await browser.close();
    }
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
JS

node node_modules/@playwright/test/cli.js test -c meeting-planner.config.ts
bash ../apps/study/web/build.sh
node node_modules/@playwright/test/cli.js test -c study.config.ts
