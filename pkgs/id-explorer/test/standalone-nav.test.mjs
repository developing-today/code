import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve, dirname } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const read = rel => readFileSync(resolve(repoRoot, rel), "utf8");

function sectionMarkup(html, openId) {
  const start = html.indexOf(`id="${openId}"`);
  assert.ok(start >= 0, `expected element with id="${openId}"`);
  const tagStart = html.lastIndexOf("<", start);
  const tagMatch = html.slice(tagStart).match(/^<([a-z0-9]+)\b/i);
  assert.ok(tagMatch, `could not determine tag name for id="${openId}"`);
  const tag = tagMatch[1].toLowerCase();
  const token = new RegExp(`<(\\/?)${tag}\\b`, "gi");
  token.lastIndex = tagStart;
  let depth = 0;
  let match;
  while ((match = token.exec(html))) {
    depth += match[1] === "/" ? -1 : 1;
    if (depth === 0) return html.slice(tagStart, match.index + match[0].length + 1);
  }
  assert.fail(`unclosed <${tag} id="${openId}">`);
}

test("oracle: every standalone Launchpad surface exposes a plain /try/store/ link", () => {
  const surfaces = [
    ["/try/flight/", "pkgs/id/examples/flock-view/simulator/index.html"],
    ["/try/flight/recordings/", "pkgs/id/examples/flock-view/index.html"],
    ["/try/platforms/", "pkgs/id-explorer/platforms/index.html"],
    ["/try/services/atlas-notes/", "pkgs/id-explorer/services/atlas-notes/index.html"],
    ["/try/services/meeting-planner/", "pkgs/id-explorer/services/meeting-planner/index.html"],
    ["/try/peers/", "pkgs/id/peer-explorer/public/index.html"],
    ["/try/realms/hollow.html", "pkgs/id-explorer/realms/hollow.html"],
    ["/try/realms/expedition.html", "pkgs/id-explorer/realms/expedition.html"],
    ["/try/graph/", "pkgs/id-explorer/graph/index.html"],
  ];

  for (const [route, path] of surfaces) {
    const html = read(path);
    assert.match(
      html,
      /<a\b[^>]*href="\/try\/store\/"[^>]*>/i,
      `${route} (${path}) must link back to /try/store/`,
    );
  }
});

test("oracle: Flight Recorder links back to Flight Simulator and Platforms preserves #target", () => {
  const recorder = read("pkgs/id/examples/flock-view/index.html");
  assert.match(recorder, /<a\b[^>]*href="\/try\/flight\/"[^>]*>/i);

  const platforms = read("pkgs/id-explorer/platforms/index.html");
  assert.match(platforms, /<small\s+id="target">Launchpad<\/small>/);
});

test("oracle: Aurora Reach exposes /try/store/ from #surf (#live), #rescue, and #sailing (#free)", () => {
  const html = read("pkgs/id-explorer/reach/index.html");
  for (const sectionId of ["surf", "rescue", "sailing"]) {
    const chunk = sectionMarkup(html, sectionId);
    assert.match(
      chunk,
      /<a\b[^>]*href="\/try\/store\/"[^>]*>/i,
      `Aurora Reach #${sectionId} must contain a /try/store/ link`,
    );
  }
});

test("oracle: player profile.mjs renders a direct /try/store/ link without forcing ?signin=1 or inline <style>", () => {
  const src = read("pkgs/id-explorer/player/club/profile.mjs");
  assert.doesNotMatch(src, /<style\b/i, "profile.mjs must not inject inline <style>");
  // Cabinet/Super arrivals return to /try/super/; every other hosted
  // arrival keeps the direct Launchpad link. Pin both branches so the
  // conditional cannot silently drop the /try/store/ default (#30740).
  assert.match(src, /back\.href\s*=\s*fromSuper\s*\?\s*["']\/try\/super\/["']\s*:\s*["']\/try\/store\/["']/);
  assert.doesNotMatch(src, /back\.href\s*=[^\n]*\?signin=1/, "profile.mjs back link must not force ?signin=1");
  assert.match(src, /host\.append\(back\)/);
  assert.match(src, /if\s*\(\s*hosted\s*\)/);
});

test("oracle: graph and starter replace stale ID Explorer branding and public.ts rewrites #hosted-note", () => {
  const graph = read("pkgs/id-explorer/graph/index.html");
  assert.doesNotMatch(graph, /ID Explorer|<b>ID<\/b>\s*Explorer/i);
  assert.match(graph, /<title>Connections · ID Launchpad<\/title>/);
  assert.match(graph, /<a\s+class="brand"\s+href="\/try\/store\/"><b>ID<\/b>\s*Launchpad<\/a\s*>/);

  const starter = read("pkgs/id-explorer/starter/index.html");
  assert.doesNotMatch(starter, /ID Explorer|<b>ID<\/b>\s*Explorer/i);
  assert.match(starter, /<title>Everyday apps · ID Launchpad<\/title>/);
  assert.match(starter, /<a\s+class="brand"\s+href="\/"><b>ID<\/b>\s*Launchpad<\/a\s*>/);
  assert.match(starter, /<p\s+id="hosted-note">/);

  const publicTs = read("pkgs/id-explorer/src/public.ts");
  assert.match(publicTs, /rewrite\.on\("#hosted-note"/);
  assert.doesNotMatch(
    publicTs.slice(publicTs.indexOf('rewrite.on("#hosted-note"'), publicTs.indexOf('rewrite.on("#hosted-note"') + 500),
    /hosted node|disappear when it restarts/i,
  );
  assert.match(publicTs, /withTarget\(path,\s*url\)/);
});
