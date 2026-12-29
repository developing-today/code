// The release injects this capability into the catalog actor only. There
// is no network signing route. WebCrypto and DO storage are the trust root.
import { matchesRunIssuer } from "../player/club/score-proof.mjs";
const encoder = new TextEncoder();
const utf8 = s => encoder.encode(s);
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
const unhex = str => Uint8Array.from(str.match(/../g), pair => parseInt(pair, 16));
export const digest = async bytes => hex(await crypto.subtle.digest("SHA-256", bytes));
const idPattern = /^[a-f0-9]{64}$/;
const signaturePattern = /^[a-f0-9]{128}$/;
const limit = 4 * 1024 * 1024;
const prefix = "replay-objects/v1/";
const quarantinePrefix = "replay-objects/v1/quarantine/";
export const evidencePath = "/try/" + prefix;
export const keysPath = "/.well-known/id-run-keys.json";
// The Android WebView permits same-origin /try/ resources. Both key URLs
// use exactly the same issuer check, read-only handler and no-store policy.
export const playerKeysPath = "/try/player/run-keys.json";
const algorithm = "Ed25519";
// Preserve the original deployment's durable key. An origin change must
// never carry the previous issuer's authority over signed replay objects.
const legacyIssuer = "https://id-launchpad.developing-today.workers.dev";
// Route hints confer no authority. Never direct another deployment's
// readers to the Launchpad replica or advertise keys for an alias.
export function replayRoutes(origin, configuredIssuer) {
  if (origin !== configuredIssuer || !matchesRunIssuer(origin, configuredIssuer)) return undefined;
  return {
    schema: "id.replay.routes/v1",
    inventory: origin + evidencePath,
    keys: origin + keysPath,
    viewer: origin + "/try/player/replays/",
    providers: origin === legacyIssuer ? [{
      endpoint: "cdc8d3b6f209b01c06e2c4c855edfc0e7abccf4bfb706e1944e6525137802996",
      relay: "https://relay.security.cab/",
      services: ["replay:arcade", "replay:launchpad"],
    }] : [],
  };
}

const noStore = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const fail = status => new Response(null, { status, headers: noStore });

async function openKey(storage, issuer) {
  const keySlot = issuer === legacyIssuer ? "id.run.signer/v1" : "id.run.signer/v1/" + issuer;
  let saved = await storage.get(keySlot);
  if (!saved) {
    const pair = await crypto.subtle.generateKey(algorithm, true, ["sign", "verify"]);
    const candidate = {
      publicKey: hex(await crypto.subtle.exportKey("raw", pair.publicKey)),
      privateKey: await crypto.subtle.exportKey("pkcs8", pair.privateKey),
    };
    // Competing initial requests and transaction retries must converge.
    saved = await storage.transaction(async tx => {
      const found = await tx.get(keySlot);
      if (found) return found;
      await tx.put(keySlot, candidate);
      return candidate;
    });
  }
  const publicKey = saved.publicKey;
  const keyId = await digest(unhex(publicKey));
  const secret = await crypto.subtle.importKey("pkcs8", saved.privateKey, algorithm, false, ["sign"]);
  const sign = async bytes => hex(await crypto.subtle.sign(algorithm, secret, bytes));
  return { key: { algorithm, keyId, publicKey }, sign };
}

async function verifies(issuer, signature, bytes) {
  if (!idPattern.test(issuer) || !signaturePattern.test(signature)) return false;
  try {
    const key = await crypto.subtle.importKey("raw", unhex(issuer), algorithm, false, ["verify"]);
    return await crypto.subtle.verify(algorithm, key, unhex(signature), bytes);
  } catch { return false; }
}

const receipt = text => utf8("id.run.receipt/v1\n" + text);
function base64(bytes) {
  const parts = [];
  for (let i = 0; i < bytes.length; i += 32768)
    parts.push(String.fromCharCode(...bytes.subarray(i, i + 32768)));
  return btoa(parts.join(""));
}

// The catalog can serve several aliases. Only the configured origin gets
// signing, local proof verification and access to the issuer key endpoint.
export function runEnvironment({ RUN_SERVICES, ...env }, origin) {
  return matchesRunIssuer(RUN_SERVICES?.RUN_ISSUER, origin) ? { ...env, ...RUN_SERVICES } : env;
}

export function runServices(storage, bucket, issuer) {
  let pending;
  const signer = () => pending ??= openKey(storage, issuer).catch(e => { pending = undefined; throw e; });
  return {
    RUN_ISSUER: issuer,
    async runKey() { return (await signer()).key; },
    async signRunReceipt(text) {
      const { key, sign } = await signer();
      return { algorithm, keyId: key.keyId, signature: await sign(receipt(text)) };
    },
    async verifyRunReceipt(text, proof) {
      const { key } = await signer();
      return proof?.algorithm === algorithm && proof.keyId === key.keyId &&
        verifies(key.publicKey, proof.signature, receipt(text));
    },
    async publishRunEvidence({ kind, data, previous = null }) {
      if (!["run", "receipt"].includes(kind) || (previous !== null && !idPattern.test(previous)))
        throw Error("Invalid publication");
      const { key, sign } = await signer();
      const body = { schema: "id.replay.public/v1", namespace: "public/replays", kind, previous,
        issuer: key.publicKey, payload: base64(utf8(JSON.stringify(data))) };
      const signature = await sign(utf8(JSON.stringify(body)));
      const bytes = utf8(JSON.stringify({ ...body, signature }));
      if (bytes.length > limit) throw Error("Public evidence exceeds 4 MiB");
      const id = await digest(bytes);
      const appId = kind === "receipt" ? data.appId : data.header?.appId;
      const label = { kind };
      if (/^[a-z0-9_-]{1,100}$/.test(appId ?? "")) label.appId = appId;
      if (kind === "receipt" && Number.isSafeInteger(data.score) && Number.isSafeInteger(data.receivedAt)) {
        label.score = String(data.score);
        label.receivedAt = String(data.receivedAt);
      }
      await retain(bucket, id, bytes, "official", key.keyId, label);
      return { id, href: evidencePath + id };
    },
  };
}

async function retain(bucket, id, bytes, trust, keyId, label = {}) {
  const objectPrefix = trust === "official" ? prefix : quarantinePrefix;
  await bucket.put(objectPrefix + id, bytes, {
    onlyIf: { etagDoesNotMatch: "*" },
    customMetadata: { ...label, trust, keyId },
    httpMetadata: { contentType: "application/octet-stream" },
  });
}

export async function inspect(bytes, key) {
  if (bytes.length > limit) return null;
  let raw, doc;
  try {
    raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    doc = JSON.parse(raw);
  } catch { return null; }
  if (doc?.schema !== "id.replay.public/v1" || doc.namespace !== "public/replays") return null;
  const { schema, namespace, kind, previous, issuer, payload, signature } = doc;
  if (!["run", "receipt", "artifact", "encrypted"].includes(kind) ||
      (previous !== null && (typeof previous !== "string" || !idPattern.test(previous))) ||
      (issuer !== null && (typeof issuer !== "string" || issuer.length > 256)) ||
      (signature !== null && (typeof signature !== "string" || signature.length > 512)) ||
      typeof payload !== "string") return null;
  const body = { schema, namespace, kind, previous, issuer, payload };
  if (JSON.stringify({ ...body, signature }) !== raw) return null;
  try { if (btoa(atob(payload)) !== payload) return null; } catch { return null; }
  if (signature === null && issuer === null) return "unsigned";
  if (!await verifies(issuer, signature, utf8(JSON.stringify(body)))) return "invalid";
  return issuer === key.publicKey ? "official" : "foreign";
}

async function readBounded(request) {
  if (!request.body || Number(request.headers.get("content-length")) > limit) return null;
  const reader = request.body.getReader();
  const bytes = new Uint8Array(limit);
  let offset = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return bytes.subarray(0, offset);
    if (offset + value.length > limit) { await reader.cancel(); return null; }
    bytes.set(value, offset);
    offset += value.length;
  }
}

// Deposits are pull-addressable, never forwarded automatically. There is
// no path from deposited bytes to the official score projection or loader.
export async function evidenceResponse(request, env, actor, admit) {
  if (!env.runKey || !env.PACKAGES) return fail(503);
  const url = new URL(request.url);
  const read = request.method === "GET";
  if (url.pathname === keysPath || url.pathname === playerKeysPath) return read
    ? Response.json({ issuer: env.RUN_ISSUER, keys: [await env.runKey()] }, { headers: noStore })
    : fail(405);
  const id = url.pathname.slice(evidencePath.length);
  const include = url.searchParams.get("includeUntrusted") === "1";
  if (!id && read) {
    const cursor = url.searchParams.get("cursor") || undefined;
    if (cursor && cursor.length > 2048) return fail(400);
    const key = await env.runKey();
    const seen = new Set();
    const objects = [];
    // Quarantine is already under this prefix. A second list would mix
    // incompatible cursors and repeat the first quarantined page forever.
    // Keep inspection within 40 HEAD requests even on all-quarantine pages.
    const page = await env.PACKAGES.list({ prefix, cursor, limit: include ? 40 : 100,
      ...(!include && { delimiter: "/" }), include: ["customMetadata"] });
    const candidates = [];
    for (const object of page.objects) {
      const quarantined = object.key.startsWith(quarantinePrefix);
      if (quarantined && !include) continue;
      const root = quarantined ? quarantinePrefix : prefix;
      const candidate = object.key.startsWith(root) ? object.key.slice(root.length) : "";
      if (!idPattern.test(candidate) || seen.has(candidate)) continue;
      seen.add(candidate);
      const metadata = object.customMetadata;
      const trust = metadata?.keyId === key.keyId ? metadata.trust : "untrusted";
      if (!quarantined && trust === "official") {
        const { kind, appId, score, receivedAt } = metadata;
        candidates.push({ id: candidate, trust, warning: false, kind, appId,
          ...(score && receivedAt ? { score: Number(score), receivedAt: Number(receivedAt) } : {}) });
      } else if (include) {
        candidates.push({ id: candidate, trust: trust === "official" ? "untrusted" : trust,
          warning: true, quarantined });
      }
    }
    // A promoted object may still have an immutable quarantine copy on
    // a later page. Match GET precedence without reading any object bytes.
    for (let i = 0; i < candidates.length; i += 5) {
      const rows = await Promise.all(candidates.slice(i, i + 5).map(async ({ quarantined, ...row }) =>
        quarantined && await env.PACKAGES.head(prefix + row.id) ? null : row));
      objects.push(...rows.filter(Boolean));
    }
    const nextCursor = page.truncated ? page.cursor : null;
    if (page.truncated && (typeof nextCursor !== "string" || !nextCursor ||
        nextCursor.length > 2048 || nextCursor === cursor)) return fail(502);
    return Response.json({ objects, cursor: nextCursor }, { headers: noStore });
  }
  if (!idPattern.test(id)) return fail(404);
  const bucket = env.PACKAGES;
  if (request.method === "PUT") {
    if (!actor || actor.guest || !/^u-[a-f0-9]{64}$/.test(actor.id)) return fail(401);
    if (request.headers.get("origin") !== url.origin || request.headers.get("x-id-viewer") !== actor.id ||
        request.headers.get("content-type")?.split(";")[0] !== "application/json") return fail(403);
    if (!admit(actor.id)) return fail(429);
    const bytes = await readBounded(request);
    if (!bytes) return fail(413);
    if (await digest(bytes) !== id) return fail(409);
    const key = await env.runKey();
    const trust = await inspect(bytes, key);
    if (!trust) return fail(400);
    await retain(bucket, id, bytes, trust, key.keyId);
    return Response.json({ id, trust, warning: trust !== "official" }, { headers: noStore });
  }
  if (!read) return fail(405);
  let item = await bucket.get(prefix + id);
  let fromQuarantine = false;
  if (!item && include) {
    item = await bucket.get(quarantinePrefix + id);
    fromQuarantine = Boolean(item);
  }
  if (!item) return fail(404);
  if (item.size > limit) return fail(502);
  const bytes = new Uint8Array(await item.arrayBuffer());
  if (await digest(bytes) !== id) return fail(502);
  const trust = await inspect(bytes, await env.runKey());
  if (!trust) return fail(502);
  if (trust !== "official" && !include) return fail(404);
  if (fromQuarantine && trust === "official") return fail(502);
  return new Response(bytes, { headers: { ...noStore, "content-type": "application/json",
    "content-security-policy": "sandbox; default-src 'none'", "x-id-trust": trust,
    "x-id-object-sha256": id, ...(trust === "official" ? {} :
      { "x-id-warning": "UNTRUSTED EVIDENCE - DO NOT EXECUTE", "content-disposition": "attachment" }) } });
}
