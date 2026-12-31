// The object key names one transfer, never a user-controlled filename. The
// same transaction that activates a release retires its former object.
import { Catalog } from "./catalog.mjs";

const MiB = 1048576;
export const MAX_PACKAGE = 64 * MiB;
const TTL = 30 * 60_000;
const READY_TTL = 2 * 60_000;
const objectKey = token => "launchpad/v1/" + token;
const active = new Set();

function check(ok, message, status = 400) {
  if (!ok) throw Object.assign(new Error(message), {status});
}

// Schedule before changing durable state. If a request stops midway an
// alarm will reclaim any leftover reservation or superseded object.
export async function scheduleSweep(storage) {
  if (storage.setAlarm && !(await storage.getAlarm())) {
    await storage.setAlarm(Date.now() + 60_000);
  }
}

async function discard(catalog, bucket, token) {
  if (!bucket) return;
  try {
    await bucket.delete(objectKey(token));
    catalog.rows("DELETE FROM package_objects WHERE token = ? AND phase = 'trash'", token);
  } catch {
    // Keep the tombstone and charge it to the global budget until a retry.
    console.warn("Launchpad will retry package cleanup");
  }
}

export async function collectRetired(catalog, bucket) {
  for (const { token } of catalog.rows("SELECT token FROM package_objects WHERE phase = 'trash' LIMIT 8")) {
    await discard(catalog, bucket, token);
  }
}

export async function sweepPackages(storage, bucket, now = Date.now()) {
  const catalog = new Catalog(storage.sql, []);
  // Unclaimed reservations never wrote to R2.
  catalog.rows("DELETE FROM package_objects WHERE phase = 'ready' AND expires <= ?", now);
  for (const { token } of catalog.rows(
    "SELECT token FROM package_objects WHERE phase = 'writing' AND expires <= ?", now
  )) {
    if (!active.has(token)) catalog.rows("UPDATE package_objects SET phase = 'trash' WHERE token = ?", token);
  }
  await collectRetired(catalog, bucket);
  const pending = catalog.one(`SELECT min(coalesce(expires, 0)) AS next FROM package_objects
    WHERE phase != 'live'`);
  if (pending.next != null && storage.setAlarm) {
    await storage.setAlarm(Math.max(now + 60_000, pending.next));
  }
}

export function reserve(catalog, actor, command, now = Date.now()) {
  const { listing, size, sha256 } = command;
  const { name, namespace } = catalog.checkPublisher(actor, listing);
  check(Number.isSafeInteger(size) && size > MiB && size <= MAX_PACKAGE, "Expected a file over 1 MiB and up to 64 MiB.", 413);
  check(typeof sha256 === "string" && /^[a-f0-9]{64}$/.test(sha256), "Invalid SHA-256.");
  check(new TextEncoder().encode(JSON.stringify(listing)).length <= 65536, "Manifest exceeds 64 KiB.", 413);
  const metadataJson = JSON.stringify(command);
  check(new TextEncoder().encode(metadataJson).length <= 512 * 1024, "Upload metadata exceeds 512 KiB.", 413);
  const usage = catalog.one(`SELECT coalesce(sum(size), 0) AS total,
    coalesce(sum(size) FILTER(WHERE actor = ? AND NOT
      (phase = 'live' AND namespace = ? AND name = ?)), 0) AS owned,
    count(*) FILTER(WHERE phase IN ('ready', 'writing')) AS pending,
    count(*) FILTER(WHERE actor = ? AND phase IN ('ready', 'writing')) AS mine
    FROM package_objects`, actor.id, namespace, name, actor.id);
  check(usage.mine < 4 && usage.pending < 32, "Too many simultaneous uploads.", 429);
  check(usage.owned + size <= 128 * MiB && usage.total + size <= 2048 * MiB,
    "Package storage quota reached.", 409);
  catalog.reservePublication(namespace, name, size, now);
  const upload = crypto.randomUUID();
  catalog.rows(`INSERT INTO package_objects(token, actor, namespace, name, size, phase, expires, metadata)
    VALUES (?, ?, ?, ?, ?, 'ready', ?, ?)`,
    upload, actor.id, namespace, name, size, now + READY_TTL, metadataJson);
  return { upload };
}

export async function putPackage(request, catalog, storage, actor, bucket, initial) {
  const url = new URL(request.url);
  check(!actor.guest && (actor.apiToken === true || request.headers.get("origin") === url.origin) &&
    request.headers.get("content-type") === "application/octet-stream", "Expected a signed-in same-origin upload.", 403);
  check(bucket, "Large uploads unavailable.", 503);
  const token = url.searchParams.get("upload");
  check(token && token.length === 36 && request.body, "Missing package or upload ID.");
  const command = storage.transactionSync(() => {
    const row = catalog.one(`SELECT metadata FROM package_objects
      WHERE token = ? AND actor = ? AND phase = 'ready' AND expires > ?`, token, actor.id, Date.now());
    check(row, "Invalid or expired upload.", 409);
    const c = JSON.parse(row.metadata);
    catalog.checkPublisher(actor, c.listing, token);
    check(Number(request.headers.get("content-length")) === c.size, "Unexpected package length.", 400);
    catalog.rows("UPDATE package_objects SET phase = 'writing', expires = ? WHERE token = ?", Date.now()+TTL, token);
    return c;
  });
  active.add(token);
  try {
    // R2 validates the checksum as it consumes this fixed-length stream.
    // Avoid buffering the package in either the Worker or Durable Object.
    const sha256 = Uint8Array.from(command.sha256.match(/../g), part => parseInt(part, 16)).buffer;
    let uploaded;
    try {
      uploaded = await bucket.put(objectKey(token), request.body, { sha256 });
    } catch {
      check(false, "Package upload failed. Check the file and try again.", 422);
    }
    check(uploaded?.size === command.size, "Unexpected package size.", 422);
    // Recheck grants after the asynchronous transfer and before publication.
    // A private first release also reopens its exact admitted build
    // and verifies the uploader session after R2 has consumed the body.
    if (initial?.recheck) await initial.recheck(token);
    const committed = storage.transactionSync(() => {
      const result = catalog.publish(actor, command, token, Date.now(), initial?.draft, initial?.beforeCommit);
      initial?.onPublished?.(result.id, command);
      return result;
    });
    initial?.onCommitted?.(committed, command);
    return committed;
  } catch (error) {
    catalog.rows("UPDATE package_objects SET phase = 'trash' WHERE token = ? AND phase = 'writing'", token);
    throw error;
  } finally {
    active.delete(token);
    await collectRetired(catalog, bucket);
  }
}

export async function getPackage(bucket, ref) {
  check(bucket, "Large downloads unavailable.", 503);
  const obj = await bucket.get(objectKey(ref.token));
  const hash = Array.from(new Uint8Array(obj?.checksums?.sha256), b=>b.toString(16).padStart(2,"0")).join("");
  check(obj?.body && obj.size === ref.size && ref.sha256 === hash, "Package unavailable.", 503);
  return obj.body;
}
