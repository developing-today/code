import http from 'node:http';
import net from 'node:net';
import {
  E2EAssertionError,
  TimeoutError,
  assertZeroEscBytes,
  scanEscBytes,
} from '../assertions.mjs';

/**
 * Allocate an ephemeral free TCP port on loopback (default 127.0.0.1).
 */
export async function allocateFreePort(host = '127.0.0.1') {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, host, () => {
      const addr = srv.address();
      const port = typeof addr === 'object' && addr ? addr.port : 0;
      srv.close((err) => (err ? reject(err) : resolve(port)));
    });
  });
}

/**
 * Perform an HTTP request using Node 22 native fetch with timeout and structured output.
 */
export async function httpRequest(url, {
  method = 'GET',
  headers = {},
  body = undefined,
  timeoutMs = 10000,
  redirect = 'follow',
} = {}) {
  const init = {
    method,
    headers,
    redirect,
    signal: AbortSignal.timeout(timeoutMs),
  };
  if (body !== undefined && body !== null) {
    if (typeof body === 'object' && !(body instanceof Uint8Array) && !Buffer.isBuffer(body) && !(body instanceof URLSearchParams)) {
      init.body = JSON.stringify(body);
      init.headers = { 'content-type': 'application/json', ...headers };
    } else {
      init.body = body;
    }
  }

  const res = await fetch(url, init);
  const arrayBuf = await res.arrayBuffer();
  const bytes = Buffer.from(arrayBuf);
  const text = bytes.toString('utf8');
  const headerObj = Object.fromEntries(res.headers.entries());

  return {
    ok: res.ok,
    status: res.status,
    statusText: res.statusText,
    url: res.url,
    headers: headerObj,
    bytes,
    text,
    json() {
      return JSON.parse(text);
    },
  };
}

function isAsciiWs(ch) {
  return ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f';
}

function isAsciiAlpha(ch) {
  const c = ch.charCodeAt(0);
  return (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
}

/**
 * Find the end index (exclusive) of an HTML5 comment starting at `startIdx` (`<!--`).
 * Follows WHATWG HTML5 §13.2.5.45-50:
 * - abrupt empty comments `<!-->` and `<!--->` close immediately
 * - normal comments close on `-->` or `--!>`
 * - unclosed `<!--...` extends to EOF
 */
function scanHtmlCommentEnd(html, startIdx) {
  const j = startIdx + 4;
  if (j < html.length && html[j] === '>') return j + 1;
  if (j + 1 < html.length && html[j] === '-' && html[j + 1] === '>') return j + 2;
  const closeDash = html.indexOf('-->', j);
  const closeBang = html.indexOf('--!>', j);
  if (closeDash === -1 && closeBang === -1) return html.length;
  if (closeDash !== -1 && (closeBang === -1 || closeDash < closeBang)) return closeDash + 3;
  return closeBang + 4;
}

const WINDOWS_1252_C1 = new Map([
  [0x80, 0x20ac], [0x82, 0x201a], [0x83, 0x0192], [0x84, 0x201e], [0x85, 0x2026],
  [0x86, 0x2020], [0x87, 0x2021], [0x88, 0x02c6], [0x89, 0x2030], [0x8a, 0x0160],
  [0x8b, 0x2039], [0x8c, 0x0152], [0x8e, 0x017d], [0x91, 0x2018], [0x92, 0x2019],
  [0x93, 0x201c], [0x94, 0x201d], [0x95, 0x2022], [0x96, 0x2013], [0x97, 0x2014],
  [0x98, 0x02dc], [0x99, 0x2122], [0x9a, 0x0161], [0x9b, 0x203a], [0x9c, 0x0153],
  [0x9e, 0x017e], [0x9f, 0x0178],
]);

const NAMED_HTML_ENTITIES = Object.freeze({
  amp: '&',
  AMP: '&',
  lt: '<',
  LT: '<',
  gt: '>',
  GT: '>',
  quot: '"',
  QUOT: '"',
  apos: "'",
  nbsp: '\u00a0',
  Tab: '\t',
  NewLine: '\n',
  colon: ':',
  sol: '/',
  bsol: '\\',
  period: '.',
  comma: ',',
  semi: ';',
  lpar: '(',
  rpar: ')',
  lsqb: '[',
  rsqb: ']',
  lbrace: '{',
  rbrace: '}',
  equals: '=',
  plus: '+',
  minus: '-',
  lowbar: '_',
  dollar: '$',
  num: '#',
  percnt: '%',
  ast: '*',
  hat: '^',
  tilde: '~',
  vert: '|',
  commat: '@',
  excl: '!',
  quest: '?',
  grave: '`',
  mdash: '\u2014',
  ndash: '\u2013',
  hellip: '\u2026',
  copy: '\u00a9',
  reg: '\u00ae',
});

function decodeNumericCodePoint(cp) {
  if (!Number.isFinite(cp) || cp <= 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) {
    return '\uFFFD';
  }
  if (WINDOWS_1252_C1.has(cp)) {
    return String.fromCodePoint(WINDOWS_1252_C1.get(cp));
  }
  return String.fromCodePoint(cp);
}

/**
 * Decode HTML5 character references (numeric decimal/hex with optional semicolon,
 * and common named character references) in attribute values before inspection.
 */
function decodeHtmlEntities(str) {
  if (typeof str !== 'string' || !str.includes('&')) return str;
  return str.replace(
    /&(?:#[xX]([0-9a-fA-F]+);?|#([0-9]+);?|([a-zA-Z][a-zA-Z0-9]*);)/g,
    (full, hex, dec, named) => {
      if (hex !== undefined) {
        return decodeNumericCodePoint(Number.parseInt(hex, 16));
      }
      if (dec !== undefined) {
        return decodeNumericCodePoint(Number.parseInt(dec, 10));
      }
      if (named !== undefined && Object.hasOwn(NAMED_HTML_ENTITIES, named)) {
        return NAMED_HTML_ENTITIES[named];
      }
      return full;
    },
  );
}

/**
 * Quote-aware HTML5 start tag parser starting at `<` followed by ASCII alpha.
 * Quoted `>` inside double or single quotes NEVER prematurely splits a tag,
 * unquoted attribute values (e.g., `class=xterm`) are parsed accurately, and
 * HTML character references in attribute values are decoded per HTML5.
 */
function parseStartTag(html, startIdx) {
  const len = html.length;
  let i = startIdx + 1;
  const nameStart = i;
  while (i < len && !isAsciiWs(html[i]) && html[i] !== '/' && html[i] !== '>') {
    i += 1;
  }
  const tagName = html.slice(nameStart, i).toLowerCase();
  const attrs = Object.create(null);
  const attrList = [];
  let selfClosing = false;

  while (i < len) {
    while (i < len && isAsciiWs(html[i])) i += 1;
    if (i >= len) break;
    if (html[i] === '>') {
      i += 1;
      break;
    }
    if (html[i] === '/') {
      i += 1;
      if (i < len && html[i] === '>') {
        selfClosing = true;
        i += 1;
        break;
      }
      // Stray `/` inside start tag (e.g. `<canvas/id="t">`) acts as separator in HTML5
      continue;
    }
    const attrStart = i;
    // HTML5 §13.2.5.32: a leading `=` in Before attribute name state starts the attribute name.
    if (html[i] === '=') i += 1;
    while (i < len && !isAsciiWs(html[i]) && html[i] !== '=' && html[i] !== '/' && html[i] !== '>') {
      i += 1;
    }
    const attrName = html.slice(attrStart, i).toLowerCase();
    while (i < len && isAsciiWs(html[i])) i += 1;

    let rawAttrVal = '';
    if (i < len && html[i] === '=') {
      i += 1;
      while (i < len && isAsciiWs(html[i])) i += 1;
      if (i < len && (html[i] === '"' || html[i] === "'")) {
        const quote = html[i];
        i += 1;
        const valStart = i;
        while (i < len && html[i] !== quote) i += 1;
        rawAttrVal = html.slice(valStart, i);
        if (i < len && html[i] === quote) i += 1;
      } else {
        const valStart = i;
        while (i < len && !isAsciiWs(html[i]) && html[i] !== '>') i += 1;
        rawAttrVal = html.slice(valStart, i);
      }
    }

    const attrVal = decodeHtmlEntities(rawAttrVal);
    if (attrName) {
      attrList.push({ name: attrName, value: attrVal });
      if (!Object.hasOwn(attrs, attrName)) {
        attrs[attrName] = attrVal;
      }
    }
  }

  return {
    tagName,
    attrs,
    attrList,
    selfClosing,
    raw: html.slice(startIdx, i),
    start: startIdx,
    end: i,
  };
}

/**
 * Advance past an HTML5 end tag starting at or after its tag name, mirroring
 * `parseStartTag()` and WHATWG HTML5 §13.2.5.8 & §13.2.5.32–39:
 * quotes (`"` / `'`) ONLY open a quoted attribute value immediately after `=`
 * (plus optional ASCII whitespace). Bare quotes in attribute-name position or
 * inside unquoted attribute values NEVER suppress the closing `>`.
 */
function skipEndTagToGt(html, fromIdx) {
  const len = html.length;
  let i = fromIdx;

  // Skip remaining tag-name characters (no-op when caller already passed the tag name)
  while (i < len && !isAsciiWs(html[i]) && html[i] !== '/' && html[i] !== '>') {
    i += 1;
  }

  while (i < len) {
    while (i < len && isAsciiWs(html[i])) i += 1;
    if (i >= len) return len;
    if (html[i] === '>') return i + 1;
    if (html[i] === '/') {
      i += 1;
      if (i < len && html[i] === '>') return i + 1;
      continue;
    }

    // Attribute name state (§13.2.5.32–33): leading `=` and bare quotes are ordinary attr-name chars
    if (html[i] === '=') i += 1;
    while (i < len && !isAsciiWs(html[i]) && html[i] !== '=' && html[i] !== '/' && html[i] !== '>') {
      i += 1;
    }
    while (i < len && isAsciiWs(html[i])) i += 1;

    // Before attribute value state (§13.2.5.35–38): quotes only open values after `=`
    if (i < len && html[i] === '=') {
      i += 1;
      while (i < len && isAsciiWs(html[i])) i += 1;
      if (i >= len) return len;
      if (html[i] === '>') return i + 1;
      if (html[i] === '"' || html[i] === "'") {
        const quote = html[i];
        i += 1;
        while (i < len && html[i] !== quote) i += 1;
        if (i < len && html[i] === quote) i += 1;
      } else {
        while (i < len && !isAsciiWs(html[i]) && html[i] !== '>') i += 1;
      }
    }
  }

  return len;
}

function isTagNameDelimiter(html, idx) {
  if (idx >= html.length) return false;
  const ch = html[idx];
  return isAsciiWs(ch) || ch === '/' || ch === '>';
}

function matchesAsciiLower(html, idx, lowerNeedle) {
  const end = idx + lowerNeedle.length;
  if (end > html.length) return false;
  return html.slice(idx, end).toLowerCase() === lowerNeedle;
}

/**
 * WHATWG HTML5 §13.2.5.6 & §13.2.5.17–34 `<script>` state machine:
 * Tracks `data` <-> `escaped` (`<!--` / `-->`) <-> `double-escaped` (`<script` / `</script>`).
 * Inside `double-escaped`, `</script>` only exits back to `escaped` and NEVER closes the outer `<script>`.
 */
function findScriptClose(html, fromIdx) {
  const len = html.length;
  let i = fromIdx;
  let state = 'data'; // 'data' | 'escaped' | 'double-escaped'
  let dashCount = 0;

  while (i < len) {
    const ch = html[i];

    if (state === 'data') {
      if (ch === '<') {
        if (html.startsWith('<!--', i)) {
          // HTML5 §13.2.5.19: `<!--` enters script data escaped dash dash state (`dashCount = 2`),
          // so abrupt `<!-->` and `<!--->` exit immediately back to `data`.
          state = 'escaped';
          dashCount = 2;
          i += 4;
          continue;
        }
        if (matchesAsciiLower(html, i, '</script') && isTagNameDelimiter(html, i + 8)) {
          return { bodyEnd: i, nextIdx: skipEndTagToGt(html, i + 8), closed: true };
        }
      }
      i += 1;
      continue;
    }

    if (state === 'escaped') {
      if (ch === '-') {
        dashCount = Math.min(2, dashCount + 1);
        i += 1;
        continue;
      }
      if (ch === '>' && dashCount === 2) {
        state = 'data';
        dashCount = 0;
        i += 1;
        continue;
      }
      dashCount = 0;
      if (ch === '<') {
        if (matchesAsciiLower(html, i, '</script') && isTagNameDelimiter(html, i + 8)) {
          return { bodyEnd: i, nextIdx: skipEndTagToGt(html, i + 8), closed: true };
        }
        if (matchesAsciiLower(html, i, '<script') && isTagNameDelimiter(html, i + 7)) {
          state = 'double-escaped';
          i += 7;
          continue;
        }
      }
      i += 1;
      continue;
    }

    // state === 'double-escaped'
    if (ch === '-') {
      dashCount = Math.min(2, dashCount + 1);
      i += 1;
      continue;
    }
    if (ch === '>' && dashCount === 2) {
      // HTML5 §13.2.5.32: `-->` in double-escaped switches directly back to script data state.
      state = 'data';
      dashCount = 0;
      i += 1;
      continue;
    }
    dashCount = 0;
    if (ch === '<' && matchesAsciiLower(html, i, '</script') && isTagNameDelimiter(html, i + 8)) {
      // HTML5 §13.2.5.34: `</script>` exits double-escaped back to escaped without closing `<script>`.
      state = 'escaped';
      i += 8;
      continue;
    }
    i += 1;
  }

  return { bodyEnd: len, nextIdx: len, closed: false };
}

function findRawTextClose(html, fromIdx, tagName) {
  const re = new RegExp(`</${tagName}(?=[\\t\\n\\f\\r />])`, 'gi');
  re.lastIndex = fromIdx;
  const m = re.exec(html);
  if (!m) {
    return { bodyEnd: html.length, nextIdx: html.length, closed: false };
  }
  return {
    bodyEnd: m.index,
    nextIdx: skipEndTagToGt(html, m.index + m[0].length),
    closed: true,
  };
}

const RCDATA_AND_RAWTEXT_TAGS = new Set([
  'style',
  'title',
  'textarea',
  'xmp',
  'iframe',
  'noembed',
  'noframes',
]);

/**
 * Extract visible fallback text inside a `<noscript>...</noscript>` block
 * (scripting-disabled HTML5 parsing: comments and tags stripped, RCDATA/RAWTEXT respected).
 */
function extractNoscriptFallbackText(innerHtml) {
  const len = innerHtml.length;
  let text = '';
  let i = 0;
  while (i < len) {
    if (innerHtml[i] !== '<') {
      const nextLt = innerHtml.indexOf('<', i);
      const end = nextLt === -1 ? len : nextLt;
      text += innerHtml.slice(i, end);
      i = end;
      continue;
    }
    if (innerHtml.startsWith('<!--', i)) {
      i = scanHtmlCommentEnd(innerHtml, i);
      continue;
    }
    const next = i + 1 < len ? innerHtml[i + 1] : '';
    if (next === '!' || next === '?') {
      const gt = innerHtml.indexOf('>', i + 2);
      i = gt === -1 ? len : gt + 1;
      continue;
    }
    if (next === '/') {
      const afterSlash = i + 2 < len ? innerHtml[i + 2] : '';
      if (afterSlash && isAsciiAlpha(afterSlash)) {
        i = skipEndTagToGt(innerHtml, i + 2);
      } else {
        const gt = innerHtml.indexOf('>', i + 2);
        i = gt === -1 ? len : gt + 1;
      }
      continue;
    }
    if (next && isAsciiAlpha(next)) {
      const tag = parseStartTag(innerHtml, i);
      i = tag.end;
      if (tag.tagName === 'script') {
        i = findScriptClose(innerHtml, i).nextIdx;
      } else if (RCDATA_AND_RAWTEXT_TAGS.has(tag.tagName)) {
        const res = findRawTextClose(innerHtml, i, tag.tagName);
        if (tag.tagName === 'textarea' || tag.tagName === 'xmp') {
          text += innerHtml.slice(i, res.bodyEnd);
        }
        i = res.nextIdx;
      }
      continue;
    }
    text += '<';
    i += 1;
  }
  return decodeHtmlEntities(text).trim();
}

/**
 * HTML5-aware document tokenizer:
 * - Strips HTML comments (`<!-- ... -->`, abrupt `<!-->`, `<!--->`, `--!>`, and unclosed `<!--` to EOF)
 *   ONLY outside `<script>`, RCDATA (`<title>`, `<textarea>`), RAWTEXT (`<style>`, `<xmp>`, `<iframe>`,
 *   `<noembed>`, `<noframes>`), `<plaintext>`, and `<noscript>` elements.
 * - Implements WHATWG HTML5 §13.2.5.17–34 `<script>` escaped / double-escaped state transitions.
 * - Uses quote-aware tag/attribute parsing with HTML character reference decoding.
 * - Extracts `<noscript>...</noscript>` blocks outside comments while isolating inner comments from
 *   the outer scripting-enabled DOM.
 */
function tokenizeHtml(rawHtml) {
  const html = String(rawHtml ?? '');
  const len = html.length;
  let hasDoctypeHtml = false;
  const startTags = [];
  const scripts = [];
  const noscripts = [];

  let i = 0;
  while (i < len) {
    const ch = html[i];
    if (ch !== '<') {
      const nextLt = html.indexOf('<', i);
      i = nextLt === -1 ? len : nextLt;
      continue;
    }

    // HTML comment outside raw-text / RCDATA / script elements
    if (html.startsWith('<!--', i)) {
      i = scanHtmlCommentEnd(html, i);
      continue;
    }

    const next = i + 1 < len ? html[i + 1] : '';

    // DOCTYPE / declaration / bogus `<!...>` or `<?...>`
    if (next === '!' || next === '?') {
      const gt = html.indexOf('>', i + 2);
      const end = gt === -1 ? len : gt + 1;
      if (next === '!') {
        const decl = html.slice(i, end);
        if (/^<!doctype\s+html(?=[\t\n\f\r >]|$)/i.test(decl)) {
          hasDoctypeHtml = true;
        }
      }
      i = end;
      continue;
    }

    // End tag `</...>` (HTML5 §13.2.5.7: ASCII alpha -> end tag; otherwise `</>` or bogus comment to first `>`)
    if (next === '/') {
      const afterSlash = i + 2 < len ? html[i + 2] : '';
      if (afterSlash && isAsciiAlpha(afterSlash)) {
        i = skipEndTagToGt(html, i + 2);
      } else {
        const gt = html.indexOf('>', i + 2);
        i = gt === -1 ? len : gt + 1;
      }
      continue;
    }

    // Start tag `<[a-zA-Z]...>`
    if (next && isAsciiAlpha(next)) {
      const tag = parseStartTag(html, i);
      startTags.push(tag);
      i = tag.end;

      if (tag.tagName === 'script') {
        const { bodyEnd, nextIdx, closed } = findScriptClose(html, i);
        const body = html.slice(i, bodyEnd);
        scripts.push({ tag, body, closed });
        i = nextIdx;
        continue;
      }

      if (RCDATA_AND_RAWTEXT_TAGS.has(tag.tagName)) {
        const { nextIdx } = findRawTextClose(html, i, tag.tagName);
        i = nextIdx;
        continue;
      }

      if (tag.tagName === 'plaintext') {
        i = len;
        continue;
      }

      if (tag.tagName === 'noscript') {
        // Under scripting-enabled HTML5, `<noscript>` behaves as RAWTEXT so `<!--` inside
        // `<noscript>` cannot swallow a subsequent `<script>`, while fallback text inside
        // the bounded slice is extracted using scripting-disabled HTML parsing.
        const { bodyEnd, nextIdx, closed } = findRawTextClose(html, i, 'noscript');
        const innerHtml = html.slice(i, bodyEnd);
        noscripts.push({
          html: innerHtml,
          text: extractNoscriptFallbackText(innerHtml),
          closed,
        });
        i = nextIdx;
        continue;
      }

      continue;
    }

    // Plain literal `<` in text
    i += 1;
  }

  return { hasDoctypeHtml, startTags, scripts, noscripts };
}

function toRawScanInputAndText(html) {
  if (html instanceof Uint8Array || Buffer.isBuffer(html)) {
    return {
      rawInput: html,
      text: Buffer.from(html.buffer, html.byteOffset, html.byteLength).toString('utf8'),
    };
  }
  const text = String(html ?? '');
  return { rawInput: text, text };
}

/**
 * Inspect HTML for native semantic zero-WASM compliance without throwing.
 */
export function inspectNativeSemanticHtmlNoWasm(html, {
  allowEmbedSlot = false,
  requireLandmarks = true,
} = {}) {
  const violations = [];
  const { rawInput, text } = toRawScanInputAndText(html);

  // Zero unescaped ANSI ESC / C1 CSI bytes in HTML responses (preserve raw bytes before UTF-8 decode!)
  if (!scanEscBytes(rawInput).clean) {
    violations.push({ code: 'HTML_ANSI_ESC_LEAK', message: 'HTML contains raw ANSI ESC/CSI bytes' });
  }

  const parsed = tokenizeHtml(text);
  const tagNameSet = new Set(parsed.startTags.map((t) => t.tagName));

  const hasHtmlDoc = parsed.hasDoctypeHtml || tagNameSet.has('html');
  const hasBody = tagNameSet.has('body');
  if (!hasHtmlDoc || !hasBody) {
    violations.push({
      code: 'HTML_MISSING_DOCUMENT_STRUCTURE',
      message: 'Expected HTML5 document structure (<!doctype html>/<html> and <body>)',
    });
  }

  const landmarkTags = ['main', 'nav', 'header', 'section', 'article', 'aside', 'footer'];
  const landmarksFound = landmarkTags.filter((tag) => tagNameSet.has(tag));
  const interactiveTags = ['form', 'table', 'a', 'button', 'h1', 'h2', 'h3', 'ul', 'ol', 'dl'];
  const semanticElements = interactiveTags.filter((tag) => tagNameSet.has(tag));

  if (requireLandmarks && landmarksFound.length === 0) {
    violations.push({
      code: 'HTML_MISSING_SEMANTIC_LANDMARKS',
      message: 'Native semantic HTML must contain HTML5 landmark elements (<main>, <nav>, <section>, <article>, etc.)',
    });
  }
  if (semanticElements.length === 0) {
    violations.push({
      code: 'HTML_MISSING_SEMANTIC_ELEMENTS',
      message: 'Native semantic HTML must contain semantic content/interactive elements (<form>, <table>, <a>, <button>, headings, lists)',
    });
  }

  // Reject terminal emulator canvas (<canvas>, <canvas/>, <canvas/id=...>) / xterm / cell-grid-only terminal wrapper
  const hasCanvas = tagNameSet.has('canvas');
  const hasXtermOrTermEmu = parsed.startTags.some((t) =>
    t.attrList.some((a) => a.name === 'class' && /\b(xterm|terminal-emulator|id-world-screen)\b/i.test(a.value)),
  );
  if (hasCanvas) {
    violations.push({
      code: 'HTML_CANVAS_TERMINAL_FORBIDDEN',
      message: 'Native zero-WASM semantic HTML MUST NOT use <canvas> terminal rendering',
    });
  }
  if (hasXtermOrTermEmu) {
    violations.push({
      code: 'HTML_TERMINAL_EMULATOR_FORBIDDEN',
      message: 'Native zero-WASM semantic HTML MUST NOT use terminal-emulator compat wrappers (.xterm / .id-world-screen)',
    });
  }

  // Check scripts (including unclosed <script ...>, Annex B comments & HTML5 double-escaped states)
  // & entity-decoded inline event handlers / javascript: URLs for WebAssembly / .wasm references
  const inlineHandlers = [];
  const JS_URL_ATTR_NAMES = new Set(['href', 'src', 'action', 'formaction', 'data']);
  for (const t of parsed.startTags) {
    for (const a of t.attrList) {
      if (a.name.startsWith('on') && a.name.length > 2 && a.value) {
        inlineHandlers.push(a.value);
      } else if (JS_URL_ATTR_NAMES.has(a.name) && a.value) {
        // Per WHATWG URL parsing, leading/embedded ASCII tabs, newlines, and control chars are ignored in scheme check
        const normalizedSchemeCheck = a.value.replace(/[\x00-\x20]+/g, '');
        if (/^javascript:/i.test(normalizedSchemeCheck)) {
          inlineHandlers.push(a.value);
        }
      }
    }
  }

  const WASM_REF_TAG_NAMES = new Set(['link', 'embed', 'object', 'iframe', 'script', 'roc-wasm-app']);
  const WASM_REF_ATTR_NAMES = new Set(['src', 'href', 'data']);
  const scriptMatches = (s, re) => (
    re.test(s.tag.raw)
    || re.test(s.body)
    || s.tag.attrList.some((a) => re.test(a.value))
  );

  const hasWebAssemblyRef = parsed.scripts.some((s) => scriptMatches(s, /\bWebAssembly\b/))
    || inlineHandlers.some((code) => /\bWebAssembly\b/.test(code));
  const hasWasmFileRef = parsed.scripts.some((s) => scriptMatches(s, /\.wasm\b/i))
    || inlineHandlers.some((code) => /\.wasm\b/i.test(code))
    || parsed.startTags.some((t) => (
      WASM_REF_TAG_NAMES.has(t.tagName)
      && t.attrList.some((a) => WASM_REF_ATTR_NAMES.has(a.name) && /\.wasm\b/i.test(a.value))
    ));
  const hasRocWasmApp = tagNameSet.has('roc-wasm-app');

  if (!allowEmbedSlot) {
    if (hasWebAssemblyRef || hasWasmFileRef || hasRocWasmApp) {
      violations.push({
        code: 'HTML_WASM_FORBIDDEN',
        message: 'Zero-WASM native semantic HTML MUST NOT reference WebAssembly, .wasm bundles, or <roc-wasm-app>',
      });
    }
    for (const s of parsed.scripts) {
      if (scriptMatches(s, /wasm|WebAssembly|runtime\.mjs|embed\.mjs/i)) {
        violations.push({
          code: 'HTML_WASM_SCRIPT_FORBIDDEN',
          message: 'Zero-WASM native semantic HTML MUST NOT require a WASM loader <script>',
        });
        break;
      }
    }
  } else if (hasRocWasmApp) {
    const nonEmptyNoscript = parsed.noscripts.find((n) => n.closed && n.text.length > 0);
    if (!nonEmptyNoscript) {
      violations.push({
        code: 'HTML_EMBED_MISSING_NOSCRIPT_FALLBACK',
        message: '<roc-wasm-app> embed slot MUST include a non-empty <noscript> semantic fallback',
      });
    }
  }

  return {
    ok: violations.length === 0,
    violations,
    landmarksFound,
    semanticElements,
    hasForm: semanticElements.includes('form'),
    hasTable: semanticElements.includes('table'),
    hasLinks: semanticElements.includes('a'),
    hasCanvas,
    hasWebAssemblyRef,
    hasWasmFileRef,
    hasRocWasmApp,
  };
}

/**
 * Assert that an HTML page is genuine zero-WASM native semantic HTML5
 * (no <canvas> terminal emulator, no WASM loader script, no WebAssembly required).
 */
export function assertNativeSemanticHtmlNoWasm(html, opts = {}) {
  assertZeroEscBytes(html, 'native semantic HTML');
  const result = inspectNativeSemanticHtmlNoWasm(html, opts);
  if (!result.ok) {
    throw new E2EAssertionError(
      `Native zero-WASM semantic HTML check failed: ${result.violations.map((v) => `${v.code}: ${v.message}`).join('; ')}`,
      { code: result.violations[0]?.code ?? 'HTML_SEMANTIC_VIOLATION', details: result },
    );
  }
  return result;
}

export const assertZeroWasmSemanticHtml = assertNativeSemanticHtmlNoWasm;

/**
 * Verify a WASM-in-HTML embedded page contains `<roc-wasm-app>` targeting `appId`
 * AND a non-empty semantic `<noscript>` fallback.
 */
export function assertWasmInHtmlEmbed(html, appId) {
  const { rawInput, text } = toRawScanInputAndText(html);
  assertZeroEscBytes(rawInput, 'WASM-in-HTML embed');
  const parsed = tokenizeHtml(text);

  const rocTags = parsed.startTags.filter((t) => t.tagName === 'roc-wasm-app');
  if (rocTags.length === 0) {
    throw new E2EAssertionError(
      `Expected <roc-wasm-app> custom element for app "${appId}", found none`,
      { code: 'WASM_EMBED_TAG_MISSING', expected: appId },
    );
  }

  let matchedTag = null;
  if (appId) {
    const want = String(appId).trim().toLowerCase();
    const escapedId = want.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const srcWasmRe = new RegExp(`(?:^|/)${escapedId}(?:-(?:web|plaza))?\\.wasm(?:[?#].*)?$`, 'i');

    matchedTag = rocTags.find((tag) => {
      const attrs = tag.attrs;
      const idValues = ['app', 'data-app', 'app-id']
        .filter((k) => Object.hasOwn(attrs, k))
        .map((k) => attrs[k].trim().toLowerCase());
      if (idValues.length > 0) {
        return idValues.some((v) => v === want);
      }
      if (typeof attrs.src === 'string' && attrs.src.trim()) {
        return srcWasmRe.test(attrs.src.trim());
      }
      return false;
    });

    if (!matchedTag) {
      throw new E2EAssertionError(
        `Found <roc-wasm-app> tag(s) but none referenced app "${appId}"`,
        { code: 'WASM_EMBED_APP_MISMATCH', expected: appId, actual: rocTags.map((t) => t.raw.slice(0, 120)) },
      );
    }
  } else {
    matchedTag = rocTags[0];
  }

  const nonEmptyNoscript = parsed.noscripts.find((n) => n.closed && n.text.length > 0);
  if (!nonEmptyNoscript) {
    throw new E2EAssertionError(
      `<roc-wasm-app> embed for "${appId ?? '*'}" MUST provide a non-empty <noscript> fallback`,
      { code: 'WASM_EMBED_NOSCRIPT_MISSING', expected: '<noscript>...</noscript>' },
    );
  }

  return {
    ok: true,
    appId: appId ?? null,
    embedElement: matchedTag.raw,
    noscriptHtml: nonEmptyNoscript.html,
    noscriptText: nonEmptyNoscript.text,
  };
}

/**
 * Connect to a WebSocket endpoint using Node 22 native global WebSocket.
 */
export async function wsConnect(url, { timeoutMs = 10000 } = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const queue = [];
    const waiters = [];
    let closed = false;
    let settled = false;

    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      reject(new TimeoutError(`WebSocket connect (${url})`, timeoutMs));
      try { ws.close(); } catch { /* ignore */ }
    }, timeoutMs);

    ws.addEventListener('open', () => {
      if (settled) {
        try { ws.close(); } catch { /* ignore */ }
        return;
      }
      settled = true;
      clearTimeout(timer);
      resolve({
        ws,
        send(data) {
          ws.send(data);
        },
        sendJson(obj) {
          ws.send(JSON.stringify(obj));
        },
        recv(waitMs = timeoutMs) {
          if (queue.length > 0) return Promise.resolve(queue.shift());
          if (closed) return Promise.reject(new E2EAssertionError('WebSocket already closed'));
          return new Promise((res, rej) => {
            const t = setTimeout(() => {
              const idx = waiters.findIndex((w) => w.res === res);
              if (idx >= 0) waiters.splice(idx, 1);
              rej(new TimeoutError(`WebSocket recv (${url})`, waitMs));
            }, waitMs);
            waiters.push({ res, rej, t });
          });
        },
        async recvJson(waitMs = timeoutMs) {
          const msg = await this.recv(waitMs);
          return JSON.parse(String(msg));
        },
        async recvMatching(predicate, waitMs = timeoutMs) {
          const deadline = Date.now() + waitMs;
          while (true) {
            const rem = deadline - Date.now();
            if (rem <= 0) {
              throw new TimeoutError(`WebSocket recvMatching (${url})`, waitMs);
            }
            const msg = await this.recv(rem);
            let parsed = msg;
            if (typeof msg === 'string') {
              try { parsed = JSON.parse(msg); } catch { /* leave string */ }
            }
            if (predicate(parsed, msg)) return parsed;
          }
        },
        async close() {
          if (closed) return;
          closed = true;
          return new Promise((res) => {
            const ct = setTimeout(res, 1000);
            ws.addEventListener('close', () => { clearTimeout(ct); res(); }, { once: true });
            try { ws.close(); } catch { clearTimeout(ct); res(); }
          });
        },
      });
    }, { once: true });

    ws.addEventListener('error', (ev) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new E2EAssertionError(`WebSocket error on ${url}: ${ev.message || 'connection failed'}`));
    }, { once: true });

    ws.addEventListener('message', (ev) => {
      if (waiters.length > 0) {
        const w = waiters.shift();
        clearTimeout(w.t);
        w.res(ev.data);
      } else {
        queue.push(ev.data);
      }
    });

    ws.addEventListener('close', () => {
      closed = true;
      while (waiters.length > 0) {
        const w = waiters.shift();
        clearTimeout(w.t);
        w.rej(new E2EAssertionError('WebSocket closed before message arrived'));
      }
    });
  });
}

/**
 * Start an ephemeral loopback HTTP server for self-tests and fixtures.
 */
export async function startMockHttpServer(handler, { host = '127.0.0.1' } = {}) {
  const server = http.createServer((req, res) => {
    Promise.resolve(handler(req, res)).catch((err) => {
      if (!res.headersSent) {
        res.writeHead(500, { 'content-type': 'text/plain; charset=utf-8' });
      }
      res.end(`Internal Mock Server Error: ${err.message}`);
    });
  });

  const bindHost = typeof host === 'string' && host.trim()
    ? host.trim().replace(/^\[(.*)\]$/, '$1')
    : '127.0.0.1';

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, bindHost, resolve);
  });

  const addr = server.address();
  const port = typeof addr === 'object' && addr ? addr.port : 0;
  const urlHost = bindHost.includes(':') ? `[${bindHost}]` : bindHost;
  const url = `http://${urlHost}:${port}`;

  return {
    host: bindHost,
    port,
    url,
    server,
    async close() {
      return new Promise((resolve) => {
        server.closeAllConnections?.();
        server.close(() => resolve());
      });
    },
  };
}
