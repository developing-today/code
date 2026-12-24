var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// src/index.js
var BODY_TEXT_LIMIT = 64 * 1024;
var SNIPPET_LENGTH = 200;
var MAX_CODES = 10;
var MAX_LINKS = 50;
var DEFAULT_LIMIT = 25;
var MAX_LIMIT = 100;
var index_default = {
  // Cloudflare Email Routing entry point. A message must never be
  // rejected because indexing failed: log the failure and let the mail
  // stand. ingest() writes the raw bytes to R2 before it does anything
  // that can fail, so even a failed index leaves the message archived.
  async email(message, env, ctx) {
    try {
      const rawBytes = await new Response(message.raw).arrayBuffer();
      await ingest(
        {
          rawBytes,
          envelopeFrom: message.from,
          envelopeTo: message.to,
          source: "smtp"
        },
        env
      );
    } catch (error) {
      console.error("agent-inbox: failed to ingest message:", error);
    }
  },
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const path = url.pathname;
    if (path === "/") {
      if (request.method !== "GET") {
        return json({ error: "method not allowed" }, 405);
      }
      return json({ service: "agent-inbox", domain: env.MAIL_DOMAIN ?? null });
    }
    if (!path.startsWith("/api/")) {
      return json({ error: "not found" }, 404);
    }
    if (!env.ADMIN_TOKEN) {
      return json({ error: "worker is not configured" }, 500);
    }
    if (!await isAuthorized(request, env.ADMIN_TOKEN)) {
      return json({ error: "unauthorized" }, 401);
    }
    try {
      return await routeApi(request, env, url, path);
    } catch (error) {
      console.error("agent-inbox: api request failed:", error);
      return json({ error: "internal error", message: error.message }, 500);
    }
  }
};
async function routeApi(request, env, url, path) {
  if (path === "/api/messages") {
    if (request.method !== "GET") {
      return json({ error: "method not allowed" }, 405);
    }
    return listMessages(env, url.searchParams);
  }
  if (path === "/api/latest-code") {
    if (request.method !== "GET") {
      return json({ error: "method not allowed" }, 405);
    }
    return latestCode(env, url.searchParams);
  }
  if (path === "/api/test/inject") {
    if (request.method !== "POST") {
      return json({ error: "method not allowed" }, 405);
    }
    return injectTestMessage(request, env);
  }
  const match = /^\/api\/messages\/([^/]+)(\/raw)?$/.exec(path);
  if (match) {
    if (request.method !== "GET") {
      return json({ error: "method not allowed" }, 405);
    }
    const id = decodeURIComponent(match[1]);
    return match[2] ? rawMessage(env, id) : getMessage(env, id);
  }
  return json({ error: "not found" }, 404);
}
__name(routeApi, "routeApi");
async function ingest({ rawBytes, envelopeFrom, envelopeTo, source }, env) {
  const bytes = rawBytes instanceof Uint8Array ? rawBytes : new Uint8Array(rawBytes);
  const id = crypto.randomUUID();
  const receivedAt = (/* @__PURE__ */ new Date()).toISOString();
  const r2Key = `raw/${receivedAt.slice(0, 4)}/${receivedAt.slice(5, 7)}/${id}.eml`;
  await env.MAIL_BUCKET.put(r2Key, bytes, {
    httpMetadata: { contentType: "message/rfc822" }
  });
  const rawText = new TextDecoder("utf-8").decode(bytes);
  const { headers, body } = splitHead(rawText);
  const from = parseAddress(getHeader(headers, "from") ?? "");
  const parsed = {
    from,
    to: getHeader(headers, "to") ?? "",
    subject: decodeEncodedWords(getHeader(headers, "subject") ?? ""),
    date: getHeader(headers, "date") ?? "",
    messageId: (getHeader(headers, "message-id") ?? "").trim()
  };
  const { plainText, htmlText, htmlRaw } = extractBody(headers, body);
  const bodyText = plainText.slice(0, BODY_TEXT_LIMIT);
  const snippet = bodyText.replace(/\s+/g, " ").trim().slice(0, SNIPPET_LENGTH);
  const codes = extractCodes(`${parsed.subject}
${bodyText}`);
  const links = extractLinks(bodyText, htmlRaw);
  const sql = "INSERT INTO mail_messages (id, received_at, recipient, sender, sender_name, subject, message_id_hdr, r2_key, codes_json, links_json, snippet, body_text, size_bytes, source) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
  const args = [
    textArg(id),
    textArg(receivedAt),
    // The envelope recipient is authoritative: it is the address the
    // message was actually routed to, regardless of the To header.
    envelopeTo ? textArg(envelopeTo) : nullArg(),
    from.address ? textArg(from.address) : nullArg(),
    from.name ? textArg(from.name) : nullArg(),
    parsed.subject ? textArg(parsed.subject) : nullArg(),
    parsed.messageId ? textArg(parsed.messageId) : nullArg(),
    textArg(r2Key),
    textArg(JSON.stringify(codes)),
    textArg(JSON.stringify(links)),
    snippet ? textArg(snippet) : nullArg(),
    bodyText ? textArg(bodyText) : nullArg(),
    intArg(bytes.byteLength),
    textArg(source ?? "smtp")
  ];
  await tursoExecute(env, sql, args);
  return { id, codes, links };
}
__name(ingest, "ingest");
async function listMessages(env, params) {
  const conditions = [];
  const args = [];
  const recipient = params.get("recipient");
  if (recipient) {
    conditions.push("recipient = ?");
    args.push(textArg(recipient));
  }
  const sender = params.get("sender");
  if (sender) {
    conditions.push("sender = ?");
    args.push(textArg(sender));
  }
  const subject = params.get("subject");
  if (subject) {
    conditions.push("LOWER(subject) LIKE ?");
    args.push(textArg(`%${subject.toLowerCase()}%`));
  }
  const since = params.get("since");
  if (since) {
    conditions.push("received_at >= ?");
    args.push(textArg(since));
  }
  let limit = Number.parseInt(params.get("limit") ?? "", 10);
  if (!Number.isFinite(limit) || limit < 1) {
    limit = DEFAULT_LIMIT;
  }
  limit = Math.min(limit, MAX_LIMIT);
  const where = conditions.length ? ` WHERE ${conditions.join(" AND ")}` : "";
  const sql = `SELECT id, received_at, recipient, sender, subject, codes_json, snippet, source FROM mail_messages${where} ORDER BY received_at DESC LIMIT ${limit}`;
  const rows = await tursoQuery(env, sql, args);
  return json({
    messages: rows.map((row) => ({
      id: cell(row, 0),
      received_at: cell(row, 1),
      recipient: cell(row, 2),
      sender: cell(row, 3),
      subject: cell(row, 4),
      codes: parseJsonArray(cell(row, 5)),
      snippet: cell(row, 6),
      source: cell(row, 7)
    }))
  });
}
__name(listMessages, "listMessages");
async function getMessage(env, id) {
  const rows = await tursoQuery(env, MESSAGE_SELECT + " WHERE id = ?", [textArg(id)]);
  if (!rows.length) {
    return json({ error: "not found" }, 404);
  }
  return json(rowToMessage(rows[0]));
}
__name(getMessage, "getMessage");
async function rawMessage(env, id) {
  const rows = await tursoQuery(env, "SELECT r2_key FROM mail_messages WHERE id = ?", [
    textArg(id)
  ]);
  if (!rows.length) {
    return json({ error: "not found" }, 404);
  }
  const object = await env.MAIL_BUCKET.get(cell(rows[0], 0));
  if (!object) {
    return json({ error: "not found" }, 404);
  }
  return new Response(object.body, {
    headers: {
      "content-type": "message/rfc822",
      "content-disposition": `attachment; filename="${id}.eml"`
    }
  });
}
__name(rawMessage, "rawMessage");
async function latestCode(env, params) {
  const recipient = params.get("recipient");
  if (!recipient) {
    return json({ error: "recipient is required" }, 400);
  }
  const rows = await tursoQuery(
    env,
    "SELECT id, received_at, sender, subject, codes_json FROM mail_messages WHERE recipient = ? AND codes_json != '[]' ORDER BY received_at DESC LIMIT 1",
    [textArg(recipient)]
  );
  if (!rows.length) {
    return json({ error: "no code found" }, 404);
  }
  const codes = parseJsonArray(cell(rows[0], 4));
  if (!codes.length) {
    return json({ error: "no code found" }, 404);
  }
  return json({
    code: codes[0],
    codes,
    message_id: cell(rows[0], 0),
    received_at: cell(rows[0], 1),
    sender: cell(rows[0], 2),
    subject: cell(rows[0], 3)
  });
}
__name(latestCode, "latestCode");
var MESSAGE_SELECT = "SELECT id, received_at, recipient, sender, sender_name, subject, message_id_hdr, r2_key, codes_json, links_json, snippet, body_text, size_bytes, source FROM mail_messages";
function rowToMessage(row) {
  return {
    id: cell(row, 0),
    received_at: cell(row, 1),
    recipient: cell(row, 2),
    sender: cell(row, 3),
    sender_name: cell(row, 4),
    subject: cell(row, 5),
    message_id_hdr: cell(row, 6),
    r2_key: cell(row, 7),
    codes: parseJsonArray(cell(row, 8)),
    links: parseJsonArray(cell(row, 9)),
    snippet: cell(row, 10),
    body_text: cell(row, 11),
    size_bytes: cell(row, 12),
    source: cell(row, 13)
  };
}
__name(rowToMessage, "rowToMessage");
async function injectTestMessage(request, env) {
  let body;
  try {
    body = await request.json();
  } catch {
    return json({ error: "body is not JSON" }, 400);
  }
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    return json({ error: "body must be a JSON object" }, 400);
  }
  for (const field of ["from", "to", "subject", "text"]) {
    if (typeof body[field] !== "string") {
      return json({ error: `${field} must be a string` }, 400);
    }
  }
  const messageId = `<${crypto.randomUUID()}@${env.MAIL_DOMAIN ?? "agent-inbox"}>`;
  const raw = [
    `From: ${headerSafe(body.from)}`,
    `To: ${headerSafe(body.to)}`,
    `Subject: ${headerSafe(body.subject)}`,
    `Date: ${(/* @__PURE__ */ new Date()).toUTCString()}`,
    `Message-ID: ${messageId}`,
    "Content-Type: text/plain; charset=utf-8",
    "",
    body.text,
    ""
  ].join("\r\n");
  const result = await ingest(
    {
      rawBytes: new TextEncoder().encode(raw),
      envelopeFrom: body.from,
      envelopeTo: body.to,
      source: "test"
    },
    env
  );
  return json(result);
}
__name(injectTestMessage, "injectTestMessage");
function headerSafe(value) {
  return value.replace(/[\r\n]+/g, " ").trim();
}
__name(headerSafe, "headerSafe");
function textArg(value) {
  return { type: "text", value: String(value) };
}
__name(textArg, "textArg");
function intArg(value) {
  return { type: "integer", value: String(value) };
}
__name(intArg, "intArg");
function nullArg() {
  return { type: "null" };
}
__name(nullArg, "nullArg");
async function tursoPipeline(env, sql, args) {
  if (!env.TURSO_URL || !env.TURSO_TOKEN) {
    throw new Error("turso is not configured");
  }
  const response = await fetch(`${env.TURSO_URL.replace(/\/+$/, "")}/v2/pipeline`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${env.TURSO_TOKEN}`,
      "content-type": "application/json"
    },
    body: JSON.stringify({
      requests: [
        { type: "execute", stmt: { sql, args } },
        { type: "close" }
      ]
    })
  });
  if (!response.ok) {
    throw new Error(`turso request failed: ${response.status} ${await response.text()}`);
  }
  const data = await response.json();
  if (data && data.success === false) {
    throw new Error(`turso request failed: ${JSON.stringify(data)}`);
  }
  const results = Array.isArray(data?.results) ? data.results : [];
  for (const result of results) {
    if (result && (result.type === "error" || result.success === false)) {
      throw new Error(`turso statement failed: ${JSON.stringify(result)}`);
    }
  }
  return results;
}
__name(tursoPipeline, "tursoPipeline");
async function tursoExecute(env, sql, args) {
  await tursoPipeline(env, sql, args);
}
__name(tursoExecute, "tursoExecute");
async function tursoQuery(env, sql, args) {
  const results = await tursoPipeline(env, sql, args);
  const execute = results[0];
  return execute?.response?.result?.rows ?? [];
}
__name(tursoQuery, "tursoQuery");
function cell(row, index) {
  const value = row?.[index];
  if (!value || value.type === "null" || value.value == null) {
    return null;
  }
  if (value.type === "integer") {
    return Number(value.value);
  }
  return value.value;
}
__name(cell, "cell");
function parseJsonArray(value) {
  if (typeof value !== "string" || !value) {
    return [];
  }
  try {
    const parsed = JSON.parse(value);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}
__name(parseJsonArray, "parseJsonArray");
async function isAuthorized(request, adminToken) {
  const match = /^Bearer (.+)$/.exec(request.headers.get("authorization") ?? "");
  if (!match) {
    return false;
  }
  const presented = await sha256Hex(match[1]);
  const expected = await sha256Hex(adminToken);
  return sameText(presented, expected);
}
__name(isAuthorized, "isAuthorized");
function sameText(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  }
  return diff === 0;
}
__name(sameText, "sameText");
async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}
__name(sha256Hex, "sha256Hex");
function json(value, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json" }
  });
}
__name(json, "json");
function splitHead(text) {
  const match = /\r\n\r\n|\n\n|\r\r/.exec(text);
  const headText = match ? text.slice(0, match.index) : text;
  const body = match ? text.slice(match.index + match[0].length) : "";
  const headers = /* @__PURE__ */ new Map();
  let current = null;
  for (const line of headText.split(/\r\n|\n|\r/)) {
    if (/^[ \t]/.test(line) && current) {
      const values = headers.get(current);
      values[values.length - 1] += " " + line.trim();
      continue;
    }
    const colon = line.indexOf(":");
    if (colon <= 0) {
      current = null;
      continue;
    }
    current = line.slice(0, colon).trim().toLowerCase();
    if (!headers.has(current)) {
      headers.set(current, []);
    }
    headers.get(current).push(line.slice(colon + 1).trim());
  }
  return { headers, body };
}
__name(splitHead, "splitHead");
function getHeader(headers, name) {
  const values = headers.get(name.toLowerCase());
  return values && values.length ? values[0] : void 0;
}
__name(getHeader, "getHeader");
function parseAddress(value) {
  const text = (value ?? "").trim();
  const angled = /<([^<>]+)>/.exec(text);
  if (angled) {
    const name = text.slice(0, angled.index).trim().replace(/^"|"$/g, "");
    return { address: angled[1].trim(), name: decodeEncodedWords(name) };
  }
  return { address: text, name: "" };
}
__name(parseAddress, "parseAddress");
function decodeEncodedWords(value) {
  if (!value || !value.includes("=?")) {
    return value ?? "";
  }
  const joined = value.replace(/(\?=)[ \t]+(=\?)/g, "$1$2");
  return joined.replace(
    /=\?([^?]+)\?([bBqQ])\?([^?]*)\?=/g,
    (whole, charset, encoding, encoded) => {
      try {
        if (encoding.toUpperCase() === "B") {
          return decodeBytes(base64ToBytes(encoded), charset);
        }
        const bytes = [];
        const text = encoded.replace(/_/g, " ");
        for (let i = 0; i < text.length; i++) {
          if (text[i] === "=" && /^[0-9A-Fa-f]{2}$/.test(text.slice(i + 1, i + 3))) {
            bytes.push(Number.parseInt(text.slice(i + 1, i + 3), 16));
            i += 2;
          } else {
            bytes.push(text.charCodeAt(i) & 255);
          }
        }
        return decodeBytes(new Uint8Array(bytes), charset);
      } catch {
        return whole;
      }
    }
  );
}
__name(decodeEncodedWords, "decodeEncodedWords");
function extractBody(headers, body) {
  const parts = { plain: [], htmlText: [], htmlRaw: [] };
  walkPart(headers, body, parts);
  const plainText = parts.plain.join("\n").trim();
  const htmlText = parts.htmlText.join("\n").trim();
  return {
    plainText: plainText || htmlText,
    htmlText,
    htmlRaw: parts.htmlRaw.join("\n")
  };
}
__name(extractBody, "extractBody");
function walkPart(headers, body, parts) {
  const { type, params } = parseContentType(getHeader(headers, "content-type"));
  const encoding = (getHeader(headers, "content-transfer-encoding") ?? "").trim().toLowerCase();
  const disposition = (getHeader(headers, "content-disposition") ?? "").toLowerCase();
  if (type.startsWith("multipart/")) {
    const boundary = params.boundary;
    if (!boundary) {
      return;
    }
    for (const segment of splitMultipart(body, boundary)) {
      const part = splitHead(segment);
      walkPart(part.headers, part.body, parts);
    }
    return;
  }
  if (disposition.startsWith("attachment")) {
    return;
  }
  if (type === "text/html") {
    const html = decodeTransfer(body, encoding, params.charset);
    parts.htmlRaw.push(html);
    parts.htmlText.push(htmlToText(html));
    return;
  }
  if (type === "text/plain" || !getHeader(headers, "content-type")) {
    parts.plain.push(decodeTransfer(body, encoding, params.charset));
  }
}
__name(walkPart, "walkPart");
function splitMultipart(body, boundary) {
  const delimiter = `--${boundary}`;
  const segments = [];
  let current = null;
  for (const line of body.split(/\r\n|\n|\r/)) {
    const trimmed = line.replace(/[ \t]+$/, "");
    if (trimmed === delimiter || trimmed === `${delimiter}--`) {
      if (current !== null) {
        segments.push(current.join("\n"));
      }
      current = trimmed.endsWith("--") ? null : [];
      if (current === null) {
        break;
      }
      continue;
    }
    if (current !== null) {
      current.push(line);
    }
  }
  if (current !== null && current.length) {
    segments.push(current.join("\n"));
  }
  return segments;
}
__name(splitMultipart, "splitMultipart");
function parseContentType(value) {
  if (!value) {
    return { type: "text/plain", params: {} };
  }
  const pieces = value.split(";");
  const type = pieces[0].trim().toLowerCase() || "text/plain";
  const params = {};
  for (const piece of pieces.slice(1)) {
    const eq = piece.indexOf("=");
    if (eq <= 0) {
      continue;
    }
    const name = piece.slice(0, eq).trim().toLowerCase();
    let paramValue = piece.slice(eq + 1).trim();
    if (paramValue.startsWith('"') && paramValue.endsWith('"') && paramValue.length >= 2) {
      paramValue = paramValue.slice(1, -1);
    }
    params[name] = paramValue;
  }
  return { type, params };
}
__name(parseContentType, "parseContentType");
function decodeTransfer(body, encoding, charset) {
  if (encoding === "base64") {
    return decodeBytes(base64ToBytes(body.replace(/\s+/g, "")), charset);
  }
  if (encoding === "quoted-printable") {
    return decodeBytes(quotedPrintableToBytes(body), charset);
  }
  return body;
}
__name(decodeTransfer, "decodeTransfer");
function base64ToBytes(base64) {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}
__name(base64ToBytes, "base64ToBytes");
function quotedPrintableToBytes(text) {
  const bytes = [];
  const pushText = /* @__PURE__ */ __name((chunk) => {
    for (const byte of new TextEncoder().encode(chunk)) {
      bytes.push(byte);
    }
  }, "pushText");
  let i = 0;
  let literal = "";
  const flush = /* @__PURE__ */ __name(() => {
    if (literal) {
      pushText(literal);
      literal = "";
    }
  }, "flush");
  while (i < text.length) {
    if (text[i] === "=") {
      const next = text.slice(i + 1, i + 3);
      if (/^[0-9A-Fa-f]{2}$/.test(next)) {
        flush();
        bytes.push(Number.parseInt(next, 16));
        i += 3;
        continue;
      }
      if (/^\r\n/.test(text.slice(i + 1)) || text[i + 1] === "\n" || text[i + 1] === "\r") {
        i += text[i + 1] === "\r" && text[i + 2] === "\n" ? 3 : 2;
        continue;
      }
    }
    literal += text[i];
    i += 1;
  }
  flush();
  return new Uint8Array(bytes);
}
__name(quotedPrintableToBytes, "quotedPrintableToBytes");
function decodeBytes(bytes, charset) {
  const label = normalizeCharset(charset);
  try {
    return new TextDecoder(label).decode(bytes);
  } catch {
    return new TextDecoder("utf-8").decode(bytes);
  }
}
__name(decodeBytes, "decodeBytes");
function normalizeCharset(charset) {
  const label = (charset ?? "utf-8").trim().toLowerCase();
  if (label === "utf8") {
    return "utf-8";
  }
  if (label === "iso-8859-1" || label === "latin1" || label === "us-ascii" || label === "ascii") {
    return label === "us-ascii" || label === "ascii" ? "utf-8" : "iso-8859-1";
  }
  return label || "utf-8";
}
__name(normalizeCharset, "normalizeCharset");
function htmlToText(html) {
  return html.replace(/<(script|style)[\s\S]*?<\/\1>/gi, " ").replace(/<br\s*\/?>/gi, "\n").replace(/<\/(p|div|tr|li|h[1-6]|table)>/gi, "\n").replace(/<[^>]+>/g, " ").replace(/&nbsp;/gi, " ").replace(/&amp;/gi, "&").replace(/&lt;/gi, "<").replace(/&gt;/gi, ">").replace(/&quot;/gi, '"').replace(/&#39;|&apos;/gi, "'").replace(/&#(\d+);/g, (whole, code) => String.fromCodePoint(Number(code))).replace(
    /&#x([0-9a-f]+);/gi,
    (whole, code) => String.fromCodePoint(Number.parseInt(code, 16))
  ).replace(/[ \t]+/g, " ").replace(/\n{3,}/g, "\n\n").trim();
}
__name(htmlToText, "htmlToText");
var CODE_KEYWORDS = /(security code|one-time|one time|verification|passcode|verify|code|otp|pin)/gi;
var ANCHORED_TOKEN = /\b(?:\d{4,8}|(?=[A-Za-z0-9]{4,10}\b)(?=[A-Za-z0-9]*\d)(?=[A-Za-z0-9]*[A-Za-z])[A-Za-z0-9]{4,10})\b/;
var STANDALONE_SIX_DIGITS = /\b\d{6}\b/g;
var CODE_WINDOW_CHARS = 40;
function extractCodes(text) {
  const codes = [];
  const add = /* @__PURE__ */ __name((code) => {
    if (code && !codes.includes(code) && codes.length < MAX_CODES) {
      codes.push(code);
    }
  }, "add");
  for (const match of text.matchAll(CODE_KEYWORDS)) {
    const window = text.slice(
      match.index + match[0].length,
      match.index + match[0].length + CODE_WINDOW_CHARS
    );
    const token = ANCHORED_TOKEN.exec(window);
    if (token) {
      add(token[0]);
    }
    if (codes.length >= MAX_CODES) {
      return codes;
    }
  }
  for (const match of text.matchAll(STANDALONE_SIX_DIGITS)) {
    add(match[0]);
    if (codes.length >= MAX_CODES) {
      break;
    }
  }
  return codes;
}
__name(extractCodes, "extractCodes");
function extractLinks(text, htmlRaw) {
  const links = [];
  const add = /* @__PURE__ */ __name((rawUrl) => {
    const url = (rawUrl ?? "").trim().replace(/[.,;:!?]+$/, "");
    if (url && !links.includes(url) && links.length < MAX_LINKS) {
      links.push(url);
    }
  }, "add");
  if (htmlRaw) {
    for (const match of htmlRaw.matchAll(/href\s*=\s*["'](https?:\/\/[^"']+)["']/gi)) {
      add(match[1]);
    }
    for (const match of htmlRaw.matchAll(/https?:\/\/[^\s<>"']+/g)) {
      add(match[0]);
    }
  }
  for (const match of (text ?? "").matchAll(/https?:\/\/[^\s<>"'\)\]]+/g)) {
    add(match[0]);
  }
  return links;
}
__name(extractLinks, "extractLinks");
export {
  index_default as default,
  ingest
};
//# sourceMappingURL=index.js.map
