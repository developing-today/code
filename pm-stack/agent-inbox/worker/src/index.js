// agent-inbox — receive agent email, archive it, index it, serve it back.
//
// Inbound mail (Cloudflare Email Routing) lands in `email()`. Every
// message is stored verbatim as a .eml file in R2, parsed with a small
// hand-rolled MIME walker (zero dependencies), scanned for one-time
// codes and links, and indexed with one row in a Turso (libSQL)
// database over its HTTP API.
//
// `fetch()` serves a small bearer-token read API over that index. The
// `POST /api/test/inject` endpoint builds a synthetic message and runs
// it through the same `ingest()` as real SMTP mail, so tests exercise
// the production code path end to end.
//
// Style note: JSON responses and the sha256 / timing-safe bearer auth
// helpers follow the id-mail worker this service was modelled on. One
// deliberate difference: ADMIN_TOKEN in env is the token itself, not a
// pre-computed hash of it — it is hashed on the fly, only so the
// comparison runs over fixed-length digests.

const BODY_TEXT_LIMIT = 64 * 1024; // cap stored body_text at 64 KB
const SNIPPET_LENGTH = 200;
const MAX_CODES = 10;
const MAX_LINKS = 50;
const DEFAULT_LIMIT = 25;
const MAX_LIMIT = 100;

export default {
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
          source: "smtp",
        },
        env,
      );
    } catch (error) {
      console.error("agent-inbox: failed to ingest message:", error);
    }
  },

  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const path = url.pathname;

    // Health/info route, no auth.
    if (path === "/") {
      if (request.method !== "GET") {
        return json({ error: "method not allowed" }, 405);
      }
      return json({ service: "agent-inbox", domain: env.MAIL_DOMAIN ?? null });
    }

    if (!path.startsWith("/api/")) {
      return json({ error: "not found" }, 404);
    }

    // Everything under /api/ requires the admin bearer token.
    if (!env.ADMIN_TOKEN) {
      return json({ error: "worker is not configured" }, 500);
    }
    if (!(await isAuthorized(request, env.ADMIN_TOKEN))) {
      return json({ error: "unauthorized" }, 401);
    }

    try {
      return await routeApi(request, env, url, path);
    } catch (error) {
      console.error("agent-inbox: api request failed:", error);
      return json({ error: "internal error", message: error.message }, 500);
    }
  },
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

  // /api/messages/:id and /api/messages/:id/raw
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

// ---------------------------------------------------------------------
// Ingest: archive + parse + index. Shared by email() and test inject.
// ---------------------------------------------------------------------

export async function ingest({ rawBytes, envelopeFrom, envelopeTo, source }, env) {
  const bytes = rawBytes instanceof Uint8Array ? rawBytes : new Uint8Array(rawBytes);
  const id = crypto.randomUUID();
  const receivedAt = new Date().toISOString();

  // Archive the raw message first, before any parsing or indexing that
  // could fail. Key layout groups by arrival month: raw/2026/10/<id>.eml
  const r2Key = `raw/${receivedAt.slice(0, 4)}/${receivedAt.slice(5, 7)}/${id}.eml`;
  await env.MAIL_BUCKET.put(r2Key, bytes, {
    httpMetadata: { contentType: "message/rfc822" },
  });

  // Parse. Headers and body work on a text view of the bytes; encoded
  // MIME parts are decoded back through their charset by the walker.
  const rawText = new TextDecoder("utf-8").decode(bytes);
  const { headers, body } = splitHead(rawText);
  const from = parseAddress(getHeader(headers, "from") ?? "");
  const parsed = {
    from,
    to: getHeader(headers, "to") ?? "",
    subject: decodeEncodedWords(getHeader(headers, "subject") ?? ""),
    date: getHeader(headers, "date") ?? "",
    messageId: (getHeader(headers, "message-id") ?? "").trim(),
  };

  const { plainText, htmlText, htmlRaw } = extractBody(headers, body);
  const bodyText = plainText.slice(0, BODY_TEXT_LIMIT);
  const snippet = bodyText.replace(/\s+/g, " ").trim().slice(0, SNIPPET_LENGTH);
  const codes = extractCodes(`${parsed.subject}\n${bodyText}`);
  // Links come from the extracted text plus any hrefs in the raw HTML.
  const links = extractLinks(bodyText, htmlRaw);

  const sql =
    "INSERT INTO mail_messages " +
    "(id, received_at, recipient, sender, sender_name, subject, message_id_hdr, " +
    "r2_key, codes_json, links_json, snippet, body_text, size_bytes, source) " +
    "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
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
    textArg(source ?? "smtp"),
  ];
  await tursoExecute(env, sql, args);

  return { id, codes, links };
}

// ---------------------------------------------------------------------
// Read API handlers
// ---------------------------------------------------------------------

async function listMessages(env, params) {
  // All user input reaches SQL as bound args. The only interpolation is
  // LIMIT, and only after it has been parsed and clamped to an integer.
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
    // received_at is ISO 8601 UTC, so a lexicographic comparison is a
    // chronological one. An ISO date ("2026-10-23") means start of day.
    conditions.push("received_at >= ?");
    args.push(textArg(since));
  }

  let limit = Number.parseInt(params.get("limit") ?? "", 10);
  if (!Number.isFinite(limit) || limit < 1) {
    limit = DEFAULT_LIMIT;
  }
  limit = Math.min(limit, MAX_LIMIT);

  const where = conditions.length ? ` WHERE ${conditions.join(" AND ")}` : "";
  const sql =
    "SELECT id, received_at, recipient, sender, subject, codes_json, snippet, source " +
    `FROM mail_messages${where} ORDER BY received_at DESC LIMIT ${limit}`;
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
      source: cell(row, 7),
    })),
  });
}

async function getMessage(env, id) {
  const rows = await tursoQuery(env, MESSAGE_SELECT + " WHERE id = ?", [textArg(id)]);
  if (!rows.length) {
    return json({ error: "not found" }, 404);
  }
  return json(rowToMessage(rows[0]));
}

async function rawMessage(env, id) {
  const rows = await tursoQuery(env, "SELECT r2_key FROM mail_messages WHERE id = ?", [
    textArg(id),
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
      "content-disposition": `attachment; filename="${id}.eml"`,
    },
  });
}

async function latestCode(env, params) {
  const recipient = params.get("recipient");
  if (!recipient) {
    return json({ error: "recipient is required" }, 400);
  }
  const rows = await tursoQuery(
    env,
    "SELECT id, received_at, sender, subject, codes_json FROM mail_messages " +
      "WHERE recipient = ? AND codes_json != '[]' " +
      "ORDER BY received_at DESC LIMIT 1",
    [textArg(recipient)],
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
    subject: cell(rows[0], 3),
  });
}

// Full-row column order shared by getMessage / rowToMessage.
const MESSAGE_SELECT =
  "SELECT id, received_at, recipient, sender, sender_name, subject, message_id_hdr, " +
  "r2_key, codes_json, links_json, snippet, body_text, size_bytes, source FROM mail_messages";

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
    source: cell(row, 13),
  };
}

// Build a minimal RFC 822 message from JSON fields and run it through
// the real ingest path, so a test exercises parsing, extraction, R2 and
// the index exactly as SMTP mail does.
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
    `Date: ${new Date().toUTCString()}`,
    `Message-ID: ${messageId}`,
    "Content-Type: text/plain; charset=utf-8",
    "",
    body.text,
    "",
  ].join("\r\n");

  const result = await ingest(
    {
      rawBytes: new TextEncoder().encode(raw),
      envelopeFrom: body.from,
      envelopeTo: body.to,
      source: "test",
    },
    env,
  );
  return json(result);
}

// Header values built from user input must not be able to break out
// into extra headers.
function headerSafe(value) {
  return value.replace(/[\r\n]+/g, " ").trim();
}

// ---------------------------------------------------------------------
// Turso (libSQL) HTTP client — POST /v2/pipeline, execute + close.
// ---------------------------------------------------------------------

function textArg(value) {
  return { type: "text", value: String(value) };
}

function intArg(value) {
  return { type: "integer", value: String(value) };
}

function nullArg() {
  return { type: "null" };
}

async function tursoPipeline(env, sql, args) {
  if (!env.TURSO_URL || !env.TURSO_TOKEN) {
    throw new Error("turso is not configured");
  }
  const response = await fetch(`${env.TURSO_URL.replace(/\/+$/, "")}/v2/pipeline`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${env.TURSO_TOKEN}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({
      requests: [
        { type: "execute", stmt: { sql, args } },
        { type: "close" },
      ],
    }),
  });
  if (!response.ok) {
    throw new Error(`turso request failed: ${response.status} ${await response.text()}`);
  }
  const data = await response.json();
  if (data && data.success === false) {
    throw new Error(`turso request failed: ${JSON.stringify(data)}`);
  }
  // Each pipeline result must be a success; an error result carries the
  // SQL error and is fatal here so callers can log it.
  const results = Array.isArray(data?.results) ? data.results : [];
  for (const result of results) {
    if (result && (result.type === "error" || result.success === false)) {
      throw new Error(`turso statement failed: ${JSON.stringify(result)}`);
    }
  }
  return results;
}

// Run a statement where only completion matters (INSERT).
async function tursoExecute(env, sql, args) {
  await tursoPipeline(env, sql, args);
}

// Run a SELECT and return its rows; each row is an array of
// {type, value} cells. Tolerates the pipeline envelope shape:
// results[0].response.result.rows.
async function tursoQuery(env, sql, args) {
  const results = await tursoPipeline(env, sql, args);
  const execute = results[0];
  return execute?.response?.result?.rows ?? [];
}

// A row cell -> JS value. Integers arrive as strings in the HTTP API.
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

// ---------------------------------------------------------------------
// Auth + response helpers (id-mail style)
// ---------------------------------------------------------------------

// The presented token must equal the raw ADMIN_TOKEN env value. Both
// sides are hashed first (as in id-mail's authenticate) so sameText
// compares fixed-length digests and token length is not leaked.
async function isAuthorized(request, adminToken) {
  const match = /^Bearer (.+)$/.exec(request.headers.get("authorization") ?? "");
  if (!match) {
    return false;
  }
  const presented = await sha256Hex(match[1]);
  const expected = await sha256Hex(adminToken);
  return sameText(presented, expected);
}

// Timing-safe string comparison: walks the full length and accumulates
// differences instead of bailing on the first mismatch.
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

async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function json(value, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json" },
  });
}

// ---------------------------------------------------------------------
// Header parsing (RFC 5322 + RFC 2047 encoded-words)
// ---------------------------------------------------------------------

// Split a message (or a MIME part) into its header block and body at the
// first blank line, and parse the headers into a lowercase-name -> values
// map with folded continuation lines unfolded.
function splitHead(text) {
  const match = /\r\n\r\n|\n\n|\r\r/.exec(text);
  const headText = match ? text.slice(0, match.index) : text;
  const body = match ? text.slice(match.index + match[0].length) : "";

  const headers = new Map();
  let current = null;
  for (const line of headText.split(/\r\n|\n|\r/)) {
    if (/^[ \t]/.test(line) && current) {
      // Folded header: continuation of the previous line.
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

function getHeader(headers, name) {
  const values = headers.get(name.toLowerCase());
  return values && values.length ? values[0] : undefined;
}

// "Display Name <addr@example.com>", bare "addr@example.com", or
// "<addr@example.com>" -> { address, name }. The display name is
// RFC 2047 decoded and unquoted.
function parseAddress(value) {
  const text = (value ?? "").trim();
  const angled = /<([^<>]+)>/.exec(text);
  if (angled) {
    const name = text
      .slice(0, angled.index)
      .trim()
      .replace(/^"|"$/g, "");
    return { address: angled[1].trim(), name: decodeEncodedWords(name) };
  }
  return { address: text, name: "" };
}

// Decode RFC 2047 encoded-words: =?charset?B?...?= (base64) and
// =?charset?Q?...?= (Q-encoding, a quoted-printable variant). Whitespace
// between two adjacent encoded-words is not significant and is dropped.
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
        // Q-encoding: "_" is a space, "=XX" is a hex byte.
        const bytes = [];
        const text = encoded.replace(/_/g, " ");
        for (let i = 0; i < text.length; i++) {
          if (text[i] === "=" && /^[0-9A-Fa-f]{2}$/.test(text.slice(i + 1, i + 3))) {
            bytes.push(Number.parseInt(text.slice(i + 1, i + 3), 16));
            i += 2;
          } else {
            bytes.push(text.charCodeAt(i) & 0xff);
          }
        }
        return decodeBytes(new Uint8Array(bytes), charset);
      } catch {
        return whole;
      }
    },
  );
}

// ---------------------------------------------------------------------
// MIME body extraction
// ---------------------------------------------------------------------

// Walk a message body and collect its text parts. Returns the preferred
// plain text (text/plain parts; HTML stripped to text if there are
// none), the stripped HTML text (fallback), and the raw HTML (kept for
// href extraction). Multipart containers — including nested
// multipart/alternative — are recursed into.
function extractBody(headers, body) {
  const parts = { plain: [], htmlText: [], htmlRaw: [] };
  walkPart(headers, body, parts);
  const plainText = parts.plain.join("\n").trim();
  const htmlText = parts.htmlText.join("\n").trim();
  return {
    plainText: plainText || htmlText,
    htmlText,
    htmlRaw: parts.htmlRaw.join("\n"),
  };
}

function walkPart(headers, body, parts) {
  const { type, params } = parseContentType(getHeader(headers, "content-type"));
  const encoding = (getHeader(headers, "content-transfer-encoding") ?? "")
    .trim()
    .toLowerCase();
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

  // Attachments are not body text.
  if (disposition.startsWith("attachment")) {
    return;
  }

  if (type === "text/html") {
    const html = decodeTransfer(body, encoding, params.charset);
    parts.htmlRaw.push(html);
    parts.htmlText.push(htmlToText(html));
    return;
  }

  // Default (including a missing Content-Type) is text/plain.
  if (type === "text/plain" || !getHeader(headers, "content-type")) {
    parts.plain.push(decodeTransfer(body, encoding, params.charset));
  }
  // Other leaf types (text/calendar, application/*, ...) are ignored.
}

// Split a multipart body on its boundary delimiter. The delimiter line
// is "--" + boundary; the closing delimiter adds a trailing "--".
// Preamble and epilogue are discarded.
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
        break; // closing delimiter: the rest is epilogue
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

// "text/plain; charset=utf-8; boundary=abc" -> { type, params } with
// lowercased type/parameter names and unquoted parameter values.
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

function decodeTransfer(body, encoding, charset) {
  if (encoding === "base64") {
    return decodeBytes(base64ToBytes(body.replace(/\s+/g, "")), charset);
  }
  if (encoding === "quoted-printable") {
    return decodeBytes(quotedPrintableToBytes(body), charset);
  }
  // 7bit / 8bit / binary / unspecified: already text.
  return body;
}

function base64ToBytes(base64) {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

// Quoted-printable -> raw bytes. "=XX" is a hex byte; a "=" at end of
// line is a soft break and disappears; everything else is its own byte.
function quotedPrintableToBytes(text) {
  const bytes = [];
  const pushText = (chunk) => {
    for (const byte of new TextEncoder().encode(chunk)) {
      bytes.push(byte);
    }
  };
  let i = 0;
  let literal = "";
  const flush = () => {
    if (literal) {
      pushText(literal);
      literal = "";
    }
  };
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
        continue; // soft line break
      }
    }
    literal += text[i];
    i += 1;
  }
  flush();
  return new Uint8Array(bytes);
}

// Bytes in a declared charset -> string. Unknown/unsupported charsets
// fall back to UTF-8 so a bad label never loses the text entirely.
function decodeBytes(bytes, charset) {
  const label = normalizeCharset(charset);
  try {
    return new TextDecoder(label).decode(bytes);
  } catch {
    return new TextDecoder("utf-8").decode(bytes);
  }
}

function normalizeCharset(charset) {
  const label = (charset ?? "utf-8").trim().toLowerCase();
  if (label === "utf8") {
    return "utf-8";
  }
  if (label === "iso-8859-1" || label === "latin1" || label === "us-ascii" || label === "ascii") {
    // ASCII is a UTF-8 subset; latin-1 mail mislabelled as UTF-8 is
    // common, but honouring the label is more faithful for real latin-1.
    return label === "us-ascii" || label === "ascii" ? "utf-8" : "iso-8859-1";
  }
  return label || "utf-8";
}

// Strip HTML to readable text: drop script/style, turn block breaks
// into newlines, remove tags, decode the common entities.
function htmlToText(html) {
  return html
    .replace(/<(script|style)[\s\S]*?<\/\1>/gi, " ")
    .replace(/<br\s*\/?>/gi, "\n")
    .replace(/<\/(p|div|tr|li|h[1-6]|table)>/gi, "\n")
    .replace(/<[^>]+>/g, " ")
    .replace(/&nbsp;/gi, " ")
    .replace(/&amp;/gi, "&")
    .replace(/&lt;/gi, "<")
    .replace(/&gt;/gi, ">")
    .replace(/&quot;/gi, '"')
    .replace(/&#39;|&apos;/gi, "'")
    .replace(/&#(\d+);/g, (whole, code) => String.fromCodePoint(Number(code)))
    .replace(/&#x([0-9a-f]+);/gi, (whole, code) =>
      String.fromCodePoint(Number.parseInt(code, 16)),
    )
    .replace(/[ \t]+/g, " ")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

// ---------------------------------------------------------------------
// Code + link extraction
// ---------------------------------------------------------------------

const CODE_KEYWORDS =
  /(security code|one-time|one time|verification|passcode|verify|code|otp|pin)/gi;
// A keyword-anchored token: 4–8 digits, or a 4–10 char alphanumeric
// token that mixes letters and digits (so ordinary words after "code
// is ..." are not mistaken for tokens).
const ANCHORED_TOKEN = /\b(?:\d{4,8}|(?=[A-Za-z0-9]{4,10}\b)(?=[A-Za-z0-9]*\d)(?=[A-Za-z0-9]*[A-Za-z])[A-Za-z0-9]{4,10})\b/;
const STANDALONE_SIX_DIGITS = /\b\d{6}\b/g;
const CODE_WINDOW_CHARS = 40;

// Find likely one-time codes in subject + body text, in two passes:
// (a) keyword-anchored — the first token within ~40 chars after words
//     like "code", "verification", "otp", "passcode";
// (b) any standalone 6-digit number anywhere in the text.
// Deduped, order preserved, capped at MAX_CODES.
function extractCodes(text) {
  const codes = [];
  const add = (code) => {
    if (code && !codes.includes(code) && codes.length < MAX_CODES) {
      codes.push(code);
    }
  };

  for (const match of text.matchAll(CODE_KEYWORDS)) {
    const window = text.slice(
      match.index + match[0].length,
      match.index + match[0].length + CODE_WINDOW_CHARS,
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

// All http(s) URLs in the text, plus href targets from any raw HTML.
// Trailing sentence punctuation is trimmed. Deduped, capped.
function extractLinks(text, htmlRaw) {
  const links = [];
  const add = (rawUrl) => {
    const url = (rawUrl ?? "").trim().replace(/[.,;:!?]+$/, "");
    if (url && !links.includes(url) && links.length < MAX_LINKS) {
      links.push(url);
    }
  };

  if (htmlRaw) {
    for (const match of htmlRaw.matchAll(/href\s*=\s*["'](https?:\/\/[^"']+)["']/gi)) {
      add(match[1]);
    }
    // URLs that appear in the HTML but not as hrefs (plain text inside
    // an HTML-only message is also covered: callers pass the stripped
    // text too, and dedupe keeps this harmless).
    for (const match of htmlRaw.matchAll(/https?:\/\/[^\s<>"']+/g)) {
      add(match[0]);
    }
  }
  for (const match of (text ?? "").matchAll(/https?:\/\/[^\s<>"'\)\]]+/g)) {
    add(match[0]);
  }
  return links;
}
