// pki-ocsp — pre-signed OCSP responder for pki.developing.today/ocsp.
//
// Safety model (custody gate #9155/#9163): this Worker holds NO signing
// key and never signs. Responses are signed offline by the delegated
// responder (`fleet cert ocsp sign`, RFC 6960) and published to the R2
// bucket `pki-artifacts` (binding PKI_ARTIFACTS). The Worker only maps
// an OCSP request's CertID to the published object and serves it.
//
// Published object layout (see README.md):
//   ocsp/v1/<issuerKeyHash-hex>/<serial-hex>.der
// with optional R2 custom metadata `this_update` / `next_update`
// (RFC 3339). An expired or not-yet-valid published response is NOT
// served: fail closed with a plain-text 503.
//
// Distribution paths (final PKI design): /ca/<issuer-id>.crt
// (AIA caIssuers), /crl/<issuer-id>.crl (CDP), /roots/*, /cross/*,
// /bundles/*, /cps/*, /manifest.json are served from the same R2
// bucket at the identical key, with PKIX MIME types and bounded
// cache. Absence is a plain 404 — never a listing, never a
// synthesized artifact. Issuance is NOT a Worker: no signing key
// is ever online.
//
// Fail-closed contract:
//   - no published response (incl. bare GET /ocsp) -> 503 plain text
//   - malformed / multi-request OCSP request       -> 400 plain text
//   - wrong method / wrong content type            -> 405 / 415 plain
//   - any other path                               -> 404 plain text
// Nothing here can mint a "good" answer: absence is an error, never a
// synthesized response.

const MAX_REQUEST_BYTES = 64 * 1024;
const MAX_RESPONSE_BYTES = 256 * 1024;
const CLOCK_SKEW_MS = 5 * 60 * 1000;

function plain(status, text, extra = {}) {
  return new Response(text + "\n", {
    status,
    headers: {
      "content-type": "text/plain; charset=utf-8",
      "cache-control": "no-store",
      ...extra,
    },
  });
}

function unavailable(reason) {
  return plain(503, `ocsp unavailable: ${reason}`, { "retry-after": "3600" });
}

// --- minimal DER reader (definite lengths only; OCSP requests are DER) ---
class DerError extends Error {}

function readTlv(buf, offset) {
  if (offset + 2 > buf.length) throw new DerError("truncated");
  const tag = buf[offset];
  let pos = offset + 1;
  // Multi-byte tags do not occur in OCSPRequest; reject rather than guess.
  if ((tag & 0x1f) === 0x1f) throw new DerError("multi-byte tag");
  const firstLen = buf[pos++];
  let len;
  if (firstLen < 0x80) {
    len = firstLen;
  } else {
    const n = firstLen & 0x7f;
    if (n === 0 || n > 4 || pos + n > buf.length) throw new DerError("bad length");
    len = 0;
    for (let i = 0; i < n; i++) len = len * 256 + buf[pos++];
  }
  if (pos + len > buf.length) throw new DerError("truncated value");
  return { tag, start: pos, end: pos + len, next: pos + len };
}

function expect(buf, offset, tag, what) {
  const tlv = readTlv(buf, offset);
  if (tlv.tag !== tag) throw new DerError(`expected ${what}`);
  return tlv;
}

const SEQ = 0x30;
const OCTET_STRING = 0x04;
const INTEGER = 0x02;

// Parse an OCSPRequest and return the single CertID it asks about.
// OCSPRequest ::= SEQUENCE { tbsRequest SEQUENCE {
//   version [0] EXPLICIT Version DEFAULT v1,
//   requestorName [1] EXPLICIT GeneralName OPTIONAL,
//   requestList SEQUENCE OF Request,
//   requestExtensions [2] EXPLICIT Extensions OPTIONAL },
//   optionalSignature [0] EXPLICIT OPTIONAL }
// Request ::= SEQUENCE { reqCert CertID, ... }
// CertID ::= SEQUENCE { hashAlgorithm, issuerNameHash OCTET STRING,
//   issuerKeyHash OCTET STRING, serialNumber INTEGER }
export function parseCertId(buf) {
  const outer = expect(buf, 0, SEQ, "OCSPRequest SEQUENCE");
  if (outer.next !== buf.length) throw new DerError("trailing bytes");
  const tbs = expect(buf, outer.start, SEQ, "tbsRequest SEQUENCE");
  let pos = tbs.start;
  // Skip optional [0] version and [1] requestorName (context-specific,
  // constructed: 0xa0 / 0xa1).
  for (const tag of [0xa0, 0xa1]) {
    if (pos < tbs.end && buf[pos] === tag) pos = readTlv(buf, pos).next;
  }
  const list = expect(buf, pos, SEQ, "requestList SEQUENCE");
  if (list.end > tbs.end) throw new DerError("requestList overruns tbsRequest");
  const req = expect(buf, list.start, SEQ, "Request SEQUENCE");
  if (req.next !== list.end) {
    throw new DerError("exactly one OCSP request per message is supported");
  }
  const certId = expect(buf, req.start, SEQ, "CertID SEQUENCE");
  let p = certId.start;
  p = expect(buf, p, SEQ, "hashAlgorithm SEQUENCE").next;
  const nameHash = expect(buf, p, OCTET_STRING, "issuerNameHash");
  p = nameHash.next;
  const keyHash = expect(buf, p, OCTET_STRING, "issuerKeyHash");
  p = keyHash.next;
  const serial = expect(buf, p, INTEGER, "serialNumber");
  if (serial.next !== certId.end) throw new DerError("CertID has extra fields");
  const hex = (tlv) =>
    [...buf.subarray(tlv.start, tlv.end)]
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
  const issuerNameHash = hex(nameHash);
  const issuerKeyHash = hex(keyHash);
  // Serial: minimal lowercase hex of the integer value (DER sign-padding
  // and leading zero nibbles stripped); "0" for serial zero.
  let serialHex = hex(serial).replace(/^0+/, "");
  if (serialHex === "") serialHex = "0";
  if (!issuerNameHash || !issuerKeyHash) throw new DerError("empty issuer hash");
  return { issuerNameHash, issuerKeyHash, serialHex };
}

export function objectKeys({ issuerNameHash, issuerKeyHash, serialHex }) {
  // Primary key is issuerKeyHash (binds to the issuer's public key);
  // issuerNameHash is accepted as a publisher fallback.
  return [
    `ocsp/v1/${issuerKeyHash}/${serialHex}.der`,
    `ocsp/v1/${issuerNameHash}/${serialHex}.der`,
  ];
}

function decodeBase64Request(segment) {
  let s;
  try {
    s = decodeURIComponent(segment);
  } catch {
    throw new DerError("bad percent-encoding");
  }
  if (!/^[A-Za-z0-9+/=_-]+$/.test(s)) throw new DerError("bad base64");
  const normalized = s.replace(/-/g, "+").replace(/_/g, "/");
  let bin;
  try {
    bin = atob(normalized);
  } catch {
    throw new DerError("bad base64");
  }
  const buf = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) buf[i] = bin.charCodeAt(i);
  return buf;
}

async function servePublished(env, certId) {
  const bucket = env && env.PKI_ARTIFACTS;
  if (!bucket || typeof bucket.get !== "function") {
    return unavailable("response store is not configured");
  }
  let obj = null;
  for (const key of objectKeys(certId)) {
    obj = await bucket.get(key);
    if (obj) break;
  }
  if (!obj) return unavailable("no OCSP response has been published for this certificate");
  if (typeof obj.size === "number" && obj.size > MAX_RESPONSE_BYTES) {
    return unavailable("published OCSP response is oversized");
  }
  const meta = obj.customMetadata || {};
  const now = Date.now();
  // Metadata is required: without it a stale response would be
  // served indefinitely. Publisher must set both timestamps.
  if (!meta.next_update || !meta.this_update) {
    return unavailable("published OCSP response lacks validity metadata");
  }
  if (meta.next_update) {
    const next = Date.parse(meta.next_update);
    if (!Number.isFinite(next) || next <= now) {
      return unavailable("published OCSP response is stale");
    }
  }
  if (meta.this_update) {
    const issued = Date.parse(meta.this_update);
    if (!Number.isFinite(issued) || issued > now + CLOCK_SKEW_MS) {
      return unavailable("published OCSP response is not yet valid");
    }
  }
  const headers = {
    "content-type": "application/ocsp-response",
    // Short cache: the signed thisUpdate/nextUpdate inside the response
    // is authoritative for relying parties; this only bounds edge reuse.
    "cache-control": "public, max-age=300, must-revalidate",
    "x-ocsp-source": "pre-signed-r2",
  };
  if (obj.httpEtag) headers.etag = obj.httpEtag;
  if (typeof obj.size === "number") headers["content-length"] = String(obj.size);
  return new Response(obj.body, { status: 200, headers });
}


// --- distribution artifacts (AIA / CDP / trust bundles / CPS) ---
const DISTRIBUTION_PREFIXES = ["/ca/", "/crl/", "/roots/", "/cross/", "/bundles/", "/cps/"];
const DISTRIBUTION_FILES = new Set(["/manifest.json", "/manifest.json.sig", "/index.json", "/cps", "/cps.txt"]);

export function distributionKey(path) {
  if (!DISTRIBUTION_FILES.has(path) && !DISTRIBUTION_PREFIXES.some((p) => path.startsWith(p))) {
    return null;
  }
  const key = path.slice(1);
  const segments = key.split("/");
  if (segments.some((seg) => !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(seg) || seg.includes(".."))) {
    return null;
  }
  return key;
}

function distributionMediaType(key) {
  const lower = key.toLowerCase();
  if (lower.endsWith(".crl") || lower.endsWith(".crl.der") || lower.endsWith(".crl.pem")) {
    return "application/pkix-crl";
  }
  if (lower.endsWith(".p7c") || lower.endsWith(".p7b")) return "application/pkcs7-mime";
  if (lower.endsWith(".json")) return "application/json";
  if (lower === "cps" || lower.endsWith(".md") || lower.endsWith(".txt")) return "text/plain; charset=utf-8";
  if (lower.endsWith(".sig")) return "application/octet-stream";
  if (lower.endsWith(".html")) return "text/html; charset=utf-8";
  return "application/pkix-cert";
}

async function serveDistribution(request, env, key) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return plain(405, "method not allowed", { allow: "GET, HEAD" });
  }
  const bucket = env && env.PKI_ARTIFACTS;
  if (!bucket || typeof bucket.get !== "function") {
    return unavailable("artifact store is not configured");
  }
  let obj;
  try {
    obj = await bucket.get(key);
  } catch {
    return unavailable("artifact store error");
  }
  if (!obj) return plain(404, "not found");
  const headers = {
    "content-type": distributionMediaType(key),
    // CRLs and the manifest rotate; certificates and bundles are
    // immutable per URL (a new generation gets a new issuer-id).
    "cache-control": key.startsWith("crl/") || key.endsWith(".json")
      ? "public, max-age=3600, must-revalidate"
      : "public, max-age=86400, must-revalidate",
    "x-pki-source": "r2-distribution",
  };
  if (obj.httpEtag) {
    headers.etag = obj.httpEtag;
    if (request.headers.get("if-none-match") === obj.httpEtag) {
      return new Response(null, { status: 304, headers });
    }
  }
  if (typeof obj.size === "number") headers["content-length"] = String(obj.size);
  return new Response(request.method === "HEAD" ? null : obj.body, { status: 200, headers });
}

export async function handle(request, env) {
  const url = new URL(request.url);
  const path = url.pathname;
  if (path === "/ocsp/healthz") {
    if (request.method !== "GET") return plain(405, "method not allowed", { allow: "GET" });
    return plain(200, "ok pki-ocsp (pre-signed responses only; no signing key online)");
  }
  const distKey = distributionKey(path);
  if (distKey) return serveDistribution(request, env, distKey);
  if (path !== "/ocsp" && !path.startsWith("/ocsp/")) {
    return plain(404, "not found");
  }
  let der;
  if (request.method === "GET") {
    const segment = path.slice("/ocsp/".length);
    if (path === "/ocsp" || segment === "") {
      return unavailable("no OCSP response has been published yet");
    }
    if (segment.includes("/")) return plain(404, "not found");
    try {
      der = decodeBase64Request(segment);
    } catch (e) {
      return plain(400, `malformed OCSP request: ${e.message}`);
    }
  } else if (request.method === "POST") {
    if (path !== "/ocsp") return plain(404, "not found");
    const ctype = (request.headers.get("content-type") || "")
      .split(";")[0]
      .trim()
      .toLowerCase();
    if (ctype !== "application/ocsp-request") {
      return plain(415, "expected application/ocsp-request");
    }
    der = new Uint8Array(await request.arrayBuffer());
  } else {
    return plain(405, "method not allowed", { allow: "GET, POST" });
  }
  if (der.length === 0 || der.length > MAX_REQUEST_BYTES) {
    return plain(400, "malformed OCSP request: bad size");
  }
  let certId;
  try {
    certId = parseCertId(der);
  } catch (e) {
    return plain(400, `malformed OCSP request: ${e.message}`);
  }
  try {
    return await servePublished(env, certId);
  } catch {
    return unavailable("response store error");
  }
}

export default {
  fetch(request, env) {
    return handle(request, env);
  },
};
