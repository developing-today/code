/**
 * Pure ES module content transposition & dynamic `@ref` engine.
 * Mirrors `pkgs/id/packages/id-transclude/Transclude.roc` for browser/Node UIs.
 *
 * Supports:
 * - Parsing `@ref(target="...", k1="v1", ...)`, `[[target]]`, and `![[target]]`
 *   with escaping (`\@ref(`, `\[[`, `\![[`, `\"`, `\\`) and typed parse errors.
 * - Canonical input manifests (`template_sha`, `date`, `version`, sorted named args)
 *   hashed deterministically with BLAKE3 (byte-for-byte parity with
 *   `id-transclude/Transclude.roc`).
 * - Explicit edit modes:
 *   - `Template`: preserves live `@ref(...)` directives; reopening on a new day
 *     yields a new `instantiationSha` containing that day's inputs.
 *   - `Pinned`: freezes resolved `targetSha` + sorted args into a snapshot so
 *     reopening later yields the exact shown document and `instantiationSha`.
 * - Cycle detection (`maxDepth` + visited target set).
 * - DOM helper `createTranscludeBar(...)`.
 */

import { blake3Hex } from "../graph/blake3.mjs";

const textEncoder = new TextEncoder();

/**
 * Hash arbitrary UTF-8 content to a 64-char lowercase BLAKE3 hex digest.
 * Matches `Blake3.hash_str` in `id-transclude/Transclude.roc`.
 */
export function digestStr(text) {
  return blake3Hex(textEncoder.encode(String(text ?? "")));
}

/**
 * Async BLAKE3 helper returning the same digest as `digestStr`.
 */
export async function digestStrAsync(text) {
  return digestStr(text);
}

// --- Escaping & canonical sorting ---

function escapeQuoted(s) {
  return String(s ?? "")
    .replace(/\\/g, "\\\\")
    .replace(/"/g, '\\"')
    .replace(/\n/g, "\\n")
    .replace(/\r/g, "\\r")
    .replace(/\t/g, "\\t");
}

function compareStrBytes(a, b) {
  const sa = String(a ?? "");
  const sb = String(b ?? "");
  if (sa < sb) return -1;
  if (sa > sb) return 1;
  return 0;
}

/**
 * Canonical lexicographic sort of named arguments by `key`, then `value`.
 */
export function sortArgs(args) {
  return (Array.isArray(args) ? args : [])
    .filter((a) => a && typeof a.key === "string")
    .map((a) => ({ key: a.key, value: String(a.value ?? "") }))
    .sort((a, b) => compareStrBytes(a.key, b.key) || compareStrBytes(a.value, b.value));
}

function isValidKey(key) {
  return /^[A-Za-z0-9_-]+$/.test(key);
}

function unescapeQuoted(inner) {
  let out = "";
  for (let i = 0; i < inner.length; i++) {
    const ch = inner[i];
    if (ch === "\\" && i + 1 < inner.length) {
      const next = inner[i + 1];
      if (next === '"') out += '"';
      else if (next === "\\") out += "\\";
      else if (next === "n") out += "\n";
      else if (next === "r") out += "\r";
      else if (next === "t") out += "\t";
      else out += next;
      i++;
    } else if (ch === '"') {
      return { ok: false };
    } else {
      out += ch;
    }
  }
  return { ok: true, value: out };
}

function parseArgValue(raw) {
  const trimmed = raw.trim();
  if (trimmed.length >= 2 && trimmed.startsWith('"') && trimmed.endsWith('"')) {
    return unescapeQuoted(trimmed.slice(1, -1));
  }
  if (!trimmed) return { ok: false };
  return { ok: true, value: trimmed };
}

function splitArgsCsv(inner) {
  const parts = [];
  let start = 0;
  let inQuote = false;
  for (let i = 0; i < inner.length; i++) {
    const ch = inner[i];
    if (inQuote) {
      if (ch === "\\" && i + 1 < inner.length) {
        i++;
      } else if (ch === '"') {
        inQuote = false;
      }
    } else if (ch === '"') {
      inQuote = true;
    } else if (ch === ",") {
      const part = inner.slice(start, i).trim();
      if (part) parts.push(part);
      start = i + 1;
    }
  }
  const tail = inner.slice(start).trim();
  if (tail) parts.push(tail);
  return parts;
}

function findAtRefClose(str, startIdx) {
  let inQuote = false;
  for (let i = startIdx; i < str.length; i++) {
    const ch = str[i];
    if (inQuote) {
      if (ch === "\\" && i + 1 < str.length) {
        i++;
      } else if (ch === '"') {
        inQuote = false;
      }
    } else if (ch === '"') {
      inQuote = true;
    } else if (ch === ")") {
      return i;
    } else if (ch === "\n" || ch === "\r") {
      return -1;
    }
  }
  return -1;
}

function findCloseBrackets(str, startIdx) {
  for (let i = startIdx; i + 1 < str.length; i++) {
    const ch = str[i];
    if (ch === "\n" || ch === "\r") return -1;
    if (ch === "]" && str[i + 1] === "]") return i;
  }
  return -1;
}

function parseAtRefArgs(inner, raw) {
  const parts = splitArgsCsv(inner);
  const args = [];
  for (const part of parts) {
    const eq = part.indexOf("=");
    if (eq < 0) {
      return { ok: false, error: { kind: "MalformedArg", detail: part } };
    }
    const key = part.slice(0, eq).trim();
    const valRaw = part.slice(eq + 1).trim();
    if (!key || !isValidKey(key)) {
      return { ok: false, error: { kind: "MalformedArg", detail: part } };
    }
    const parsedVal = parseArgValue(valRaw);
    if (!parsedVal.ok) {
      return { ok: false, error: { kind: "MalformedArg", detail: part } };
    }
    args.push({ key, value: parsedVal.value });
  }
  const targetArg = args.find((a) => a.key === "target");
  if (!targetArg || !targetArg.value) {
    return { ok: false, error: { kind: "MissingTarget", detail: raw } };
  }
  const otherArgs = sortArgs(args.filter((a) => a.key !== "target"));
  return {
    ok: true,
    directive: {
      kind: "AtRef",
      target: targetArg.value,
      args: otherArgs,
      raw,
    },
  };
}

/**
 * Parse `@ref(...)`, `[[target]]`, and `![[target]]` directives from `body`.
 * Escaped `\@ref(`, `\[[`, and `\![[` sequences are treated as literal text.
 */
export function parseDirectives(body) {
  const str = String(body ?? "");
  const directives = [];
  let i = 0;
  while (i < str.length) {
    if (str.startsWith("@ref(", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        i += 5;
        continue;
      }
      const closeIdx = findAtRefClose(str, i + 5);
      if (closeIdx < 0) {
        return {
          ok: false,
          error: { kind: "UnclosedDirective", detail: str.slice(i) },
        };
      }
      const raw = str.slice(i, closeIdx + 1);
      const inner = str.slice(i + 5, closeIdx);
      const res = parseAtRefArgs(inner, raw);
      if (!res.ok) return res;
      directives.push(res.directive);
      i = closeIdx + 1;
    } else if (str.startsWith("![[", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        i += 3;
        continue;
      }
      const closeIdx = findCloseBrackets(str, i + 3);
      if (closeIdx < 0) {
        return {
          ok: false,
          error: { kind: "UnclosedDirective", detail: str.slice(i) },
        };
      }
      const raw = str.slice(i, closeIdx + 2);
      const target = str.slice(i + 3, closeIdx).trim();
      if (!target) {
        return { ok: false, error: { kind: "MissingTarget", detail: raw } };
      }
      directives.push({ kind: "Embed", target, args: [], raw });
      i = closeIdx + 2;
    } else if (str.startsWith("[[", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        i += 2;
        continue;
      }
      const closeIdx = findCloseBrackets(str, i + 2);
      if (closeIdx < 0) {
        return {
          ok: false,
          error: { kind: "UnclosedDirective", detail: str.slice(i) },
        };
      }
      const raw = str.slice(i, closeIdx + 2);
      const target = str.slice(i + 2, closeIdx).trim();
      if (!target) {
        return { ok: false, error: { kind: "MissingTarget", detail: raw } };
      }
      directives.push({ kind: "Wikilink", target, args: [], raw });
      i = closeIdx + 2;
    } else {
      i++;
    }
  }
  return { ok: true, directives };
}

/**
 * Format a directive back into its canonical string representation.
 * `@ref` arguments are emitted in canonical sorted order with `target` first.
 */
export function formatDirective(d) {
  if (!d || typeof d !== "object") return "";
  if (d.kind === "Wikilink") return `[[${d.target}]]`;
  if (d.kind === "Embed") return `![[${d.target}]]`;
  const targetPart = `target="${escapeQuoted(d.target)}"`;
  const sorted = sortArgs((d.args || []).filter((a) => a.key !== "target"));
  const parts = [targetPart, ...sorted.map((a) => `${a.key}="${escapeQuoted(a.value)}"`)];
  return `@ref(${parts.join(", ")})`;
}

// --- Manifest, Snapshot & Two-Mode Editing ---

function canonicalArgsKey(args) {
  return sortArgs(args)
    .map((a) => `{"k":"${escapeQuoted(a.key)}","v":"${escapeQuoted(a.value)}"}`)
    .join(",");
}

/**
 * Rewrite unescaped `@ref(...)` directives in `templateBody` into canonical
 * sorted-argument form while preserving all non-directive prose and escaped
 * directives verbatim. Falls back to the raw string if parsing fails.
 */
export function canonicalizeTemplateBody(templateBody) {
  const str = String(templateBody ?? "");
  let out = "";
  let i = 0;
  while (i < str.length) {
    if (str.startsWith("@ref(", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        out += str.slice(i, i + 5);
        i += 5;
        continue;
      }
      const closeIdx = findAtRefClose(str, i + 5);
      if (closeIdx < 0) {
        return str;
      }
      const raw = str.slice(i, closeIdx + 1);
      const inner = str.slice(i + 5, closeIdx);
      const res = parseAtRefArgs(inner, raw);
      if (!res.ok) {
        return str;
      }
      out += formatDirective(res.directive);
      i = closeIdx + 1;
    } else if (str.startsWith("![[", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        out += str.slice(i, i + 3);
        i += 3;
        continue;
      }
      const closeIdx = findCloseBrackets(str, i + 3);
      if (closeIdx < 0) {
        return str;
      }
      out += str.slice(i, closeIdx + 2);
      i = closeIdx + 2;
    } else if (str.startsWith("[[", i)) {
      if (i > 0 && str[i - 1] === "\\") {
        out += str.slice(i, i + 2);
        i += 2;
        continue;
      }
      const closeIdx = findCloseBrackets(str, i + 2);
      if (closeIdx < 0) {
        return str;
      }
      out += str.slice(i, closeIdx + 2);
      i = closeIdx + 2;
    } else {
      out += str[i];
      i++;
    }
  }
  return out;
}

function refToCanonicalJson(r) {
  const argsJson = (r.args || [])
    .map((a) => `{"k":"${escapeQuoted(a.key)}","v":"${escapeQuoted(a.value)}"}`)
    .join(",");
  return `{"ref":"${escapeQuoted(r.ref)}","target_sha":"${escapeQuoted(r.targetSha)}","args":[${argsJson}]}`;
}

/**
 * Build a canonical input manifest and compute `instantiationSha` via BLAKE3.
 */
export function buildManifest(templateBody, date, version, resolvedRefs = []) {
  const templateSha = digestStr(canonicalizeTemplateBody(templateBody));
  const canonicalRefs = (Array.isArray(resolvedRefs) ? resolvedRefs : [])
    .filter((r) => r && typeof r.ref === "string")
    .map((r) => ({
      ref: r.ref,
      targetSha: String(r.targetSha ?? r.target_sha ?? ""),
      args: sortArgs(r.args || []),
      content: String(r.content ?? ""),
    }))
    .sort(
      (a, b) =>
        compareStrBytes(a.ref, b.ref) ||
        compareStrBytes(canonicalArgsKey(a.args), canonicalArgsKey(b.args)) ||
        compareStrBytes(a.targetSha, b.targetSha),
    );

  const refsJson = canonicalRefs.map(refToCanonicalJson).join(",");
  const canonicalJson =
    `{"template_sha":"${escapeQuoted(templateSha)}",` +
    `"date":"${escapeQuoted(date)}",` +
    `"version":"${escapeQuoted(version)}",` +
    `"resolved_refs":[${refsJson}]}`;
  const instantiationSha = digestStr(canonicalJson);

  return {
    templateSha,
    date: String(date ?? ""),
    version: String(version ?? "v1"),
    resolvedRefs: canonicalRefs,
    canonicalJson,
    instantiationSha,
  };
}

function findResolved(resolvedRefs, target, args) {
  const list = Array.isArray(resolvedRefs) ? resolvedRefs : [];
  const targetKey = canonicalArgsKey(args);
  const exact = list.find(
    (r) => r.ref === target && canonicalArgsKey(r.args) === targetKey,
  );
  if (exact) return exact;
  if (!Array.isArray(args) || args.length === 0) {
    return list.find((r) => r.ref === target);
  }
  return undefined;
}

function renderBody(sourceBody, resolvedRefs) {
  const parsed = parseDirectives(sourceBody);
  if (!parsed.ok) return String(sourceBody ?? "");
  let out = String(sourceBody ?? "");
  for (const d of parsed.directives) {
    if (d.kind === "Wikilink") continue;
    const match = findResolved(resolvedRefs, d.target, d.args);
    if (match) {
      out = replaceFirstUnescaped(out, d.raw, match.content);
    }
  }
  return out;
}

function pinDirectivesInBody(sourceBody, resolvedRefs) {
  const parsed = parseDirectives(sourceBody);
  if (!parsed.ok) return String(sourceBody ?? "");
  let out = String(sourceBody ?? "");
  for (const d of parsed.directives) {
    if (d.kind === "Wikilink") continue;
    const match = findResolved(resolvedRefs, d.target, d.args);
    if (!match) continue;
    const baseArgs =
      d.kind === "AtRef"
        ? (d.args || []).filter((a) => a.key !== "sha")
        : (match.args || []).filter((a) => a.key !== "sha");
    const pinnedDir = {
      kind: "AtRef",
      target: d.target,
      args: [...baseArgs, { key: "sha", value: match.targetSha }],
      raw: d.raw,
    };
    out = replaceFirstUnescaped(out, d.raw, formatDirective(pinnedDir));
  }
  return out;
}

/**
 * Instantiate a document template in `Template` mode.
 */
export function instantiate(sourceBody, date, version = "v1", resolvedRefs = []) {
  const manifest = buildManifest(sourceBody, date, version, resolvedRefs);
  const renderedBody = renderBody(sourceBody, manifest.resolvedRefs);
  return {
    mode: "Template",
    sourceBody: String(sourceBody ?? ""),
    renderedBody,
    manifest,
  };
}

/**
 * Edit the root template body while preserving live `@ref(...)` directives.
 * Switches mode back to `Template` and recomputes `templateSha` + `instantiationSha`.
 */
export function editTemplate(snapshot, newSourceBody) {
  const manifest = buildManifest(
    newSourceBody,
    snapshot.manifest.date,
    snapshot.manifest.version,
    snapshot.manifest.resolvedRefs,
  );
  const renderedBody = renderBody(newSourceBody, manifest.resolvedRefs);
  return {
    mode: "Template",
    sourceBody: String(newSourceBody ?? ""),
    renderedBody,
    manifest,
  };
}

/**
 * Pin a snapshot so every resolved ref's `targetSha` and sorted args are
 * frozen inside `sourceBody` and `mode` becomes `Pinned`.
 */
export function pinSnapshot(snapshot) {
  const pinnedSource = pinDirectivesInBody(
    snapshot.sourceBody,
    snapshot.manifest.resolvedRefs,
  );
  return {
    mode: "Pinned",
    sourceBody: pinnedSource,
    renderedBody: snapshot.renderedBody,
    manifest: snapshot.manifest,
  };
}

/**
 * Reopen a snapshot on a potentially new `date` with updated live references.
 * - `Pinned`: returns the exact frozen snapshot unchanged (invariant SHA & body).
 * - `Template`: re-instantiates with the new date and live references (new SHA).
 */
export function reopen(snapshot, newDate, liveRefs) {
  if (snapshot.mode === "Pinned") {
    return snapshot;
  }
  return instantiate(
    snapshot.sourceBody,
    newDate,
    snapshot.manifest.version,
    liveRefs,
  );
}

/**
 * True when a snapshot was opened on a different date than its manifest.
 */
export function isDayRollover(previousDate, currentDate) {
  if (!previousDate || !currentDate) return false;
  return String(previousDate).slice(0, 10) !== String(currentDate).slice(0, 10);
}

// --- Cycle Detection & Recursive Resolution ---

/**
 * Check whether expanding `target` violates `visited` (cycle) or `maxDepth`.
 */
export function checkCycle(target, visited = [], depth = 0, maxDepth = 4) {
  if (depth > maxDepth) {
    return { ok: false, error: { kind: "MaxDepthExceeded", maxDepth } };
  }
  if (visited.includes(target)) {
    return { ok: false, error: { kind: "CycleDetected", target } };
  }
  return { ok: true };
}

function replaceFirstUnescaped(str, raw, replacement) {
  let from = 0;
  while (from <= str.length) {
    const idx = str.indexOf(raw, from);
    if (idx < 0) return str;
    if (idx > 0 && str[idx - 1] === "\\") {
      from = idx + 1;
      continue;
    }
    return str.slice(0, idx) + replacement + str.slice(idx + raw.length);
  }
  return str;
}

/**
 * Recursively resolve `AtRef` and `Embed` directives using `resolver(directive)`.
 * Enforces cycle detection and `maxDepth`.
 */
export function resolveTransclusions(
  sourceBody,
  resolver,
  { maxDepth = 4, date = "", version = "v1", rootId = "__root__" } = {},
) {
  const resolvedMap = new Map();

  function walk(body, visited, depth) {
    const parsed = parseDirectives(body);
    if (!parsed.ok) return { ok: false, error: parsed.error };
    let rendered = String(body ?? "");
    for (const d of parsed.directives) {
      if (d.kind === "Wikilink") continue;
      const cycle = checkCycle(d.target, visited, depth, maxDepth);
      if (!cycle.ok) return cycle;
      const entry = typeof resolver === "function" ? resolver(d) : null;
      if (!entry) continue;
      const child = walk(String(entry.content ?? ""), [...visited, d.target], depth + 1);
      if (!child.ok) return child;
      const effectiveArgs =
        Array.isArray(d.args) && d.args.length > 0 ? d.args : entry.args || [];
      const sortedArgs = sortArgs(effectiveArgs);
      const targetSha = String(entry.targetSha ?? entry.target_sha ?? digestStr(child.rendered));
      const resolvedRef = {
        ref: d.target,
        targetSha,
        args: sortedArgs,
        content: child.rendered,
      };
      resolvedMap.set(`${d.target}\u0000${canonicalArgsKey(sortedArgs)}`, resolvedRef);
      rendered = replaceFirstUnescaped(rendered, d.raw, child.rendered);
    }
    return { ok: true, rendered };
  }

  const walkRes = walk(sourceBody, [rootId], 1);
  if (!walkRes.ok) return walkRes;
  const resolvedRefs = Array.from(resolvedMap.values());
  const manifest = buildManifest(sourceBody, date, version, resolvedRefs);
  return {
    ok: true,
    snapshot: {
      mode: "Template",
      sourceBody: String(sourceBody ?? ""),
      renderedBody: walkRes.rendered,
      manifest,
    },
  };
}

// --- DOM Helper ---

/**
 * Render the Template/Pinned mode bar with SHA chip, day-rollover indicator,
 * and Edit-Template vs Pin-Snapshot chooser.
 */
export function createTranscludeBar({
  doc = typeof document !== "undefined" ? document : null,
  mode = "Template",
  instantiationSha = "",
  dayRollover = false,
  date = "",
  onModeChange = null,
} = {}) {
  if (!doc) return null;
  const normalizedMode = mode === "Pinned" ? "Pinned" : "Template";
  const bar = doc.createElement("div");
  bar.className = "id-transclude-bar";
  bar.setAttribute("role", "region");
  bar.setAttribute("aria-label", "Transclusion mode");
  bar.dataset.mode = normalizedMode;

  const mount = (parent, child) => {
    if (typeof parent.append === "function") parent.append(child);
    else parent.appendChild(child);
  };

  const badge = doc.createElement("span");
  badge.className = `id-tc-badge id-tc-mode-${normalizedMode.toLowerCase()}`;
  badge.textContent = normalizedMode;
  mount(bar, badge);

  const sha = String(instantiationSha || "");
  const shaChip = doc.createElement("span");
  shaChip.className = "id-tc-sha";
  shaChip.textContent = sha ? `sha:${sha.slice(0, 8)}` : "sha:—";
  if (sha) {
    shaChip.title = sha;
    shaChip.dataset.sha = sha;
  }
  mount(bar, shaChip);

  if (date) {
    const dateChip = doc.createElement("span");
    dateChip.className = "id-tc-date";
    dateChip.textContent = String(date).slice(0, 10);
    mount(bar, dateChip);
  }

  if (dayRollover) {
    const rollover = doc.createElement("span");
    rollover.className = "id-tc-rollover";
    rollover.textContent = "New day · fresh instantiation";
    mount(bar, rollover);
  }

  const actions = doc.createElement("div");
  actions.className = "id-tc-actions";

  const tplBtn = doc.createElement("button");
  tplBtn.type = "button";
  tplBtn.className =
    normalizedMode === "Template"
      ? "id-tc-btn id-tc-btn-template active"
      : "id-tc-btn id-tc-btn-template";
  tplBtn.textContent = "Edit Template";
  tplBtn.setAttribute("aria-pressed", String(normalizedMode === "Template"));
  tplBtn.addEventListener("click", () => {
    if (typeof onModeChange === "function") onModeChange("Template");
  });

  const pinBtn = doc.createElement("button");
  pinBtn.type = "button";
  pinBtn.className =
    normalizedMode === "Pinned"
      ? "id-tc-btn id-tc-btn-pin active"
      : "id-tc-btn id-tc-btn-pin";
  pinBtn.textContent = "Pin Snapshot";
  pinBtn.setAttribute("aria-pressed", String(normalizedMode === "Pinned"));
  pinBtn.addEventListener("click", () => {
    if (typeof onModeChange === "function") onModeChange("Pinned");
  });

  mount(actions, tplBtn);
  mount(actions, pinBtn);
  mount(bar, actions);

  return bar;
}
