// Launchpad short references. This module never discovers a server, opens a
// URL or reads an address book. Candidates must be visible to this viewer.
// The native id:// profiles and public discussion topic keys are independent.
const kinds = new Set(["app", "user", "page", "graph", "content"]);
const slug = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const symbol = /^[a-z][a-z0-9-]{0,62}$/;
const person = /^u-(?!0{64}$)[0-9a-f]{64}$/;
const page = /^[0-9a-f]{32}$/;
const digest = /^raw-blake3-256\.[0-9a-f]{64}$/;
const userPrefix = /^u-[0-9a-f]{1,63}$/;
const contentPrefix = /^raw-blake3-256\.[0-9a-f]{1,63}$/;
const fields = new Map([
  ["ns", symbol], ["prefix", /^[A-Za-z0-9._~-]{3,128}$/], ["rev", digest],
  ["app", slug], ["view", symbol], ["rel", symbol],
]);
const emitted = ["ns", "prefix", "rev", "app", "view"];
// Only an explicit user profile has an application context. Keep unsupported
// views inert even if the reader recognizes every qualifier individually.
function checkView(link) {
  if (!Object.hasOwn(link,"app") && !Object.hasOwn(link,"view") && !Object.hasOwn(link,"rel")) return;
  if (link.kind!=="user" || !Object.hasOwn(link,"view") || link.view!=="profile" || !Object.hasOwn(link,"app") ||
      typeof link.app!=="string" || !slug.test(link.app) || link.app.length>48 ||
      Object.hasOwn(link,"rel") || Object.hasOwn(link,"rev")) unsupported();
}
const encoder = new TextEncoder();

function fail(message, code = "invalid") {
  // Never echo a pasted URI. It may have contained a private credential.
  throw Object.assign(new SyntaxError(message), {code});
}
function unsupported() {
  fail("This ID link needs a different resolver or a newer client.", "unsupported");
}
function targetText(text) {
  text = text.normalize("NFC");
  if (!/^[\p{L}\p{N}][\p{L}\p{M}\p{N} ._~-]*$/u.test(text)
      || text.endsWith(" ") || encoder.encode(text).length > 128) fail("Invalid ID target.");
  return text;
}
function decode(raw) {
  if (!/^(?:[a-zA-Z0-9._~-]|%[0-9a-fA-F]{2})+$/.test(raw)) fail("Invalid ID component.");
  try { return decodeURIComponent(raw); }
  catch { fail("Invalid UTF-8 in ID link."); }
}
function fullId(kind, value) {
  if (kind === "user") return person.test(value);
  if (kind === "app") return slug.test(value);
  if (kind === "page") return page.test(value);
  if (kind === "content") return digest.test(value);
  return kind === "graph" && /^[A-Za-z0-9][A-Za-z0-9._~-]{0,127}$/.test(value);
}
function checkField(key, value) {
  if (!fields.has(key)) unsupported();
  if (typeof value !== "string" || !fields.get(key).test(value)) fail("Invalid ID qualifier.");
}

// Parsing accepts local names and older shortcuts. Split delimiters first,
// then decode once. A reserved delimiter can never escape into another field.
export function parseIdLink(input) {
  if (typeof input === "string" && /^id:\/\//i.test(input)) unsupported();
  if (typeof input !== "string" || !/^id:/i.test(input) || input.length > 1024 ||
      /[^\x21-\x7e]|\\/.test(input)) fail("Enter an id: link of up to 1,024 bytes.");
  const rest = input.slice(3);
  if (/[#@]/.test(rest)) unsupported();
  const parts = rest.split("?");
  if (parts.length > 2 || parts[1] === "") fail("Invalid ID query.");
  const path = parts[0].split(/[/:]/);
  if (path.length > 2) unsupported();
  const rawKind = path.length === 1 ? "" : path[0];
  if (path.length === 2 && !symbol.test(rawKind)) fail("Invalid ID kind.");
  const kind = rawKind === "u" ? "user" : rawKind;
  if (kind && !kinds.has(kind)) unsupported();
  const target = targetText(decode(path.at(-1)));
  if (!kind && target === "catalog") unsupported(); // Existing graph source label
  if ((!kind || kind === "user") && /^u-/i.test(target) && target.length >= 66 && !person.test(target))
    fail("Invalid public user ID.");
  if ((!kind || kind === "content") && /^raw-blake3-256\./i.test(target) &&
      !digest.test(target) && !contentPrefix.test(target)) fail("Invalid content ID.");
  const link = {kind, target};
  if (parts[1]) for (const item of parts[1].split("&")) {
    const pair = item.split("=");
    const key = pair[0];
    if (pair.length !== 2 || !symbol.test(key) || Object.hasOwn(link, key) ||
        /^(cap|capability|secret|token|password|auth|key|credential)$/.test(key))
      fail("Invalid, private or repeated ID qualifier.");
    const value = decode(pair[1]);
    checkField(key, value);
    link[key] = value;
  }
  return link;
}

// Generate only explicit, interoperable addresses. Never serialize a local
// nickname, a resolver hint, or a qualifier this version cannot honor.
export function formatIdLink(link) {
  if (!link || typeof link !== "object") fail("Expected an ID reference.");
  const {kind, target} = link;
  if (!kinds.has(kind)) unsupported();
  if (typeof target !== "string" || !fullId(kind, target)) fail("Use the full ID for this kind.");
  for (const key of Object.keys(link))
    if (key !== "kind" && key !== "target" && !emitted.includes(key)) unsupported();
  checkView(link);
  const query = [];
  for (const key of emitted) if (Object.hasOwn(link, key)) {
    checkField(key, link[key]);
    query.push(key + "=" + link[key]);
  }
  return "id:" + kind + "/" + target + (query.length ? "?" + query.join("&") : "");
}

const foldName = text => text.normalize("NFC").replace(/[A-Z]/g, c => c.toLowerCase());
const contentToken = value => typeof value === "string" ? value.replace(/^content\//, "") : "";
function matchesLink(link, item) {
  if (!item || !kinds.has(item.kind) || typeof item.id !== "string" ||
      (link.kind && link.kind !== item.kind)) return false;
  const id = item.kind === "content" || item.kind === "graph" ? contentToken(item.id) : item.id;
  if (!fullId(item.kind, id)) return false;
  if (link.ns && link.ns !== item.namespace) return false;
  if (link.prefix && !id.startsWith(link.prefix)) return false;
  if (link.rev && link.rev !== (item.kind === "content" ? id : contentToken(item.content))) return false;

  const key = link.target;
  // Typed slugs and graph keys are durable references. A deleted app must
  // never redirect to a new app with a longer slug or the same display title.
  if (link.kind === "app" || link.kind === "graph") return key === id;
  // A missing identity must never fall through to a nickname that resembles
  // it. Digests, page IDs and public IDs are exact, even if a prefix exists.
  if (!link.kind || link.kind === "user") {
    if (person.test(key)) return item.kind === "user" && id === key;
    if (userPrefix.test(key)) return item.kind === "user" && id.startsWith(key);
  }
  if (!link.kind || link.kind === "content") {
    if (digest.test(key)) return item.kind === "content" && id === key;
    if (contentPrefix.test(key)) return item.kind === "content" && id.startsWith(key);
  }
  if ((!link.kind || link.kind === "page") && page.test(key)) return item.kind === "page" && id === key;
  if (key === id || (key.length >= 3 && id.startsWith(key))) return true;
  return Array.isArray(item.names) && item.names.some(name =>
    typeof name === "string" && foldName(name) === foldName(key));
}

// Each candidate is {kind, id, names?, namespace?, content?, ...}. The
// caller controls the eligible sources. Incomplete or ambiguous lookups are
// never settled by delivery order. Return the original records for the UI.
export function resolveIdLink(input, candidates, {prefer, profileApps} = {}) {
  let link;
  try {
    link = parseIdLink(input);
    checkView(link);
    // Older consumers must explicitly opt into rendering this view. Matching
    // a user's name alone cannot substitute for the requested application.
    if (link.app && !profileApps?.has(link.app)) unsupported();
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
    return {status:error.code, matches:[], reason:error.message};
  }
  let matches = candidates.filter(item => matchesLink(link, item));
  // Only an exact app slug can use Launchpad's app preference. In particular
  // a prefix, app title or alias must not swallow an ambiguous choice.
  if (!link.kind && prefer === "app") {
    const exact = matches.filter(item => item.kind === "app" && item.id === link.target);
    if (exact.length) matches = exact;
  }
  const status = matches.length === 1 ? "resolved" : matches.length ? "ambiguous" : "missing";
  return {status, matches, link};
}
