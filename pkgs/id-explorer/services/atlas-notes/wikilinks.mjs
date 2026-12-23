// Canonical [[ wikilink parser, resolver, and XSS-safe HTML renderer for
// Atlas Notes and Launchpad cross-links (#28661).
//
// Supported syntaxes (with optional `|Label` alias):
//   [[slug]]
//   [[game:<slug>]]
//   [[research:<category>/<slug>]]
//   [[id:<hash>]]
//
// Standard Markdown `[label](url)` links, inline code spans, and fenced code
// blocks are preserved untouched.

const HTML_ESCAPES = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;
const UNSAFE_SCHEME_RE = /^(?:javascript|data|vbscript|file|blob|about):/i;
const ENCODED_TRAVERSAL_RE = /%2e%2e|%2f|%5c/i;
const SLUG_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
const HASH_RE = /^[A-Za-z0-9_-]{4,128}$/;

export const GAME_DOC_PREFIX = "doc/roc-arcade-program/games/";
export const RESEARCH_DOC_PREFIX = "doc/living/research-catalog/";

export function escapeHtml(value) {
  return String(value ?? "").replace(/[&<>"']/g, ch => HTML_ESCAPES[ch]);
}

function isSafeSegment(value) {
  return (
    typeof value === "string" &&
    SLUG_RE.test(value) &&
    !value.includes("..") &&
    !CONTROL_CHAR_RE.test(value)
  );
}

function isSafeRepoBase(repoBase) {
  if (repoBase === undefined || repoBase === null || repoBase === "") return "";
  if (typeof repoBase !== "string") return null;
  if (CONTROL_CHAR_RE.test(repoBase) || repoBase.includes("\\")) return null;
  if (UNSAFE_SCHEME_RE.test(repoBase.trim())) return null;
  if (ENCODED_TRAVERSAL_RE.test(repoBase)) return null;
  if (repoBase.includes("..")) return null;
  if (repoBase.startsWith("//")) return null;
  if (repoBase.includes("://") && !/^https?:\/\//i.test(repoBase)) return null;
  return repoBase.endsWith("/") ? repoBase : repoBase + "/";
}

function isSafeHref(href) {
  if (typeof href !== "string" || !href) return false;
  if (CONTROL_CHAR_RE.test(href) || href.includes("\\")) return false;
  if (UNSAFE_SCHEME_RE.test(href.trim())) return false;
  if (href.startsWith("//")) return false;
  return true;
}

/**
 * Resolve a wikilink target string (without outer `[[` `]]`, optional `|Label` allowed)
 * deterministically to Launchpad URLs and offline repository markdown paths.
 *
 * Returns `null` if the reference is malformed, contains traversal (`..`),
 * control characters, backslashes, or unsafe URL schemes.
 */
export function resolveWikilink(ref, opts = {}) {
  if (typeof ref !== "string") return null;
  const trimmedOuter = ref.trim();
  if (!trimmedOuter) return null;
  if (CONTROL_CHAR_RE.test(ref)) return null;

  const pipeIdx = trimmedOuter.indexOf("|");
  let rawTarget = pipeIdx === -1 ? trimmedOuter : trimmedOuter.slice(0, pipeIdx);
  let rawAlias = pipeIdx === -1 ? null : trimmedOuter.slice(pipeIdx + 1);
  if (pipeIdx !== -1 && rawAlias.indexOf("|") !== -1) return null;

  const target = rawTarget.trim();
  const alias = rawAlias === null ? null : rawAlias.trim() || null;

  if (!target) return null;
  if (CONTROL_CHAR_RE.test(target) || target.includes("\\")) return null;
  if (UNSAFE_SCHEME_RE.test(target) || target.includes("://") || target.startsWith("//")) {
    return null;
  }
  if (ENCODED_TRAVERSAL_RE.test(target) || target.includes("..")) return null;

  const repoBase = isSafeRepoBase(opts?.repoBase);
  if (repoBase === null) return null;
  const offline = Boolean(opts?.offline);

  const colonIdx = target.indexOf(":");
  let kind;
  let slug = null;
  let category = null;
  let hash = null;
  let url = null;
  let playerUrl = null;
  let storeUrl = null;
  let offlinePath = null;
  let defaultLabel;

  if (colonIdx === -1) {
    if (!isSafeSegment(target)) return null;
    kind = "slug";
    slug = target;
    storeUrl = "/try/store/?id=" + encodeURIComponent(slug);
    playerUrl = "/try/player/?app=" + encodeURIComponent(slug);
    url = storeUrl;
    offlinePath = GAME_DOC_PREFIX + slug + ".md";
    defaultLabel = slug;
  } else {
    const prefix = target.slice(0, colonIdx).toLowerCase();
    const rest = target.slice(colonIdx + 1);
    if (!rest || rest.includes(":")) return null;

    if (prefix === "game") {
      if (!isSafeSegment(rest)) return null;
      kind = "game";
      slug = rest;
      playerUrl = "/try/player/?app=" + encodeURIComponent(slug);
      storeUrl = "/try/store/?id=" + encodeURIComponent(slug);
      url = playerUrl;
      offlinePath = GAME_DOC_PREFIX + slug + ".md";
      defaultLabel = slug;
    } else if (prefix === "research") {
      const parts = rest.split("/");
      if (parts.length !== 2) return null;
      const [cat, entry] = parts;
      if (!isSafeSegment(cat) || !isSafeSegment(entry)) return null;
      kind = "research";
      category = cat;
      slug = entry;
      storeUrl = "/try/store/?id=" + encodeURIComponent(slug);
      url = storeUrl;
      offlinePath = RESEARCH_DOC_PREFIX + category + "/" + slug + ".md";
      defaultLabel = category + "/" + slug;
    } else if (prefix === "id") {
      if (!HASH_RE.test(rest)) return null;
      kind = "id";
      hash = rest;
      url = "/try/graph/?id=" + encodeURIComponent(hash);
      offlinePath = null;
      defaultLabel = "id:" + hash;
    } else {
      return null;
    }
  }

  const offlineHref = offlinePath ? repoBase + offlinePath : null;
  if (!isSafeHref(url) || (offlineHref !== null && !isSafeHref(offlineHref))) {
    return null;
  }

  const href = offline && offlineHref ? offlineHref : url;
  const fallbackHref = offline ? url : offlineHref;

  return {
    target,
    kind,
    slug,
    category,
    hash,
    alias,
    label: alias ?? defaultLabel,
    url,
    playerUrl,
    storeUrl,
    offlinePath,
    href,
    fallbackHref,
  };
}

function matchFenceOpen(line) {
  const m = /^[ ]{0,3}(`{3,}|~{3,})/.exec(line);
  if (!m) return null;
  const fence = m[1];
  const char = fence[0];
  if (char === "`" && line.slice(m[0].length).includes("`")) return null;
  return { char, len: fence.length };
}

function isFenceClose(line, fence) {
  const m = /^[ ]{0,3}(`{3,}|~{3,})[ \t]*$/.exec(line);
  if (!m) return false;
  return m[1][0] === fence.char && m[1].length >= fence.len;
}

// Match an inline backtick code span starting at `pos`; returns end index or -1.
function matchInlineCode(line, pos) {
  let len = 0;
  while (pos + len < line.length && line[pos + len] === "`") len++;
  let i = pos + len;
  while (i < line.length) {
    if (line[i] === "`") {
      let run = 0;
      while (i + run < line.length && line[i + run] === "`") run++;
      if (run === len) return i + run;
      i += run;
    } else {
      i++;
    }
  }
  return -1;
}

// Match a standard Markdown link `[label](url)` starting at `pos`; returns end index or -1.
function matchMarkdownLink(line, pos) {
  if (line[pos] !== "[") return -1;
  let depth = 0;
  let i = pos;
  while (i < line.length) {
    const ch = line[i];
    if (ch === "\\" && i + 1 < line.length) {
      i += 2;
      continue;
    }
    if (ch === "`") {
      const codeEnd = matchInlineCode(line, i);
      if (codeEnd !== -1) {
        i = codeEnd;
        continue;
      }
    }
    if (ch === "[") {
      depth++;
    } else if (ch === "]") {
      depth--;
      if (depth === 0) {
        if (line[i + 1] !== "(") return -1;
        let pDepth = 0;
        let j = i + 1;
        while (j < line.length) {
          const dch = line[j];
          if (dch === "\\" && j + 1 < line.length) {
            j += 2;
            continue;
          }
          if (dch === "(") {
            pDepth++;
          } else if (dch === ")") {
            pDepth--;
            if (pDepth === 0) return j + 1;
          }
          j++;
        }
        return -1;
      }
    }
    i++;
  }
  return -1;
}

function scanLine(line, lineOffset, opts, tokens) {
  let i = 0;
  let textStart = 0;
  const flushText = end => {
    if (end > textStart) {
      tokens.push({
        type: "text",
        text: line.slice(textStart, end),
        start: lineOffset + textStart,
        end: lineOffset + end,
      });
    }
  };

  while (i < line.length) {
    const ch = line[i];

    // Preserve inline code spans verbatim.
    if (ch === "`") {
      const codeEnd = matchInlineCode(line, i);
      if (codeEnd !== -1) {
        i = codeEnd;
        continue;
      }
      // Consume unmatched backtick run as plain text.
      while (i < line.length && line[i] === "`") i++;
      continue;
    }

    // Preserve escaped brackets like `\[[not-a-link]]`.
    if (ch === "\\" && i + 1 < line.length) {
      i += 2;
      continue;
    }

    // Preserve standard Markdown links `[label](url)` (including `[[foo]](url)`
    // and `[see [[bar]]](url)`) without breaking them or parsing inside them.
    if (ch === "[") {
      const mdEnd = matchMarkdownLink(line, i);
      if (mdEnd !== -1) {
        i = mdEnd;
        continue;
      }
      if (line[i + 1] === "[") {
        const closeIdx = line.indexOf("]]", i + 2);
        if (closeIdx !== -1) {
          const inner = line.slice(i + 2, closeIdx);
          const resolved = resolveWikilink(inner, opts);
          if (resolved) {
            const end = closeIdx + 2;
            flushText(i);
            tokens.push({
              type: "wikilink",
              raw: line.slice(i, end),
              start: lineOffset + i,
              end: lineOffset + end,
              ...resolved,
            });
            i = end;
            textStart = end;
            continue;
          }
          // Skip past this invalid `[[...]]` so malformed inner text cannot partially trigger.
          i = closeIdx + 2;
          continue;
        }
      }
    }

    i++;
  }

  flushText(line.length);
}

/**
 * Tokenize text into `{ type: "text" }` and `{ type: "wikilink" }` segments,
 * leaving fenced code blocks, inline code spans, and standard Markdown links
 * untouched.
 */
export function tokenizeWikilinks(text, opts = {}) {
  const input = String(text ?? "");
  const tokens = [];
  if (!input) return tokens;

  let offset = 0;
  let fence = null;

  while (offset < input.length) {
    let nl = input.indexOf("\n", offset);
    const hasNewline = nl !== -1;
    const lineEnd = hasNewline ? nl : input.length;
    const rawLine = input.slice(offset, hasNewline ? nl + 1 : input.length);
    const lineContent = hasNewline ? input.slice(offset, nl) : rawLine;
    const lineNoCr = lineContent.endsWith("\r") ? lineContent.slice(0, -1) : lineContent;

    if (fence) {
      tokens.push({
        type: "text",
        text: rawLine,
        start: offset,
        end: offset + rawLine.length,
      });
      if (isFenceClose(lineNoCr, fence)) fence = null;
    } else {
      const opened = matchFenceOpen(lineNoCr);
      if (opened) {
        fence = opened;
        tokens.push({
          type: "text",
          text: rawLine,
          start: offset,
          end: offset + rawLine.length,
        });
      } else {
        scanLine(rawLine, offset, opts, tokens);
      }
    }

    offset = hasNewline ? lineEnd + 1 : input.length;
  }

  return tokens;
}

/**
 * Extract all valid wikilinks from text, preserving character offsets.
 */
export function parseWikilinks(text, opts = {}) {
  return tokenizeWikilinks(text, opts)
    .filter(tok => tok.type === "wikilink")
    .map(({ type: _type, ...link }) => link);
}

/**
 * Render text with valid wikilinks converted to XSS-safe HTML anchor elements.
 * ALL HTML entities in prose, alias labels, attributes, and rejected tokens
 * are escaped.
 */
export function renderWikilinksHTML(text, opts = {}) {
  const tokens = tokenizeWikilinks(text, opts);
  let html = "";
  for (const tok of tokens) {
    if (tok.type === "text") {
      html += escapeHtml(tok.text);
      continue;
    }
    const fallbackAttr = tok.fallbackHref
      ? ` data-fallback-href="${escapeHtml(tok.fallbackHref)}"`
      : "";
    html +=
      `<a class="wikilink wikilink-${escapeHtml(tok.kind)}"` +
      ` href="${escapeHtml(tok.href)}"` +
      ` data-wikilink="${escapeHtml(tok.target)}"` +
      `${fallbackAttr}>${escapeHtml(tok.label)}</a>`;
  }
  return html;
}
