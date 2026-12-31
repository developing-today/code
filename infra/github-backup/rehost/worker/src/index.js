// fleet-git-rehost — read-only git smart-HTTP over Workers + R2
// (#8584, Drew's surface pick 2026-11-24: Workers + R2 smart-HTTP).
//
// The publisher (infra/github-backup/bin/rehost_publish.py) writes, per
// repo, one self-contained packfile and a refs.json index into the
// fleet-git-rehost R2 bucket. This Worker is a thin protocol shell
// over those two objects:
//
//   GET  /<owner>/<repo>/info/refs?service=git-upload-pack
//   POST /<owner>/<repo>/git-upload-pack
//   GET  /version — the deployed commit, for the edge worker-checks
//        probe (#15793); reads the VERSION var stamped at deploy time.
//
// There is no receive-pack: the rehost is a backup copy, read-only by
// construction. Protocol decisions live in protocol.js (unit-tested);
// this file is only routing, R2 access, and stream plumbing.

import { handleApiV1, hasUnsafePathChars } from "./api.js";
import {
  buildAdvertisement,
  collectMatchedDeltaBases,
  eligibleRefs,
  isSafeGenerationId,
  isSafePackKey,
  isSafeSegment,
  knownOids,
  parseUploadPackRequest,
  pktLine,
  selectPack,
} from "./protocol.js";

const MAX_REQUEST_BYTES = 1024 * 1024;
export const PUBLISHED_REPOS = [
  "developing-today/code",
  "developing-today/fleet",
  "developing-today-forks/openchamber",
  "developing-today-forks/opencode",
];

const NO_STORE = { "cache-control": "no-store", "referrer-policy": "no-referrer" };

function text(body, status = 200) {
  return new Response(body, {
    status,
    headers: { "content-type": "text/plain; charset=utf-8", ...NO_STORE },
  });
}

function notFound() {
  return text("not found\n", 404);
}

function validRepoParts(parts) {
  return parts.every((p) => isSafeSegment(p));
}

async function loadDoc(env, owner, repo) {
  if (!env?.REHOST?.get) return null;
  let obj;
  try {
    obj = await env.REHOST.get(`${owner}/${repo}/refs.json`);
  } catch {
    return null;
  }
  if (!obj) return null;
  let doc;
  try {
    doc = await obj.json();
  } catch {
    return null;
  }
  if (!doc || typeof doc !== "object" || Array.isArray(doc) || !Array.isArray(doc.refs)) {
    return null;
  }
  // If refs.json points at an immutable generation manifest without inlining `packs`,
  // load it best-effort so delta/multi-pack selection works across both R2 layouts.
  if (isSafeGenerationId(doc.generation_id) && !Array.isArray(doc.packs)) {
    try {
      const genObj = await env.REHOST.get(
        `${owner}/${repo}/generations/${doc.generation_id}/manifest.json`,
      );
      if (genObj) {
        const genManifest = await genObj.json();
        if (genManifest && typeof genManifest === "object" && !Array.isArray(genManifest)) {
          const merged = { ...doc };
          if (Array.isArray(genManifest.packs)) merged.packs = genManifest.packs;
          if (!merged.pack && isSafePackKey(genManifest.pack)) merged.pack = genManifest.pack;
          return merged;
        }
      }
    } catch {
      // Missing or unreadable generation manifest falls back cleanly to refs.json.
    }
  }
  return doc;
}

async function infoRefs(request, env, owner, repo) {
  const service = new URL(request.url).searchParams.get("service");
  if (service === "git-receive-pack") {
    return text("this rehost is read-only: git-receive-pack is not served\n", 403);
  }
  if (service !== "git-upload-pack") {
    return text("expected ?service=git-upload-pack\n", 400);
  }
  const doc = await loadDoc(env, owner, repo);
  if (!doc) return notFound();
  return new Response(buildAdvertisement(doc), {
    headers: {
      "content-type": "application/x-git-upload-pack-advertisement",
      ...NO_STORE,
    },
  });
}

async function fetchSelectedPack(env, owner, repo, doc, selected, parsed = null) {
  const pack = await env.REHOST.get(`${owner}/${repo}/${selected.key}`);
  if (pack) return pack;
  // Clean fallback: if a delta pack object vanished, try a covering full/base pack or legacy doc.pack.
  if (selected.kind === "delta") {
    const wants = Array.isArray(parsed?.wants) ? parsed.wants : [];
    const fallback = selectPack(doc, { wants, haves: [] });
    if (fallback && fallback.key !== selected.key) {
      return env.REHOST.get(`${owner}/${repo}/${fallback.key}`);
    }
  }
  return null;
}

async function readRequestBodyBounded(request, maxBytes) {
  let requestStream = request.body;
  const encoding = (request.headers.get("content-encoding") || "").toLowerCase();
  try {
    if (encoding === "gzip" || encoding === "deflate") {
      requestStream = requestStream.pipeThrough(new DecompressionStream(encoding));
    } else if (encoding && encoding !== "identity") {
      return { ok: false, error: `unsupported content-encoding: ${encoding}\n` };
    }
    const reader = requestStream.getReader();
    const chunks = [];
    let total = 0;
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        if (!value) continue;
        total += value.byteLength;
        if (total > maxBytes) {
          try {
            await reader.cancel();
          } catch {
            // Ignore cancel errors on already-aborted decompression streams.
          }
          return { ok: false, error: "upload-pack request too large\n" };
        }
        chunks.push(value);
      }
    } catch {
      try {
        await reader.cancel();
      } catch {
        // Ignore cancel errors.
      }
      return { ok: false, error: "malformed compressed upload-pack request\n" };
    }
    const body = new Uint8Array(total);
    let offset = 0;
    for (const chunk of chunks) {
      body.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return { ok: true, bytes: body };
  } catch {
    return { ok: false, error: "malformed compressed upload-pack request\n" };
  }
}

async function uploadPack(request, env, ctx, owner, repo) {
  const doc = await loadDoc(env, owner, repo);
  if (!doc) return notFound();
  if (!request.body) {
    return text("no wants in upload-pack request\n", 400);
  }
  // git's HTTP transport gzip-compresses larger upload-pack requests
  // (Content-Encoding: gzip); stream-decompress with a hard byte cap so
  // malformed payloads return 400 and decompression bombs cannot OOM.
  const bodyResult = await readRequestBodyBounded(request, MAX_REQUEST_BYTES);
  if (!bodyResult.ok) {
    return text(bodyResult.error, 400);
  }
  const body = bodyResult.bytes;
  let parsed;
  try {
    parsed = parseUploadPackRequest(new TextDecoder().decode(body));
  } catch {
    return text("malformed upload-pack request\n", 400);
  }
  if (parsed.wants.length === 0) {
    return text("no wants in upload-pack request\n", 400);
  }
  const known = knownOids(doc);
  const unknown = parsed.wants.filter((oid) => !known.has(oid));
  if (unknown.length > 0) {
    // Protocol-level refusal, in-band, the way git servers report it.
    return new Response(pktLine(`ERR object not in this rehost: ${unknown[0]}\n`), {
      headers: { "content-type": "application/x-git-upload-pack-result", ...NO_STORE },
    });
  }
  const selected = selectPack(doc, parsed);
  if (!selected) {
    return text("published pack is missing; the publisher needs a rerun\n", 500);
  }

  const useMultiAckDetailed = Boolean(parsed.capabilities?.has("multi_ack_detailed"));
  const matchedBases = useMultiAckDetailed ? collectMatchedDeltaBases(doc, parsed.haves) : [];
  if (!parsed.done) {
    // Stateless-RPC v0 intermediate negotiation round: never stream a pack
    // until the client sends `done` (otherwise multi-POST fetches with >16
    // local commits fail with `bad line length character: PACK`).
    let reply = "";
    if (useMultiAckDetailed) {
      for (const oid of matchedBases) {
        reply += pktLine(`ACK ${oid} common\n`);
      }
      if (selected.kind === "delta" && matchedBases.length > 0) {
        reply += pktLine(`ACK ${matchedBases[matchedBases.length - 1]} ready\n`);
      }
    }
    reply += pktLine("NAK\n");
    return new Response(reply, {
      headers: { "content-type": "application/x-git-upload-pack-result", ...NO_STORE },
    });
  }

  const pack = await fetchSelectedPack(env, owner, repo, doc, selected, parsed);
  if (!pack) {
    return text("published pack is missing; the publisher needs a rerun\n", 500);
  }

  // Response = one final ACK/NAK pkt-line, then the pack bytes verbatim (no
  // side-band was advertised, so the pack is not framed). Use zero-copy
  // FixedLengthStream (when available in Workers with known pack.size) or
  // TransformStream + pipeTo() so multi-GB packs avoid JS pull() microtasks.
  const prefixText =
    useMultiAckDetailed && matchedBases.length > 0
      ? pktLine(`ACK ${matchedBases[matchedBases.length - 1]}\n`)
      : pktLine("NAK\n");
  const prefixBytes = new TextEncoder().encode(prefixText);
  const hasPackSize = Number.isSafeInteger(pack.size) && pack.size >= 0;
  const candidateTotalBytes = hasPackSize ? prefixBytes.byteLength + pack.size : null;
  const totalBytes =
    candidateTotalBytes !== null && Number.isSafeInteger(candidateTotalBytes)
      ? candidateTotalBytes
      : null;
  const { readable, writable } =
    totalBytes !== null && typeof globalThis.FixedLengthStream === "function"
      ? new globalThis.FixedLengthStream(totalBytes)
      : new TransformStream();

  const pump = (async () => {
    const writer = writable.getWriter();
    try {
      await writer.write(prefixBytes);
    } finally {
      writer.releaseLock();
    }
    await pack.body.pipeTo(writable);
  })().catch(async (err) => {
    try {
      await pack.body.cancel(err);
    } catch {
      // Ignore cancel errors on already-closed pack body streams.
    }
    try {
      await writable.abort(err);
    } catch {
      // Ignore abort errors on already-closed or locked writable streams.
    }
  });
  if (ctx && typeof ctx.waitUntil === "function") {
    ctx.waitUntil(pump);
  }

  const headers = { "content-type": "application/x-git-upload-pack-result", ...NO_STORE };
  if (totalBytes !== null) {
    headers["content-length"] = String(totalBytes);
  }
  return new Response(readable, { headers });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const parts = url.pathname.split("/").filter(Boolean);
    if (parts.length === 1 && parts[0] === "version") {
      // #15793 criterion 1: unauthenticated deployed-commit answer.
      // The edge probe (pm-stack/console/edge/src/worker-checks.ts,
      // commitOf) reads the `version` field. Only the commit SHA is
      // exposed; an unstamped deploy answers "unknown" honestly.
      if (request.method !== "GET") return text("method not allowed\n", 405);
      return new Response(
        JSON.stringify({
          ok: true,
          service: "fleet-git-rehost",
          version: env.VERSION ?? "unknown",
        }),
        { headers: { "content-type": "application/json", ...NO_STORE } },
      );
    }
    if (parts.length >= 2 && parts[0] === "api" && parts[1] === "v1") {
      return handleApiV1(request, url, parts, env, {
        publishedRepos: PUBLISHED_REPOS,
        loadDoc,
      });
    }
    if (parts.length === 0) {
      const lines = [
        "fleet-git-rehost: read-only Cloudflare rehost of the fleet repos (#8584).",
        "",
        "Clone with: git clone https://git.security.cab/<owner>/<repo>",
        "",
        "Published repos:",
        ...PUBLISHED_REPOS.map((r) => `  ${r}`),
        "",
      ];
      return text(lines.join("\n"));
    }
    if (hasUnsafePathChars(request.url)) {
      return text("invalid path\n", 400);
    }
    if (parts.length === 2 && validRepoParts(parts)) {
      const [owner, repo] = parts;
      const doc = await loadDoc(env, owner, repo);
      if (!doc) return notFound();
      const refs = eligibleRefs(doc);
      return text(
        `${owner}/${repo}: HEAD ${doc.head} (${doc.head_ref}), ` +
          `${refs.length} refs, published ${doc.generated_at}.\n` +
          `Clone: git clone https://git.security.cab/${owner}/${repo}\n`,
      );
    }
    if (parts.length === 4 && parts[2] === "info" && parts[3] === "refs") {
      const [owner, repo] = parts;
      if (!validRepoParts([owner, repo])) return notFound();
      if (request.method !== "GET") return text("method not allowed\n", 405);
      return infoRefs(request, env, owner, repo);
    }
    if (parts.length === 3 && parts[2] === "git-upload-pack") {
      const [owner, repo] = parts;
      if (!validRepoParts([owner, repo])) return notFound();
      if (request.method !== "POST") return text("method not allowed\n", 405);
      return uploadPack(request, env, ctx, owner, repo);
    }
    if (parts.length === 3 && parts[2] === "git-receive-pack") {
      return text("this rehost is read-only: git-receive-pack is not served\n", 403);
    }
    return notFound();
  },
};
