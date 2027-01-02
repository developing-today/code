// Static HTML/CSS/JS UI, accessibility, and mobile conformance guard.
// Oracles (doc/agents/testing-doctrine.md):
//   1. HTML button oracle: every <button> in all 21 pkgs/id-explorer/**/*.html
//      entrypoints declares an explicit type in {"button", "submit", "reset"}.
//   2. HTML landmark/nav/icon oracle: every entrypoint defines <link rel="icon">,
//      <main>, <h1>, and a first-in-body .skip-link whose #fragment resolves to
//      an existing id in the same document (specifically the <main> landmark).
//   3. JS button oracle: every document.createElement("button") in the 14
//      owned modules assigns .type within the following 8 lines.
//      Blocked open-PR files are explicitly listed and skipped until merged:
//      - player/player.mjs (#30796)
//   4. CSS mobile/a11y oracle across all 47 active stylesheets (including
//      super/hotel.css and crew/style.css = 47/47 total):
//      - zero font-size declarations below 11px
//      - at least one :focus-visible selector rule
//      - every :hover selector sits inside an @media (...) block matching hover: hover

import assert from "node:assert/strict";
import fs from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const EXPECTED_HTML_FILES = [
  "community/index.html",
  "crew/index.html",
  "graph/index.html",
  "haven/index.html",
  "leaderboards/index.html",
  "live/races/index.html",
  "pages/index.html",
  "platforms/index.html",
  "player/index.html",
  "player/replays/index.html",
  "reach/index.html",
  "realms/expedition.html",
  "realms/hollow.html",
  "realms/index.html",
  "services/atlas-notes/index.html",
  "services/meeting-planner/index.html",
  "signal/index.html",
  "starter/index.html",
  "store/index.html",
  "super/index.html",
  "system/index.html",
  "tables/index.html",
  "warehouse-sim/index.html",
];

const OWNED_JS_BUTTON_FILES = [
  "super/controls.mjs",
  "super/touch.mjs",
  "super/backroom.mjs",
  "super/cabinet.mjs",
  "super/tube.mjs",
  "community/profile.mjs",
  "platforms/platform.mjs",
  "player/progress.mjs",
  "reach/rescue.mjs",
  "reach/surf.mjs",
  "services/atlas-notes/notes.mjs",
  "signal/app.mjs",
  "store/account.mjs",
  "system/system.mjs",
];

// Documented exclusions for files claimed by open PRs.
export const BLOCKED_JS_BUTTON_FILES = {
  "player/player.mjs": ["#30796"],
};

const OWNED_CSS_FILES = [
  "community/activity.css",
  "community/appearance.css",
  "community/audio.css",
  "community/circles.css",
  "community/dock.css",
  "community/follow.css",
  "community/id-open.css",
  "community/palette.css",
  "community/panel.css",
  "community/people.css",
  "community/private-saves.css",
  "community/shell.css",
  "crew/style.css",
  "graph/graph.css",
  "graph/picker.css",
  "haven/style.css",
  "live/cabinet.css",
  "live/races/race.css",
  "pages/editor.css",
  "pages/pages.css",
  "platforms/platform.css",
  "player/boards.css",
  "player/checklist.css",
  "player/club/garden.css",
  "player/club/pair.css",
  "player/player.css",
  "player/replay.css",
  "player/replays/library.css",
  "player/vault.css",
  "reach/reach.css",
  "realms/hollow.css",
  "realms/journeys.css",
  "realms/party.css",
  "realms/style.css",
  "realms/town-panel.css",
  "realms/trail.css",
  "realms/vale-look.css",
  "realms/vale.css",
  "services/atlas-notes/theme.css",
  "signal/style.css",
  "starter/style.css",
  "store/publish.css",
  "store/store.css",
  "super/fixtures.css",
  "super/hotel.css",
  "system/system.css",
  "tables/workshop.css",
  "warehouse-sim/style.css",
];

function discoverHtmlFiles(dir, prefix = "") {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name.startsWith(".")) continue;
    // build-starter.sh copies the entrypoints into these root-level
    // output directories. Nested folders with the same names are source.
    if (!prefix && entry.isDirectory() &&
        (entry.name === "built" || /^starter-stage[.][a-zA-Z0-9]{8}$/.test(entry.name))) continue;
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...discoverHtmlFiles(full, rel));
    } else if (entry.name.endsWith(".html")) {
      out.push(rel);
    }
  }
  return out.sort();
}

function stripHtmlNonMarkup(html) {
  return html
    .replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\n]/g, " "))
    .replace(/<(script|style)\b[^>]*>[\s\S]*?<\/\1>/gi, (m) =>
      m.replace(/[^\n]/g, " "),
    );
}

function parseAttributes(rawAttrs) {
  const attrs = {};
  const attrRe = /([a-zA-Z_:][-a-zA-Z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  let m;
  while ((m = attrRe.exec(rawAttrs)) !== null) {
    const key = m[1].toLowerCase();
    attrs[key] = m[2] ?? m[3] ?? m[4] ?? "";
  }
  return attrs;
}

function parseStartTags(html) {
  const cleaned = stripHtmlNonMarkup(html);
  const tags = [];
  const tagRe = /<([a-zA-Z][a-zA-Z0-9-]*)(\s[^>]*?)?\/?>/g;
  let m;
  while ((m = tagRe.exec(cleaned)) !== null) {
    const before = cleaned.slice(0, m.index);
    const line = before.split("\n").length;
    tags.push({
      tag: m[1].toLowerCase(),
      attrs: parseAttributes(m[2] ?? ""),
      index: m.index,
      end: m.index + m[0].length,
      line,
    });
  }
  return { cleaned, tags };
}

function stripCssComments(css) {
  return css.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
}

function splitTopLevelKeyword(expr, keyword) {
  const parts = [];
  let depth = 0;
  let start = 0;
  const kwLen = keyword.length;
  const lower = expr.toLowerCase();
  for (let i = 0; i < expr.length; i++) {
    const ch = expr[i];
    if (ch === "(") {
      depth++;
    } else if (ch === ")") {
      depth = Math.max(0, depth - 1);
    } else if (depth === 0 && lower.startsWith(keyword, i)) {
      const prevOk = i === 0 || /[\s)]/.test(expr[i - 1]);
      const nextOk = i + kwLen === expr.length || /[\s(]/.test(expr[i + kwLen]);
      if (prevOk && nextOk) {
        parts.push(expr.slice(start, i).trim());
        start = i + kwLen;
        i += kwLen - 1;
      }
    }
  }
  parts.push(expr.slice(start).trim());
  return parts;
}

function hasBalancedParens(str) {
  let depth = 0;
  for (const ch of str) {
    if (ch === "(") depth++;
    else if (ch === ")") {
      depth--;
      if (depth < 0) return false;
    }
  }
  return depth === 0;
}

// 3-valued evaluation assuming (hover: hover) is FALSE (non-hover device).
// Returns "F" (definitely false), "T" (definitely true), or "U" (unknown).
function evalMediaConditionWhenNoHover(expr) {
  const s = expr.trim();
  if (!s || !hasBalancedParens(s)) return "U";

  const orParts = splitTopLevelKeyword(s, "or");
  if (orParts.length > 1) {
    if (orParts.some((p) => !p)) return "U";
    const vals = orParts.map(evalMediaConditionWhenNoHover);
    if (vals.every((v) => v === "F")) return "F";
    if (vals.some((v) => v === "T")) return "T";
    return "U";
  }

  const andParts = splitTopLevelKeyword(s, "and");
  if (andParts.length > 1) {
    if (andParts.some((p) => !p)) return "U";
    const vals = andParts.map(evalMediaConditionWhenNoHover);
    if (vals.some((v) => v === "F")) return "F";
    if (vals.every((v) => v === "T")) return "T";
    return "U";
  }

  const notMatch = /^not(?=\s|\()/i.exec(s);
  if (notMatch) {
    const inner = s.slice(notMatch[0].length).trim();
    if (!inner) return "U";
    const v = evalMediaConditionWhenNoHover(inner);
    if (v === "F") return "T";
    if (v === "T") return "F";
    return "U";
  }

  if (s.startsWith("(") && s.endsWith(")")) {
    let depth = 0;
    let wrapsAll = true;
    for (let i = 0; i < s.length - 1; i++) {
      if (s[i] === "(") depth++;
      else if (s[i] === ")") depth--;
      if (depth === 0) {
        wrapsAll = false;
        break;
      }
    }
    if (!wrapsAll) return "U";
    const inner = s.slice(1, -1).trim();
    if (/^hover\s*:\s*hover$/i.test(inner)) return "F";
    if (inner.includes("(") || /^not(?=\s|\()/i.test(inner)) {
      return evalMediaConditionWhenNoHover(inner);
    }
    return "U";
  }

  return "U";
}

function isHoverGuardedMedia(header) {
  if (!/^@media\b/i.test(header)) return false;
  const query = header.replace(/^@media\b/i, "").trim();
  if (!query || !hasBalancedParens(query)) return false;
  const clauses = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < query.length; i++) {
    if (query[i] === "(") depth++;
    else if (query[i] === ")") depth = Math.max(0, depth - 1);
    else if (query[i] === "," && depth === 0) {
      clauses.push(query.slice(start, i).trim());
      start = i + 1;
    }
  }
  clauses.push(query.slice(start).trim());
  return clauses.every((clause) => {
    if (!clause) return false;
    // Leading `not <media-type> ...` negates the entire query clause in CSS MQ.
    if (/^not\s+[a-z-]/i.test(clause)) return false;
    const normalized = clause.replace(/^only\s+(?=[a-z-]+\s+and\b)/i, "");
    return evalMediaConditionWhenNoHover(normalized) === "F";
  });
}

function findUnguardedHoverSelectors(css) {
  const cleaned = stripCssComments(css);
  const violations = [];
  const stack = []; // entries: { isMedia: boolean, hoverGuarded: boolean }
  let prelude = "";
  let line = 1;
  let preludeLine = 1;

  for (let i = 0; i < cleaned.length; i++) {
    const ch = cleaned[i];
    if (ch === "\n") {
      line++;
      prelude += ch;
      continue;
    }
    if (ch === "{") {
      const header = prelude.trim();
      const isMedia = /^@media\b/i.test(header);
      const isKeyframes = /^@(?:-webkit-)?keyframes\b/i.test(header);
      const hoverGuarded = isHoverGuardedMedia(header);
      const inHoverGuard = stack.some((s) => s.hoverGuarded);
      const inKeyframes = stack.some((s) => s.isKeyframes);
      if (!isMedia && !isKeyframes && !inKeyframes && header.includes(":hover")) {
        if (!hoverGuarded && !inHoverGuard) {
          violations.push({ line: preludeLine, selector: header.replace(/\s+/g, " ") });
        }
      }
      stack.push({ isMedia, isKeyframes, hoverGuarded });
      prelude = "";
      preludeLine = line;
    } else if (ch === "}") {
      stack.pop();
      prelude = "";
      preludeLine = line;
    } else if (ch === ";" && !/^@/.test(prelude.trimStart())) {
      prelude = "";
      preludeLine = line;
    } else {
      if (prelude.trim() === "" && !/\s/.test(ch)) {
        preludeLine = line;
      }
      prelude += ch;
    }
  }
  return violations;
}

test("HTML inventory matches all 23 pkgs/id-explorer entrypoints", () => {
  const found = discoverHtmlFiles(ROOT);
  assert.deepEqual(found, EXPECTED_HTML_FILES);
});

test("only the generated player trees are excluded from the source inventory", (t) => {
  const root = fs.mkdtempSync(path.join(tmpdir(), "id-html-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  for (const name of ["built/try/player", "starter-stage.H72b4Zm6/try/player",
    "player", "feature/built", "feature/starter-stage.H72b4Zm6", "starter-stage.editor"]) {
    const folder = path.join(root, name);
    fs.mkdirSync(folder, { recursive: true });
    fs.writeFileSync(path.join(folder, "index.html"), "<main></main>");
  }
  assert.deepEqual(discoverHtmlFiles(root), [
    "feature/built/index.html",
    "feature/starter-stage.H72b4Zm6/index.html",
    "player/index.html",
    "starter-stage.editor/index.html",
  ]);
});

const VOID_HTML_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

function parseElementTree(html) {
  const cleaned = stripHtmlNonMarkup(html);
  const stack = [];
  const elements = [];
  const tokenRe = /<\/([a-zA-Z][a-zA-Z0-9-]*)\s*>|<([a-zA-Z][a-zA-Z0-9-]*)(\s[^>]*?)?(\/?)>/g;
  let m;
  while ((m = tokenRe.exec(cleaned)) !== null) {
    if (m[1]) {
      const closeTag = m[1].toLowerCase();
      for (let i = stack.length - 1; i >= 0; i--) {
        if (stack[i].tag === closeTag) {
          stack.length = i;
          break;
        }
      }
      continue;
    }
    const tag = m[2].toLowerCase();
    const attrs = parseAttributes(m[3] ?? "");
    const selfClosing = m[4] === "/" || VOID_HTML_TAGS.has(tag);
    const node = {
      tag,
      attrs,
      ancestors: [...stack],
      index: m.index,
    };
    elements.push(node);
    if (!selfClosing) {
      stack.push(node);
    }
  }
  return elements;
}

for (const rel of EXPECTED_HTML_FILES) {
  test(`HTML conformance oracle: ${rel}`, () => {
    const full = path.join(ROOT, rel);
    const html = fs.readFileSync(full, "utf8");
    const { cleaned, tags } = parseStartTags(html);
    const tree = parseElementTree(html);

    // 1. Every <button> must declare explicit valid type.
    const validTypes = new Set(["button", "submit", "reset"]);
    const badButtons = tags
      .filter((t) => t.tag === "button" && !validTypes.has((t.attrs.type ?? "").toLowerCase()))
      .map((t) => `line ${t.line}: type=${JSON.stringify(t.attrs.type ?? null)}`);
    assert.deepEqual(
      badButtons,
      [],
      `${rel} has untyped or invalid <button> tags: ${badButtons.join(", ")}`,
    );

    // 2. Favicon <link rel="icon" href="...">
    const hasIcon = tags.some(
      (t) =>
        t.tag === "link" &&
        /\bicon\b/i.test(t.attrs.rel ?? "") &&
        Boolean((t.attrs.href ?? "").trim()),
    );
    assert.ok(hasIcon, `${rel} is missing <link rel="icon"> with a non-empty href`);

    // 3. <main> landmark and <h1> heading
    const mainNodes = tree.filter((t) => t.tag === "main");
    assert.equal(mainNodes.length, 1, `${rel} should have exactly one <main> landmark`);
    const hasH1 = tags.some((t) => t.tag === "h1");
    assert.ok(hasH1, `${rel} is missing an <h1> heading`);

    // 4. First element inside <body> is .skip-link pointing to a visible target
    //    that is <main> or wraps <main>, with tabindex="-1" and no hidden ancestor.
    const bodyTag = tags.find((t) => t.tag === "body");
    assert.ok(bodyTag, `${rel} is missing <body>`);
    const firstBodyChild = tags.find((t) => t.index > bodyTag.index);
    assert.ok(firstBodyChild, `${rel} has an empty <body>`);
    assert.equal(
      firstBodyChild.tag,
      "a",
      `${rel} first <body> element must be the skip-link <a>, got <${firstBodyChild.tag}>`,
    );
    assert.match(
      firstBodyChild.attrs.class ?? "",
      /\bskip-link\b/,
      `${rel} first <body> element must have class="skip-link"`,
    );
    const href = firstBodyChild.attrs.href ?? "";
    assert.match(href, /^#[a-zA-Z0-9_-]+$/, `${rel} skip-link href must be an #id fragment`);
    const targetId = href.slice(1);
    const targetMatches = tree.filter((t) => t.attrs.id === targetId);
    assert.equal(
      targetMatches.length,
      1,
      `${rel} skip-link target #${targetId} should match exactly one element, found ${targetMatches.length}`,
    );
    const target = targetMatches[0];
    assert.equal(
      target.attrs.tabindex,
      "-1",
      `${rel} skip-link target #${targetId} must declare tabindex="-1"`,
    );
    const targetHasHidden = Object.hasOwn(target.attrs, "hidden");
    const hiddenAncestor = target.ancestors.find((a) => Object.hasOwn(a.attrs, "hidden"));
    assert.equal(
      targetHasHidden,
      false,
      `${rel} skip-link target #${targetId} must not be hidden on initial load`,
    );
    assert.equal(
      hiddenAncestor,
      undefined,
      `${rel} skip-link target #${targetId} must not sit inside a hidden ancestor (<${hiddenAncestor?.tag} id="${hiddenAncestor?.attrs.id ?? ""}">)`,
    );
    const targetsMain =
      target === mainNodes[0] || mainNodes[0].ancestors.includes(target);
    assert.ok(
      targetsMain,
      `${rel} skip-link target #${targetId} must be or contain the <main> landmark`,
    );

    // Ensure no raw unclosed tags accidentally ate markup.
    assert.ok(cleaned.length === html.length, `${rel} internal length mismatch after stripping`);
  });
}

test("JS button oracle: createElement('button') sets explicit .type in 14 owned modules", () => {
  const missing = [];
  for (const rel of OWNED_JS_BUTTON_FILES) {
    assert.ok(!(rel in BLOCKED_JS_BUTTON_FILES), `${rel} is listed as PR-blocked`);
    const full = path.join(ROOT, rel);
    const lines = fs.readFileSync(full, "utf8").split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      if (!/createElement\s*\(\s*['"]button['"]\s*\)/.test(lines[i])) continue;
      const window = lines.slice(i, Math.min(lines.length, i + 8)).join("\n");
      const hasType =
        /\.type\s*=\s*['"](?:button|submit|reset)['"]/.test(window) ||
        /setAttribute\s*\(\s*['"]type['"]\s*,\s*['"](?:button|submit|reset)['"]\s*\)/.test(window);
      if (!hasType) {
        missing.push(`${rel}:${i + 1}`);
      }
    }
  }
  assert.deepEqual(
    missing,
    [],
    `Missing explicit button .type assignment near: ${missing.join(", ")}`,
  );
});

for (const rel of OWNED_CSS_FILES) {
  test(`CSS mobile/a11y oracle: ${rel}`, () => {
    const full = path.join(ROOT, rel);
    const css = fs.readFileSync(full, "utf8");
    const cleaned = stripCssComments(css);

    // 1. No sub-11px font-size
    const sub11 = [];
    const lines = cleaned.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      const re = /font-size\s*:\s*([0-9]+(?:\.[0-9]+)?)px\b/gi;
      let m;
      while ((m = re.exec(lines[i])) !== null) {
        if (Number(m[1]) < 11) {
          sub11.push(`line ${i + 1}: ${m[0]}`);
        }
      }
    }
    assert.deepEqual(sub11, [], `${rel} has sub-11px font-size: ${sub11.join(", ")}`);

    // 2. :focus-visible present
    assert.match(cleaned, /:focus-visible\b/, `${rel} is missing a :focus-visible rule`);

    // 3. Every :hover rule sits inside @media (hover: hover)
    const unguarded = findUnguardedHoverSelectors(css);
    assert.deepEqual(
      unguarded,
      [],
      `${rel} has unguarded :hover selectors: ${unguarded
        .map((v) => `line ${v.line} (${v.selector})`)
        .join(", ")}`,
    );
  });
}

test("appearance.css protects .skip-link specificity under themed pages (M4-B1 oracle)", () => {
  const css = stripCssComments(
    fs.readFileSync(path.join(ROOT, "community/appearance.css"), "utf8"),
  );
  assert.match(
    css,
    /html\[data-id-theme\]\s+a:not\([^)]*\.skip-link[^)]*\)/,
    "community/appearance.css must exclude .skip-link from generic themed link color override",
  );
  assert.match(
    css,
    /html\[data-id-theme\]\[data-id-theme\]\s+body\s+a\.skip-link\s*\{[^}]*background:\s*var\(--id-panel[^}]*color:\s*var\(--id-text/s,
    "community/appearance.css must protect a.skip-link at (0,3,3) specificity with --id-panel/--id-text",
  );
});

test("live/races/race.css protects dark race surface under light themes without leaking into chrome (M4-B3 oracle)", () => {
  const css = stripCssComments(
    fs.readFileSync(path.join(ROOT, "live/races/race.css"), "utf8"),
  );
  assert.match(
    css,
    /html\[data-id-theme\]\[data-id-theme\]\s+body\s*\{[^}]*background-color:\s*#0c172b/s,
    "live/races/race.css must keep body dark under themed pages",
  );
  assert.match(
    css,
    /html\[data-id-theme\]\[data-id-theme\]\s+body\s+a:not\([^)]*\.skip-link[^)]*\):not\(#id-appearance\s+\*\)/s,
    "live/races/race.css themed link override must exclude .skip-link and #id-appearance *",
  );
  assert.match(
    css,
    /html\[data-id-theme\]\[data-id-theme\]\s+body\s+\.race-links\s+a\s*\{[^}]*background:\s*#132038df[^}]*color:\s*#abffe6/s,
    "live/races/race.css must preserve dark chip background and mint text on .race-links a",
  );
});

test("super/hotel.css and crew/style.css guard base/themed link rules against #id-appearance without raising specificity (M7 oracle)", () => {
  const superCss = stripCssComments(
    fs.readFileSync(path.join(ROOT, "super/hotel.css"), "utf8"),
  );
  assert.match(
    superCss,
    /(^|\n)a:where\(:not\(#id-appearance\s+\*\)\)\s*\{[^}]*color:\s*var\(--mint\)/s,
    "super/hotel.css base `a` rule must use :where(:not(#id-appearance *))",
  );
  assert.match(
    superCss,
    /html\[data-id-theme\]\s+body\[data-shell-mode="super"\]\s+a:not\([^)]*\):where\(:not\(#id-appearance\s+\*\)\)/s,
    "super/hotel.css super-mode themed `a` rule must use :where(:not(#id-appearance *))",
  );
  assert.match(
    superCss,
    /html\[data-id-theme\]\[data-id-theme\]\s+body\s+a:not\([^)]*\):where\(:not\(#id-appearance\s+\*\)\)/s,
    "super/hotel.css themed `a` rule must use :where(:not(#id-appearance *))",
  );
  const crewCss = stripCssComments(
    fs.readFileSync(path.join(ROOT, "crew/style.css"), "utf8"),
  );
  assert.match(
    crewCss,
    /(^|\n)a:where\(:not\(#id-appearance\s+\*\)\)\s*\{[^}]*color:\s*var\(--teal\)/s,
    "crew/style.css base `a` rule must use :where(:not(#id-appearance *))",
  );
});

function splitTopLevelCommas(str) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < str.length; i++) {
    if (str[i] === "(") depth++;
    else if (str[i] === ")") depth = Math.max(0, depth - 1);
    else if (str[i] === "," && depth === 0) {
      parts.push(str.slice(start, i).trim());
      start = i + 1;
    }
  }
  parts.push(str.slice(start).trim());
  return parts.filter(Boolean);
}

function stripParenContents(str) {
  let out = "";
  let depth = 0;
  for (const ch of str) {
    if (ch === "(") {
      depth++;
      out += "(";
    } else if (ch === ")") {
      depth = Math.max(0, depth - 1);
      out += ")";
    } else if (depth === 0) {
      out += ch;
    }
  }
  return out;
}

function findCabinetPlayToolFormHides(css) {
  const cleaned = stripCssComments(css);
  const hits = [];
  const re = /([^{}]+)\{([^{}]*)\}/g;
  let m;
  while ((m = re.exec(cleaned)) !== null) {
    const body = m[2];
    if (!/\bdisplay\s*:\s*none\b/i.test(body)) continue;
    for (const rawSel of splitTopLevelCommas(m[1])) {
      const sel = stripParenContents(rawSel.replace(/\s+/g, " ").trim());
      if (!/body\[data-cabinet="play"\]/i.test(sel)) continue;
      // Split on top-level combinators to isolate the subject compound selector.
      const tokens = sel.split(/(?:\s*>\s*|\s*\+\s*|\s*~\s*|\s+)/).filter(Boolean);
      const subject = tokens[tokens.length - 1] || "";
      if (/\.tool-form(?![\w-])/.test(subject) && !/\[hidden\]|:empty\b/i.test(subject)) {
        hits.push(rawSel.replace(/\s+/g, " ").trim());
      }
    }
  }
  return hits;
}

function hexContrastRatio(fgHex, bgHex) {
  const lum = (hex) => {
    const h = hex.replace(/^#/, "");
    const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h;
    const ch = [0, 2, 4].map((i) => {
      const v = parseInt(full.slice(i, i + 2), 16) / 255;
      return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
  };
  const l1 = lum(fgHex);
  const l2 = lum(bgHex);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function extractCssBlock(css, selectorRe) {
  const cleaned = stripCssComments(css);
  const re = /([^{}]+)\{([^{}]*)\}/g;
  let m;
  while ((m = re.exec(cleaned)) !== null) {
    if (selectorRe.test(m[1].replace(/\s+/g, " ").trim())) return m[2];
  }
  return null;
}

function findMediaBlocks(css) {
  const cleaned = stripCssComments(css);
  const blocks = [];
  const re = /@media\b[^{]*/gi;
  let m;
  while ((m = re.exec(cleaned)) !== null) {
    const braceStart = cleaned.indexOf("{", m.index + m[0].length);
    if (braceStart === -1) break;
    let depth = 0;
    let braceEnd = -1;
    for (let i = braceStart; i < cleaned.length; i++) {
      if (cleaned[i] === "{") depth++;
      else if (cleaned[i] === "}") {
        depth--;
        if (depth === 0) {
          braceEnd = i;
          break;
        }
      }
    }
    if (braceEnd === -1) break;
    blocks.push({
      header: m[0].replace(/\s+/g, " ").trim(),
      body: cleaned.slice(braceStart + 1, braceEnd),
      start: m.index,
      end: braceEnd + 1,
    });
    re.lastIndex = braceEnd + 1;
  }
  return blocks;
}

function stripMediaBlocks(css) {
  const cleaned = stripCssComments(css);
  const blocks = findMediaBlocks(cleaned);
  let out = "";
  let pos = 0;
  for (const b of blocks) {
    out += cleaned.slice(pos, b.start);
    pos = b.end;
  }
  return out + cleaned.slice(pos);
}

test("findUnguardedHoverSelectors rejects OR-clause and MQ4 combinator @media bypasses", () => {
  const rejectedHeaders = [
    "@media (hover: hover), (pointer: coarse)",
    "@media not (hover: hover)",
    "@media not screen and (hover: hover)",
    "@media (hover: hover) or (pointer: fine)",
    "@media (hover: hover) or (hover: none)",
    "@media ((hover: hover) or (pointer: coarse))",
    "@media (hover: hover)or(pointer: fine)",
    "@media (min-width: 600px) and ((hover: hover) or (pointer: fine))",
    "@media (hover: hover) or",
  ];
  for (const header of rejectedHeaders) {
    assert.equal(isHoverGuardedMedia(header), false, `expected rejected: ${header}`);
    assert.equal(
      findUnguardedHoverSelectors(`${header} { .x:hover { color: red; } }`).length,
      1,
      `expected 1 violation for: ${header}`,
    );
  }
  const acceptedHeaders = [
    "@media (hover: hover)",
    "@media (hover: hover) and (min-width: 600px)",
    "@media (hover: hover)and(pointer: fine)",
    "@media only screen and (hover: hover)",
    "@media ((hover: hover) and (min-width: 600px)) or ((hover: hover) and (pointer: fine))",
  ];
  for (const header of acceptedHeaders) {
    assert.equal(isHoverGuardedMedia(header), true, `expected accepted: ${header}`);
    assert.equal(
      findUnguardedHoverSelectors(`${header} { .x:hover { color: red; } }`).length,
      0,
      `expected 0 violations for: ${header}`,
    );
  }
});

test("boards.css and player.css keep .tool-form and #hold-mode-toggle visible in cabinet play mode (Pass 5 M1 oracle)", () => {
  const boardsCss = stripCssComments(
    fs.readFileSync(path.join(ROOT, "player/boards.css"), "utf8"),
  );
  const playerCss = stripCssComments(
    fs.readFileSync(path.join(ROOT, "player/player.css"), "utf8"),
  );
  assert.deepEqual(
    findCabinetPlayToolFormHides(boardsCss),
    [],
    "player/boards.css must not hide .tool-form in data-cabinet=play",
  );
  assert.deepEqual(
    findCabinetPlayToolFormHides(playerCss),
    [],
    "player/player.css must not hide .tool-form in data-cabinet=play",
  );
  assert.deepEqual(
    findCabinetPlayToolFormHides('body[data-cabinet="play"] main > .tool-form { display: none; }'),
    ['body[data-cabinet="play"] main > .tool-form'],
    "hide detector must catch direct-child .tool-form bypasses",
  );
  assert.match(
    playerCss,
    /main:not\(\.bc\)\s*>\s*:not\([^)]*\.tool-form[^)]*\)/,
    "player/player.css must exempt .tool-form from cabinet play hiding rule",
  );
  assert.match(
    playerCss,
    /#controls\s*>\s*:not\([^)]*#hold-mode-toggle[^)]*\)/,
    "player/player.css must exempt #hold-mode-toggle from cabinet play hiding rule",
  );
  const toolFormHasRe = /main:not\(\.bc\):has\(>\s*\.tool-form:not\(\[hidden\],\s*:empty\)\)/;
  const portraitCss = stripMediaBlocks(playerCss);
  const portraitBlock = extractCssBlock(portraitCss, toolFormHasRe);
  assert.ok(
    portraitBlock,
    "player/player.css portrait rule (outside @media) must assign a grid area only for non-hidden, non-empty .tool-form",
  );
  assert.match(
    portraitBlock,
    /grid-template-areas\s*:\s*"bar"\s*"tool"\s*"field"\s*"pad"/,
    "player/player.css portrait .tool-form rule must declare stacked tool grid areas",
  );
  const landscapeMediaBlocks = findMediaBlocks(playerCss).filter((b) =>
    /^@media\s*\(\s*min-aspect-ratio\s*:\s*5\s*\/\s*4\s*\)\s*and\s*\(\s*min-width\s*:\s*480px\s*\)$/i.test(
      b.header,
    ),
  );
  assert.ok(
    landscapeMediaBlocks.length > 0,
    "player/player.css must define @media (min-aspect-ratio: 5 / 4) and (min-width: 480px)",
  );
  const landscapeBlock = landscapeMediaBlocks
    .map((b) => extractCssBlock(b.body, toolFormHasRe))
    .find(Boolean);
  assert.ok(
    landscapeBlock,
    "player/player.css landscape @media block must independently scope .tool-form:not([hidden], :empty)",
  );
  assert.match(
    landscapeBlock,
    /grid-template-areas\s*:\s*"bar bar"\s*"tool field"\s*"tool pad"/,
    "player/player.css landscape .tool-form rule must declare side-by-side tool grid areas",
  );
});

test("checklist.css keeps dark summary/meter and theme-aware warning/delete contrast >= 4.5:1", () => {
  const css = stripCssComments(
    fs.readFileSync(path.join(ROOT, "player/checklist.css"), "utf8"),
  );
  const summaryBlock = extractCssBlock(css, /^\.task-summary$/);
  assert.ok(summaryBlock, "checklist.css must define .task-summary");
  const summaryBg = summaryBlock.match(/background-color\s*:\s*(#[0-9a-f]{3,6})/i)?.[1];
  const summaryFg = summaryBlock.match(/(?:^|[;\s])color\s*:\s*(#[0-9a-f]{3,6})/i)?.[1];
  assert.ok(summaryBg, ".task-summary must declare a solid background-color fallback");
  assert.ok(summaryFg, ".task-summary must declare an explicit foreground color");
  assert.ok(
    hexContrastRatio(summaryFg, summaryBg) >= 4.5,
    `.task-summary contrast ${summaryFg} on ${summaryBg} must be >= 4.5:1`,
  );

  const meterBlock = extractCssBlock(css, /^\.task-meter\s+strong$/);
  assert.ok(meterBlock, "checklist.css must define .task-meter strong");
  const meterFg = meterBlock.match(/(?:^|[;\s])color\s*:\s*(#[0-9a-f]{3,6})/i)?.[1];
  assert.ok(meterFg, ".task-meter strong must declare an explicit foreground color");
  assert.ok(
    hexContrastRatio(meterFg, summaryBg) >= 4.5,
    `.task-meter strong contrast ${meterFg} on ${summaryBg} must be >= 4.5:1`,
  );

  const warnBlock = extractCssBlock(css, /^\.task-warning,\s*\.task-shell\s+\[data-op="delete"\]$/);
  assert.ok(warnBlock, "checklist.css must style .task-warning and [data-op=delete]");
  assert.match(warnBlock, /var\(--id-danger\b/, ".task-warning / [data-op=delete] must use --id-danger");
  const darkFallback = warnBlock.match(/#([0-9a-f]{3,6})/i)?.[0];
  assert.ok(darkFallback && hexContrastRatio(darkFallback, "#151e2c") >= 4.5);

  const lightWarnBlock = extractCssBlock(
    css,
    /^html\[data-id-scheme="light"\]\s+\.task-warning,\s*html\[data-id-scheme="light"\]\s+\.task-shell\s+\[data-op="delete"\]$/,
  );
  assert.ok(lightWarnBlock, "checklist.css must provide a light-scheme rule for .task-warning and [data-op=delete]");
  assert.match(lightWarnBlock, /var\(--id-danger\b/);
  const lightFallback = lightWarnBlock.match(/#([0-9a-f]{3,6})/i)?.[0];
  assert.ok(lightFallback, "light-scheme warning rule must include a dark fallback hex");
  for (const bg of ["#f6f0df", "#edf5eb", "#f1f6ff", "#ffffff"]) {
    assert.ok(
      hexContrastRatio(lightFallback, bg) >= 4.5,
      `light fallback ${lightFallback} on ${bg} must be >= 4.5:1`,
    );
  }
});
