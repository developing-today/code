import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";

const playerPath = path.resolve(import.meta.dirname, "../player/player.mjs");
const playerCssPath = path.resolve(import.meta.dirname, "../player/player.css");
const playerBrowserPath = path.resolve(import.meta.dirname, "./player-browser.mjs");

const playerSrc = readFileSync(playerPath, "utf8");
const playerCss = readFileSync(playerCssPath, "utf8");
const playerBrowserSrc = readFileSync(playerBrowserPath, "utf8");

function loadExportedPureHelpers() {
  const start = playerSrc.indexOf("const SEMANTIC_CLI_HIDDEN_APPS =");
  const end = playerSrc.indexOf("const $ = id => document.getElementById(id);");
  assert.ok(start !== -1 && end > start, "pure semantic helper block not found in player.mjs");

  const block = playerSrc.slice(start, end);
  for (const name of [
    "shouldHideCommandLine",
    "cleanSemanticStatus",
    "dedupeSemanticSurface",
    "serializePastebinCommands",
  ]) {
    assert.match(block, new RegExp(`\\bexport function ${name}\\b`), `${name} must be exported from player.mjs`);
  }

  const executable = block.replace(/^export function /gm, "function ");
  const ctx = {};
  vm.createContext(ctx);
  vm.runInContext(
    `${executable}\nglobalThis.__helpers = { shouldHideCommandLine, cleanSemanticStatus, dedupeSemanticSurface, serializePastebinCommands };`,
    ctx,
  );
  return ctx.__helpers;
}

const {
  shouldHideCommandLine,
  cleanSemanticStatus,
  dedupeSemanticSurface,
  serializePastebinCommands,
} = loadExportedPureHelpers();

// Minimal DOM implementation sufficient to exercise dedupeSemanticSurface().
function makeNode(tagName, { className = "", textContent = "", attrs = {} } = {}) {
  const node = {
    tagName: tagName.toUpperCase(),
    className,
    textContent,
    attrs: { ...attrs },
    parentElement: null,
    children: [],
    append(...kids) {
      for (const kid of kids) {
        kid.parentElement = node;
        node.children.push(kid);
      }
      return node;
    },
    remove() {
      if (!node.parentElement) return;
      const idx = node.parentElement.children.indexOf(node);
      if (idx !== -1) node.parentElement.children.splice(idx, 1);
      node.parentElement = null;
    },
    matches(selector) {
      return selector.split(",").some((part) => {
        const s = part.trim();
        if (!s) return false;
        if (s.startsWith(".")) {
          const want = s.slice(1);
          return node.className.split(/\s+/).includes(want);
        }
        return node.tagName === s.toUpperCase();
      });
    },
    closest(selector) {
      let cur = node;
      while (cur) {
        if (cur.matches(selector)) return cur;
        cur = cur.parentElement;
      }
      return null;
    },
    querySelectorAll(selector) {
      const out = [];
      const walk = (el) => {
        for (const kid of el.children) {
          if (kid.matches(selector)) out.push(kid);
          walk(kid);
        }
      };
      walk(node);
      return out;
    },
  };
  return node;
}

test("oracle: cleanSemanticStatus humanizes raw telemetry for semantic tools and preserves real errors", () => {
  assert.equal(cleanSemanticStatus("theme=default boards=1 topics=0 audit=0", "phpbb"), "1 board · 0 topics");
  assert.equal(cleanSemanticStatus("READY Forums boards=1 theme=default", "phpbb"), "1 board");
  assert.equal(
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | READY sheets cells=5 B1=60 B2=90", "sheets"),
    "5 cells",
  );
  assert.equal(
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | SET_OK A1=40", "sheets"),
    "Saved A1 = 40",
  );
  assert.equal(
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | UNSET_OK A1", "sheets"),
    "Cleared A1",
  );
  assert.equal(
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | ERROR circular reference", "sheets"),
    "ERROR circular reference",
  );
  assert.equal(cleanSemanticStatus("READY whiteboard", "whiteboard"), "Ready");
  assert.equal(
    cleanSemanticStatus("WHITEBOARD viewer=p1 notes=0 frames=0 links=0 ops=0 clock=0 vp=80x24", "whiteboard"),
    "0 notes · 0 frames · 0 links",
  );
  assert.equal(
    cleanSemanticStatus("WHITEBOARD viewer=p1 notes=1 frames=2 links=1 ops=4 clock=4 vp=80x24", "whiteboard"),
    "1 note · 2 frames · 1 link",
  );
  assert.equal(
    cleanSemanticStatus("path=/sample links=5 stripped_scripts=0 stripped_handlers=0 neutralized_urls=0", "html-viewer"),
    "/sample · 5 links",
  );
  assert.equal(
    cleanSemanticStatus("path=/doc links=2 stripped_scripts=1 stripped_handlers=2 neutralized_urls=1", "html-viewer"),
    "/doc · 2 links · 1 script stripped · 2 handlers stripped · 1 URL neutralized",
  );
  assert.equal(cleanSemanticStatus("READY /sample links=5", "html-viewer"), "Ready");
  assert.equal(
    cleanSemanticStatus("SANITIZED scripts=1 handlers=0 urls=2 links=3", "html-viewer"),
    "1 script stripped · 2 URLs neutralized · 3 links",
  );
  assert.equal(cleanSemanticStatus("Status: READY pastebin", "pastebin"), "Status: Ready");
  assert.equal(cleanSemanticStatus("Status: READY calc-basic", "calc-basic"), "Status: Ready");
  assert.equal(cleanSemanticStatus("READY pastebin", "pastebin"), "Ready");
  assert.equal(cleanSemanticStatus("READY calc-basic", "calc-basic"), "Ready");

  // Non-telemetry status and error messages pass through untouched.
  assert.equal(cleanSemanticStatus("Status: ERROR an empty paste is not saved", "pastebin"), "Status: ERROR an empty paste is not saved");
  assert.equal(cleanSemanticStatus("ERROR division by zero", "calc-basic"), "ERROR division by zero");
  assert.equal(cleanSemanticStatus("Connection lost — please retry.", "phpbb"), "Connection lost — please retry.");
  assert.equal(cleanSemanticStatus("See path=/sample for example markup.", "html-viewer"), "See path=/sample for example markup.");
  assert.equal(cleanSemanticStatus("READY to help you move your files", "pastebin"), "READY to help you move your files");

  // No leaked internal telemetry tokens in rewritten outputs.
  const rewritten = [
    cleanSemanticStatus("theme=default boards=1 topics=0 audit=0", "phpbb"),
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | READY sheets cells=5 B1=60 B2=90", "sheets"),
    cleanSemanticStatus("cells=5 order=A1,A2,A3,B1,B2 vp=120x40 | SET_OK A1=40", "sheets"),
    cleanSemanticStatus("WHITEBOARD viewer=p1 notes=0 frames=0 links=0 ops=0 clock=0 vp=80x24", "whiteboard"),
    cleanSemanticStatus("path=/sample links=5 stripped_scripts=0 stripped_handlers=0 neutralized_urls=0", "html-viewer"),
    cleanSemanticStatus("Status: READY pastebin", "pastebin"),
    cleanSemanticStatus("Status: READY calc-basic", "calc-basic"),
  ];
  for (const out of rewritten) {
    assert.doesNotMatch(
      out,
      /\b(theme|vp|order|stripped_scripts|stripped_handlers|neutralized_urls|ops|clock|audit|READY|SET_OK|WHITEBOARD)\b/,
      `leaked telemetry in: ${out}`,
    );
  }
});

test("oracle: dedupeSemanticSurface collapses stacked identical headings and keeps distinct headings", () => {
  for (const [appId, title] of [
    ["pastebin", "Pastebin"],
    ["calc-basic", "Calculator"],
    ["html-viewer", "ID Sample Portal"],
  ]) {
    const surface = makeNode("section");
    const view = makeNode("div", { className: "semantic-view" });
    const page = makeNode("div", { className: "sem-page" });
    page.append(
      makeNode("h1", { className: "sem-page-title", textContent: title }),
      makeNode("h1", { className: "sem-heading", textContent: `  ${title}  ` }),
      makeNode("p", { className: "sem-text", textContent: "Body content" }),
      makeNode("h2", { className: "sem-heading", textContent: title }),
    );
    const card = makeNode("section", { className: "sem-card" });
    card.append(
      makeNode("h3", { className: "sem-card-title", textContent: "Pastes" }),
      makeNode("h3", { className: "sem-heading", textContent: "Pastes" }),
      makeNode("p", { className: "sem-text", textContent: "(no pastes yet)" }),
    );
    page.append(card);
    view.append(page);
    surface.append(view);

    dedupeSemanticSurface(surface, appId);

    assert.deepEqual(
      page.children.filter((c) => /^H[1-6]$/.test(c.tagName)).map((c) => c.textContent.trim()),
      [title, title],
      `${appId}: consecutive duplicate heading removed while non-adjacent heading preserved`,
    );
    assert.deepEqual(
      card.children.filter((c) => /^H[1-6]$/.test(c.tagName)).map((c) => c.textContent.trim()),
      ["Pastes"],
      `${appId}: stacked duplicate card heading collapsed`,
    );
  }
});

test("oracle: dedupeSemanticSurface removes duplicate Post Topic and Start over action buttons without touching table rows", () => {
  // phpbb: keep form Post Topic button, drop duplicate toolbar Post Topic & empty toolbar, keep repeated row Reply locally buttons.
  const phpbbSurface = makeNode("section");
  const phpbbView = makeNode("div", { className: "semantic-view" });
  const table = makeNode("table");
  const row1 = makeNode("tr").append(makeNode("td").append(makeNode("button", { textContent: "Reply locally" })));
  const row2 = makeNode("tr").append(makeNode("td").append(makeNode("button", { textContent: "Reply locally" })));
  table.append(row1, row2);
  const form = makeNode("form", { attrs: { "data-form-id": "create_topic" } });
  const formPostBtn = makeNode("button", { className: "sem-button", textContent: "Post Topic" });
  form.append(formPostBtn);
  const toolbar = makeNode("div", { className: "sem-doc-actions" });
  toolbar.append(makeNode("button", { className: "sem-button", textContent: "  post topic " }));
  phpbbView.append(table, form, toolbar);
  phpbbSurface.append(phpbbView);

  dedupeSemanticSurface(phpbbSurface, "phpbb");

  assert.equal(form.children.length, 1, "form Post Topic button must remain");
  assert.equal(phpbbSurface.querySelectorAll(".sem-doc-actions").length, 0, "empty toolbar must be removed");
  assert.equal(
    phpbbSurface.querySelectorAll("button").filter((b) => b.textContent.trim().toLowerCase() === "post topic").length,
    1,
    "only one Post Topic button may remain",
  );
  assert.equal(
    phpbbSurface.querySelectorAll("button").filter((b) => b.textContent === "Reply locally").length,
    2,
    "per-row Reply locally buttons inside table must be preserved",
  );

  // cron-explain: in-surface duplicate Start over removed; external header Start over also deduplicates toolbar copy.
  const cronSurface = makeNode("section");
  const cronToolbar = makeNode("div", { className: "sem-doc-actions" });
  cronToolbar.append(
    makeNode("button", { className: "sem-button", textContent: "Try an example" }),
    makeNode("button", { className: "sem-button", textContent: "Start over" }),
    makeNode("button", { className: "sem-button", textContent: "start  over" }),
  );
  cronSurface.append(cronToolbar);

  dedupeSemanticSurface(cronSurface, "cron-explain");
  assert.deepEqual(
    cronSurface.querySelectorAll("button").map((b) => b.textContent),
    ["Try an example", "Start over"],
  );

  dedupeSemanticSurface(cronSurface, "cron-explain", { externalActionLabels: ["Start over"] });
  assert.deepEqual(
    cronSurface.querySelectorAll("button").map((b) => b.textContent),
    ["Try an example"],
  );
});

test("oracle: #line is hidden for sheets and dedicated graphical form apps while keeping CLI apps visible", () => {
  for (const appId of ["sheets", "checklist", "vault", "notebook", "todo"]) {
    assert.equal(shouldHideCommandLine(appId), true, `${appId} should hide #line`);
  }
  for (const appId of ["calc-basic", "forums", "paste-vault", "cron-explain", "html-viewer"]) {
    assert.equal(shouldHideCommandLine(appId), false, `${appId} should keep #line`);
  }
  assert.match(playerSrc, /if \(isDedicatedUtility \|\| shouldHideCommandLine\(id\)\) \$\("line"\)\.hidden=true;/);
  assert.doesNotMatch(playerSrc, /dedicatedUtilityApps\s*=\s*new Set\([^)]*"sheets"/);
  assert.match(playerSrc, /"sheets":"Use the Formula Bar to edit cells, then choose Set Cell\."/);
});

test("oracle: pastebin multiline paste serializes escaped dot-lines with . terminator", () => {
  assert.deepEqual(Array.from(serializePastebinCommands("", "Empty")), []);
  assert.deepEqual(Array.from(serializePastebinCommands("\n\n", "Blank")), []);

  assert.deepEqual(
    Array.from(serializePastebinCommands("first line\nsecond line\r\nthird line", "My note")),
    ["paste My note", "first line", "second line", "third line", "."],
  );

  assert.deepEqual(
    Array.from(serializePastebinCommands("alpha\n.\n..kept\n.cancel\n  indented", "")),
    ["paste", "alpha", "..", "...kept", "..cancel", "  indented", "."],
  );

  // Check player.mjs mounts multiline textarea + Save paste button for paste-vault action("paste").
  assert.match(playerSrc, /if \(id === "paste-vault" && name === "paste"\)/);
  assert.match(playerSrc, /createElement\("textarea"\)/);
  assert.match(playerSrc, /saveBtn\.textContent = "Save paste"/);
  assert.match(playerSrc, /serializePastebinCommands\(bodyArea\.value, titleInput\.value\)/);
});

test("oracle: capability banner deduplicates labels and matches player-browser.mjs assertion", () => {
  assert.match(playerSrc, /const unsupportedLabels = \[\.\.\.new Set\(unsupported\.map\(capName\)\)\];/);
  assert.match(playerSrc, /formatList\(unsupportedLabels\)/);
  assert.match(
    playerBrowserSrc,
    /can't reach the shared notes workspace and the shared graph workspace/,
  );
  assert.doesNotMatch(
    playerBrowserSrc,
    /can't reach the shared notes workspace, the shared graph workspace/,
  );
});

test("oracle: player.mjs introduces zero inline <style> tags and styles live in player.css", () => {
  assert.doesNotMatch(playerSrc, /createElement\(\s*['"]style['"]\s*\)/);
  assert.doesNotMatch(playerSrc, /<style\b/i);
  assert.doesNotMatch(playerSrc, /\.style\.cssText\s*=/);
  for (const selector of [
    "#surface .sem-status-bar",
    "#surface .sem-paste-form",
    "#surface .sem-paste-textarea",
    "#surface .sem-paste-actions",
  ]) {
    assert.ok(playerCss.includes(selector), `player.css must declare ${selector}`);
  }
});
