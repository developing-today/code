// Oracle (#26274): the player stylesheet's own rules — at narrow widths no
// interactive control may carry a touch target below 44px, and a
// narrow-width guarantee must exist so later per-game overrides cannot
// silently reintroduce small targets in the 390px layout.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const css = readFileSync(new URL("../player/player.css", import.meta.url), "utf8").replace(
  /\/\*[\s\S]*?\*\//g,
  "",
);

/** Split a stylesheet into {prelude, body} blocks at one nesting level. */
function blocks(source) {
  const out = [];
  let i = 0;
  while (i < source.length) {
    const open = source.indexOf("{", i);
    if (open === -1) break;
    let depth = 1;
    let j = open + 1;
    while (j < source.length && depth > 0) {
      if (source[j] === "{") depth++;
      else if (source[j] === "}") depth--;
      j++;
    }
    out.push({ prelude: source.slice(i, open).trim(), body: source.slice(open + 1, j - 1) });
    i = j;
  }
  return out;
}

const INTERACTIVE = /(^|,)\s*(button|input|textarea|select|summary|\[data-midway\][^{,]*button|#\w+ button|[\w.#-]*button)\b/;

function minHeights(body) {
  return [...body.matchAll(/min-height:\s*(\d+)px/g)].map((m) => Number(m[1]));
}

test("oracle: base interactive controls are at least 44px tall", () => {
  const base = blocks(css).find(
    (b) => b.prelude.includes("button") && b.prelude.includes("select") && !b.prelude.startsWith("@"),
  );
  assert.ok(base, "base control rule exists");
  assert.deepEqual(minHeights(base.body), [44]);
});

test("oracle: no narrow-width media block shrinks an interactive target below 44px", () => {
  const narrow = blocks(css).filter(
    (b) => b.prelude.startsWith("@media") && /max-width:\s*\d+px/.test(b.prelude),
  );
  assert.ok(narrow.length > 0, "narrow media blocks exist");
  for (const block of narrow) {
    for (const rule of blocks(block.body)) {
      if (!INTERACTIVE.test(rule.prelude)) continue;
      for (const px of minHeights(rule.body)) {
        assert.ok(px >= 44, `${rule.prelude} sets min-height ${px}px inside ${block.prelude}`);
      }
    }
  }
});

test("oracle: a max-width 600px guarantee keeps every interactive control at 44px", () => {
  const guarantee = blocks(css).find(
    (b) => b.prelude.startsWith("@media") && /max-width:\s*600px/.test(b.prelude) &&
      blocks(b.body).some((r) => r.prelude.includes("button") && r.prelude.includes("summary")),
  );
  assert.ok(guarantee, "narrow guarantee block exists");
  const rule = blocks(guarantee.body).find((r) => r.prelude.includes("button"));
  assert.deepEqual(minHeights(rule.body), [44]);
});

test("oracle: player and vault ship styles in player.css without runtime <style> injection under strict style-src 'self'", () => {
  const playerJs = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  const vaultJs = readFileSync(new URL("../player/vault.mjs", import.meta.url), "utf8");
  const playerHtml = readFileSync(new URL("../player/index.html", import.meta.url), "utf8");
  const starterTs = readFileSync(new URL("../src/starter.ts", import.meta.url), "utf8");

  for (const [name, src] of [["player/player.mjs", playerJs], ["player/vault.mjs", vaultJs]]) {
    assert.doesNotMatch(src, /createElement\(\s*['"]style['"]\s*\)/, `${name} must not inject <style>`);
    assert.doesNotMatch(src, /<style\b/i, `${name} must not embed <style>`);
    assert.doesNotMatch(src, /ensureMobileStyles|ensureWikilinkStyle|player-mobile-fixes|vault-wikilink-style/);
  }
  assert.doesNotMatch(playerHtml, /<style\b/i);
  assert.match(playerHtml, /<link\b[^>]*rel=["']stylesheet["'][^>]*href=["'](?:\.\/)?player\.css["']/);
  assert.match(starterTs, /superPage \? "style-src 'self' 'unsafe-inline'" : "style-src 'self'"/);

  for (const selector of [
    "#surface .plain-pre.illustrated",
    "#surface .plain-pre.illustrated .midway-scene",
    "#surface .grid-footer, #surface .grid-heading",
    'body[data-utility="1"]',
    'body[data-non-game-utility="1"]',
    'body[data-own-header="1"][data-cabinet="play"] header #title',
    '#keys button[data-emphasis="retry"]',
    "#hold-mode-toggle",
    ".vault-ac",
    '.vault-ac button[aria-selected="true"]',
    ".vault-ac small",
  ]) {
    assert.ok(css.includes(selector), `player.css must include moved selector ${selector}`);
  }
});
