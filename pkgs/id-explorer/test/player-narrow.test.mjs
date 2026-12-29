// Oracle (#26274): the player stylesheet's own rules — at narrow widths no
// interactive control may carry a touch target below 44px, and a
// narrow-width guarantee must exist so later per-game overrides cannot
// silently reintroduce small targets in the 390px layout.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

function stripComments(source) {
  return source.replace(/\/\*[\s\S]*?\*\//g, "");
}

const css = stripComments(readFileSync(new URL("../player/player.css", import.meta.url), "utf8"));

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

function normalizePrelude(prelude) {
  return prelude.replace(/\s+/g, " ").replace(/\s*,\s*/g, ", ").trim();
}

function findRule(parsedBlocks, selector) {
  const target = normalizePrelude(selector);
  return parsedBlocks.find((b) => normalizePrelude(b.prelude) === target);
}

function hasDeclaration(body, prop, value) {
  const escapedProp = prop.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const escapedValue = value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/\s+/g, "\\s+");
  return new RegExp(`(?:^|;)\\s*${escapedProp}\\s*:\\s*${escapedValue}\\s*(?:;|$)`).test(body);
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

test("oracle: narrow max-width 600px overrides keep #hold-mode-toggle, .vault-ac button, and #midway a at 44px", () => {
  const narrow600 = blocks(css).filter(
    (b) => b.prelude.startsWith("@media") && /max-width:\s*600px/.test(b.prelude),
  );
  const rules = narrow600.flatMap((b) => blocks(b.body));
  const holdRule = findRule(rules, "#hold-mode-toggle");
  assert.ok(holdRule, "narrow override must target #hold-mode-toggle");
  assert.deepEqual(minHeights(holdRule.body), [44]);
  assert.ok(hasDeclaration(holdRule.body, "min-inline-size", "44px"));

  const vaultAcNarrow = findRule(rules, ".vault-ac button, .vault-shell .vault-ac button");
  assert.ok(vaultAcNarrow, "narrow override must target .vault-ac button, .vault-shell .vault-ac button");
  assert.deepEqual(minHeights(vaultAcNarrow.body), [44]);

  const midwayLink = findRule(rules, "#midway a");
  assert.ok(midwayLink, "narrow override must target #midway a");
  assert.deepEqual(minHeights(midwayLink.body), [44]);
  assert.ok(hasDeclaration(midwayLink.body, "display", "inline-flex"));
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
  assert.doesNotMatch(starterTs, /style-src 'self' 'unsafe-inline'/);
  assert.match(starterTs, /"style-src 'self'"/);

  const playerCssIdx = playerHtml.indexOf("player.css");
  const vaultCssIdx = playerHtml.indexOf("vault.css");
  assert.ok(playerCssIdx !== -1 && vaultCssIdx !== -1 && playerCssIdx < vaultCssIdx, "vault.css loads after player.css");

  const playerBlocks = blocks(css);
  const gridText = findRule(playerBlocks, "#surface .grid-footer, #surface .grid-heading");
  assert.ok(gridText, "player.css must keep both grid text selectors in one wrapping rule");
  assert.ok(hasDeclaration(gridText.body, "white-space", "pre-wrap"));
  assert.ok(hasDeclaration(gridText.body, "overflow-wrap", "anywhere"));
  const vaultAcBaseIdx = playerBlocks.findIndex(
    (b) => normalizePrelude(b.prelude) === ".vault-ac button, .vault-shell .vault-ac button",
  );
  assert.ok(vaultAcBaseIdx !== -1, "player.css must raise .vault-ac button specificity via .vault-shell .vault-ac button");
  const vaultAcRule = playerBlocks[vaultAcBaseIdx];
  assert.match(vaultAcRule.body, /min-height:\s*40px\b/);
  assert.match(vaultAcRule.body, /padding:\s*6px 10px\b/);
  const vaultAcActiveIdx = playerBlocks.findIndex(
    (b) => normalizePrelude(b.prelude) === '.vault-ac button[aria-selected="true"]',
  );
  assert.ok(
    vaultAcActiveIdx > vaultAcBaseIdx,
    "selected .vault-ac button rule block must follow .vault-shell .vault-ac button",
  );
  const vaultAcActiveRule = playerBlocks[vaultAcActiveIdx];
  assert.ok(hasDeclaration(vaultAcActiveRule.body, "background", "#332f56"), "selected .vault-ac button must set background: #332f56");
  assert.ok(hasDeclaration(vaultAcActiveRule.body, "border-color", "#968ace"), "selected .vault-ac button must set border-color: #968ace");
  const hoverGuards = playerBlocks.filter(
    (b) => b.prelude.startsWith("@media") && /\(\s*hover\s*:\s*hover\s*\)/i.test(b.prelude),
  );
  const vaultAcHoverRule = hoverGuards.flatMap((b) => blocks(b.body)).find(
    (b) => normalizePrelude(b.prelude) === ".vault-ac button:hover",
  );
  assert.ok(vaultAcHoverRule, ".vault-ac button:hover must sit inside @media (hover: hover)");
  assert.ok(hasDeclaration(vaultAcHoverRule.body, "background", "#332f56"), "hover .vault-ac button must set background: #332f56");
  assert.ok(hasDeclaration(vaultAcHoverRule.body, "border-color", "#968ace"), "hover .vault-ac button must set border-color: #968ace");

  for (const selector of [
    "#surface .plain-pre.illustrated",
    "#surface .plain-pre.illustrated .midway-scene",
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

test("oracle: community panel and audio ship styles in external CSS without runtime <style> injection under strict style-src 'self'", async () => {
  const panelJs = readFileSync(new URL("../community/panel.mjs", import.meta.url), "utf8");
  const panelCss = readFileSync(new URL("../community/panel.css", import.meta.url), "utf8");
  const audioJs = readFileSync(new URL("../community/audio.mjs", import.meta.url), "utf8");
  const audioCss = readFileSync(new URL("../community/audio.css", import.meta.url), "utf8");
  const buildSh = readFileSync(new URL("../build-starter.sh", import.meta.url), "utf8");

  for (const [name, src] of [["community/panel.mjs", panelJs], ["community/audio.mjs", audioJs]]) {
    assert.doesNotMatch(src, /(?:createElement|element)\(\s*['"]style['"]/, `${name} must not inject <style>`);
    assert.doesNotMatch(src, /<style\b/i, `${name} must not embed <style>`);
  }
  assert.doesNotMatch(panelJs, /forumEnhancements/);
  assert.match(panelJs, /href:"\/try\/community\/panel\.css"/);
  assert.match(panelJs, /href:"\/try\/community\/follow\.css"/);
  assert.match(audioJs, /id-audio-settings-css/);
  assert.match(audioJs, /\/try\/community\/audio\.css/);
  assert.match(buildSh, /cp -r community\/\. "\$dest\/community\/"/);

  const panelBlocks = blocks(stripComments(panelCss));
  for (const selector of [
    'button[aria-current="true"], button[aria-pressed="true"]',
    ".thread-reply-nested",
    ".thread-preview",
    ".thread-preview > summary",
    ".thread-preview-list",
    ".thread-preview-item",
    ".cycle-anchor",
  ]) {
    const rule = findRule(panelBlocks, selector);
    assert.ok(rule, `community/panel.css must define exact rule block ${selector}`);
    assert.ok(rule.body.trim().length > 0, `community/panel.css rule block ${selector} must not be empty`);
  }
  const nestedReplyRule = findRule(panelBlocks, ".thread-reply-nested");
  assert.ok(
    hasDeclaration(nestedReplyRule.body, "border-left", "2px solid rgba(128, 241, 198, 0.35)"),
    "community/panel.css .thread-reply-nested must declare border-left: 2px solid rgba(128, 241, 198, 0.35)",
  );

  const audioBlocks = blocks(stripComments(audioCss));
  for (const selector of [
    "#id-audio-dialog",
    "#id-audio-dialog::backdrop",
    "#id-audio-dialog h2",
    "#id-audio-dialog .ia-audio-row",
    "#id-audio-dialog .ia-audio-row:last-of-type",
    "#id-audio-dialog label",
    '#id-audio-dialog input[type="range"]',
    "#id-audio-dialog .ia-audio-actions",
    "#id-audio-dialog button",
    "#id-audio-dialog button.primary",
  ]) {
    const rule = findRule(audioBlocks, selector);
    assert.ok(rule, `community/audio.css must define exact rule block ${selector}`);
    assert.ok(rule.body.trim().length > 0, `community/audio.css rule block ${selector} must not be empty`);
  }
  const audioDialogRule = findRule(audioBlocks, "#id-audio-dialog");
  assert.ok(
    hasDeclaration(audioDialogRule.body, "padding", "18px 20px"),
    "community/audio.css #id-audio-dialog must declare padding: 18px 20px",
  );
  assert.ok(
    hasDeclaration(audioDialogRule.body, "background", "var(--id-panel, var(--surface, #151e2c))"),
    "community/audio.css #id-audio-dialog must declare background: var(--id-panel, var(--surface, #151e2c))",
  );

  const { getSharedAudio, resetSharedAudioForTests } = await import("../community/audio.mjs");
  const byId = new Map();
  const created = [];
  const head = {
    children: [],
    append(...els) {
      for (const el of els) {
        this.children.push(el);
        if (el.id) byId.set(el.id, el);
      }
    },
  };
  const body = {
    children: [],
    append(...els) {
      for (const el of els) {
        this.children.push(el);
        if (el.id) byId.set(el.id, el);
      }
    },
  };
  const makeNode = (tag) => {
    created.push(tag);
    return {
      tag,
      dataset: {},
      style: {},
      children: [],
      setAttribute() {},
      addEventListener() {},
      append(...nodes) { this.children.push(...nodes); },
      querySelectorAll() { return []; },
      showModal() { this.open = true; },
      close() { this.open = false; },
    };
  };
  const prevDoc = globalThis.document;
  globalThis.document = {
    head,
    body,
    getElementById: (id) => byId.get(id) ?? null,
    createElement: makeNode,
  };
  try {
    resetSharedAudioForTests();
    const audio = getSharedAudio();
    audio.openSettingsDialog();
    audio.openSettingsDialog();
    const firstDialog = byId.get("id-audio-dialog");
    assert.ok(firstDialog, "openSettingsDialog must attach #id-audio-dialog");
    byId.delete("id-audio-dialog");
    body.children = body.children.filter((el) => el !== firstDialog);
    audio.openSettingsDialog();
    assert.equal(created.includes("style"), false, "openSettingsDialog must never create a <style> element");
    const recreatedDialog = byId.get("id-audio-dialog");
    assert.ok(recreatedDialog && recreatedDialog !== firstDialog, "openSettingsDialog must recreate removed #id-audio-dialog");
    const link = byId.get("id-audio-settings-css");
    assert.ok(link, "openSettingsDialog must attach #id-audio-settings-css link");
    assert.equal(link.tag, "link");
    assert.equal(link.rel, "stylesheet");
    assert.equal(link.href, "/try/community/audio.css");
    assert.equal(created.filter((t) => t === "link").length, 1, "stylesheet link must be created only once");
    assert.equal(
      head.children.filter((el) => el.id === "id-audio-settings-css").length,
      1,
      "#id-audio-settings-css link must be appended to head only once",
    );
  } finally {
    resetSharedAudioForTests();
    if (prevDoc === undefined) delete globalThis.document;
    else globalThis.document = prevDoc;
  }
});
