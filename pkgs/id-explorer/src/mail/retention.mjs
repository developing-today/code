// Private mail evidence. Only immutable, content-checked blocks are stored.
// Neither object keys nor HTTP metadata contain the envelope or MIME headers.
import { createHash } from "node:crypto";
import { documents } from "./documents.mjs";

const blockSize = 4 << 20;
const encode = new TextEncoder();
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const valid = ok => { if (!ok) throw Error("Mail evidence unavailable"); };
const prefix = ref => "mail/v1/" + ref.split(".").at(-1) + "/";

async function checked(bucket, key, proof) {
  const object = await bucket.get(key);
  valid(object && object.size === proof.size && object.size <= blockSize);
  const bytes = new Uint8Array(await object.arrayBuffer());
  valid(bytes.length === proof.size && hash(bytes) === proof.digest);
  return bytes;
}

// A previous write may have succeeded even if its acknowledgement was lost.
// Conditional creation plus readback is necessary on both stores on retry.
async function preserve(stores, key, bytes) {
  const proof = { size: bytes.length, digest: hash(bytes) };
  // Check every surviving copy before rebuilding any missing replica.
  // Divergent spool bytes must not occupy a permanent key on restore.
  const missing = [];
  for (const bucket of stores) {
    if (await bucket.head(key)) await checked(bucket, key, proof);
    else missing.push(bucket);
  }
  for (const bucket of missing) {
    await bucket.put(key, bytes, { onlyIf: { etagDoesNotMatch: "*" },
      httpMetadata: { contentType: "application/octet-stream", cacheControl: "private, no-store" } });
    await checked(bucket, key, proof);
  }
  return proof;
}

export async function retain(stores, delivery, { stream, size }) {
  valid(stores.length === 2 && stores[0] !== stores[1] && Number.isSafeInteger(size) && size >= 0);
  const base = prefix(delivery.ref);
  const whole = createHash("sha256");
  let buffer = new Uint8Array(Math.min(size, blockSize)), total = 0, used = 0;
  const raw = [];
  for await (const chunk of stream) {
    valid(chunk instanceof Uint8Array && total + chunk.length <= size);
    whole.update(chunk);
    for (let offset = 0; offset < chunk.length;) {
      const n = Math.min(chunk.length - offset, buffer.length - used);
      buffer.set(chunk.subarray(offset, offset + n), used);
      used += n;
      offset += n;
      total += n;
      if (used === buffer.length) {
        raw.push(await preserve(stores, base + "raw/" + raw.length, buffer));
        if (total < size) buffer = new Uint8Array(Math.min(size - total, blockSize));
        used = 0;
      }
    }
  }
  valid(total === size && !used);
  if (!size) raw.push(await preserve(stores, base + "raw/0", buffer));
  const extracted = size <= blockSize ? documents(buffer) : { parts: [], complete: false };
  const parts = [];
  for (const bytes of extracted.parts)
    parts.push(await preserve(stores, base + "parts/v1/" + parts.length, bytes));
  const evidence = { version: 1, ...delivery, size, digest: whole.digest("hex"), raw,
    extraction: extracted.complete ? "complete" : "manual", parts };
  // A restored journal observes old UIDs at a different time. Use the
  // original time and reset marker only if every other byte still matches.
  for (const bucket of stores) {
    const prior = await bucket.get(base + "manifest/v1");
    if (!prior) continue;
    valid(prior.size <= blockSize);
    const saved = JSON.parse(new TextDecoder().decode(await prior.arrayBuffer()));
    valid(Number.isSafeInteger(saved.at) && saved.at >= 0 && saved.at <= Date.now() &&
      typeof saved.ambiguous === "boolean");
    evidence.at = saved.at;
    evidence.ambiguous = saved.ambiguous;
    break;
  }
  const manifest = encode.encode(JSON.stringify(evidence));
  valid(manifest.length <= blockSize);
  const proof = await preserve(stores, base + "manifest/v1", manifest);
  return { ...proof, at: evidence.at, ambiguous: evidence.ambiguous, extraction: evidence.extraction, bytes: size, parts: parts.length };
}

// The trusted reviewer service supplies the authority and an append-only audit.
// The caller selects only a delivery and optionally a numbered opaque part.
export async function evidenceStream(bucket, row, part, authorize, audit) {
  const allowed = () => valid(authorize(row.ref) === true);
  allowed();
  const base = prefix(row.ref);
  const serialized = await checked(bucket, base + "manifest/v1", row);
  const info = JSON.parse(new TextDecoder().decode(serialized));
  valid(info.version === 1 && info.ref === row.ref && info.at === row.at);
  const original = part === null;
  valid(original || (Number.isSafeInteger(part) && part >= 0 && part < info.parts.length));
  const blocks = original ? info.raw : [info.parts[part]];
  const expected = original ? info : info.parts[part];
  allowed();
  valid(await audit(row.ref, part) === true);
  allowed();
  const whole = createHash("sha256");
  let i = 0, total = 0;
  const body = new ReadableStream({
    async pull(controller) {
      allowed();
      const path = original ? "raw/" + i : "parts/v1/" + part;
      const bytes = await checked(bucket, base + path, blocks[i++]);
      whole.update(bytes);
      total += bytes.length;
      allowed();
      if (i === blocks.length) valid(total === expected.size && whole.digest("hex") === expected.digest);
      if (bytes.length) controller.enqueue(bytes);
      if (i === blocks.length) controller.close();
    },
  }, { highWaterMark: 0 });
  return new Response(body, { headers: {
    "Content-Type": "application/octet-stream", "Content-Disposition": "attachment",
    "Content-Length": String(expected.size), "X-Content-Type-Options": "nosniff",
    "Content-Security-Policy": "default-src 'none'", "Cache-Control": "private, no-store",
  } });
}

// Disaster recovery from the independent archive. The operator must pin
// the manifest digest from the restricted recovery inventory. This path
// needs neither a readable spool nor a second MIME extraction.
export async function restoreEvidence(stores, { ref, digest }, verify) {
  const base = prefix(ref);
  const backup = stores[1];
  const key = base + "manifest/v1";
  const head = await backup.head(key);
  valid(head && head.size <= blockSize);
  const serialized = await checked(backup, key, { size: head.size, digest });
  const info = JSON.parse(new TextDecoder("utf-8", {fatal:true}).decode(serialized));
  valid(info.version === 1 && info.ref === ref && Number.isSafeInteger(info.at) &&
    info.at >= 0 && info.at <= Date.now() && typeof info.ambiguous === "boolean" &&
    ["complete","manual"].includes(info.extraction) && Array.isArray(info.parts) &&
    info.parts.length <= 32 && Array.isArray(info.raw) && info.raw.length && verify(info));
  const transfer = async (name, proof) => {
    const bytes = await checked(backup, base + name, proof);
    await preserve(stores, base + name, bytes);
    return bytes;
  };
  const whole = createHash("sha256");
  let total = 0;
  for (const [index, proof] of info.raw.entries()) {
    const bytes = await transfer("raw/" + index, proof);
    whole.update(bytes);
    total += bytes.length;
  }
  valid(total === info.size && whole.digest("hex") === info.digest);
  for (const [index, proof] of info.parts.entries()) await transfer("parts/v1/" + index, proof);
  const manifest = await preserve(stores, key, serialized);
  return { ...manifest, at: info.at, ambiguous: info.ambiguous, extraction: info.extraction,
    bytes: info.size, parts: info.parts.length, folder: info.folder, uid: info.uid, validity: info.validity };
}
