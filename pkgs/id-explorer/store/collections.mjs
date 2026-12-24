// Pure, strictly validated helpers for shareable ID Graph collections and
// portable local Launchpad saves. Zero DOM or CSS injection.

export const COLLECTION_SCHEMA = "id.store.collection/v1";
export const PORTABLE_SAVES_SCHEMA = "id.store.portable-saves/v1";
export const COLLECTIONS_STORAGE_KEY = "id.launchpad.collections.v1";
export const MAX_COLLECTION_ITEMS = 64;
export const MAX_COLLECTIONS = 32;
export const MAX_RECENT_IDS = 32;
export const MAX_TITLE_LENGTH = 80;
export const MAX_DESCRIPTION_LENGTH = 280;
export const MAX_FRAGMENT_BYTES = 16384;

export const POOL_EXCLUDED_IDS = Object.freeze([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);

const POOL_EXCLUDED_SET = new Set(POOL_EXCLUDED_IDS);
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const SAFE_ID_RE = /^[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?$/i;
const SAFE_OWNER_RE = /^(?:u-[0-9a-f]{16,64}|g-[a-z0-9_-]{1,48}|local|id)$/i;
const BASE64URL_RE = /^[A-Za-z0-9_-]+$/;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;
const ALLOWED_COLLECTION_KEYS = new Set([
  "schema",
  "id",
  "title",
  "description",
  "items",
  "owner",
  "createdAt",
  "updatedAt",
]);
const ALLOWED_PORTABLE_KEYS = new Set([
  "schema",
  "exportedAt",
  "collections",
  "recentIds",
]);

function isPlainObject(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function assertNoPoisonKeys(obj, label) {
  if (!isPlainObject(obj)) throw new TypeError(`${label} must be a plain object`);
  for (const key of Object.getOwnPropertyNames(obj)) {
    if (FORBIDDEN_KEYS.has(key)) {
      throw new RangeError(`Forbidden key "${key}" in ${label}`);
    }
  }
}

function assertAllowedKeys(obj, allowed, label) {
  assertNoPoisonKeys(obj, label);
  for (const key of Object.keys(obj)) {
    if (!allowed.has(key)) {
      throw new RangeError(`Unexpected key "${key}" in ${label}`);
    }
  }
}

function assertSafeGraphId(raw, label, { allowPool = false } = {}) {
  if (typeof raw !== "string") throw new TypeError(`${label} must be a string`);
  const id = raw.trim();
  if (!id || id !== raw || id.length > 64) {
    throw new RangeError(`Invalid ${label}`);
  }
  const lower = id.toLowerCase();
  if (FORBIDDEN_KEYS.has(lower)) {
    throw new RangeError(`Forbidden ${label}: ${id}`);
  }
  if (!SAFE_ID_RE.test(id) || id.includes("..") || id.includes("--")) {
    throw new RangeError(`Malformed ${label}: ${id}`);
  }
  if (!allowPool && POOL_EXCLUDED_SET.has(lower)) {
    throw new RangeError(`Excluded pool ID in ${label}: ${id}`);
  }
  return id;
}

function assertBoundedText(raw, maxLen, label, { required = false } = {}) {
  if (raw === undefined || raw === null) {
    if (required) throw new RangeError(`${label} is required`);
    return "";
  }
  if (typeof raw !== "string") throw new TypeError(`${label} must be a string`);
  if (CONTROL_CHAR_RE.test(raw)) throw new RangeError(`${label} contains control characters`);
  const text = raw.trim();
  if (required && !text) throw new RangeError(`${label} is required`);
  if (text.length > maxLen) throw new RangeError(`${label} exceeds ${maxLen} characters`);
  return text;
}

function assertSafeOwner(raw) {
  if (raw === undefined || raw === null || raw === "") return null;
  if (typeof raw !== "string") throw new TypeError("owner must be a string or null");
  const owner = raw.trim();
  if (!owner || owner !== raw || owner.length > 68) throw new RangeError("Invalid owner");
  if (FORBIDDEN_KEYS.has(owner.toLowerCase()) || !SAFE_OWNER_RE.test(owner)) {
    throw new RangeError("Invalid owner");
  }
  return owner;
}

function assertTimestamp(raw, fallback) {
  if (raw === undefined || raw === null) return fallback;
  if (!Number.isSafeInteger(raw) || raw < 0) throw new RangeError("Invalid timestamp");
  return raw;
}

function dedupeValidatedIds(items, maxItems, label) {
  if (!Array.isArray(items)) throw new TypeError(`${label} must be an array`);
  if (items.length > maxItems) throw new RangeError(`${label} exceeds ${maxItems} items`);
  const out = [];
  const seen = new Set();
  for (const entry of items) {
    const clean = assertSafeGraphId(entry, label);
    const key = clean.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(clean);
  }
  return out;
}

function defaultCollectionId(title) {
  const slug = String(title || "collection")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .replace(/-{2,}/g, "-")
    .slice(0, 28) || "set";
  const rand = typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
    ? crypto.randomUUID().slice(0, 8)
    : Math.floor(Math.random() * 0xffffffff).toString(16).padStart(8, "0");
  return `col-${slug}-${rand}`;
}

function encodeBase64Url(str) {
  const bytes = new TextEncoder().encode(str);
  if (bytes.byteLength > MAX_FRAGMENT_BYTES) {
    throw new RangeError(`Collection exceeds ${MAX_FRAGMENT_BYTES} bytes`);
  }
  let binary = "";
  for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function decodeBase64Url(raw) {
  if (typeof raw !== "string" || !raw || raw.length > Math.ceil((MAX_FRAGMENT_BYTES * 4) / 3) + 4) {
    throw new RangeError("Invalid collection share fragment");
  }
  if (!BASE64URL_RE.test(raw)) {
    throw new RangeError("Invalid base64url encoding in share fragment");
  }
  const padded = raw.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (raw.length % 4)) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  if (bytes.byteLength > MAX_FRAGMENT_BYTES) {
    throw new RangeError(`Collection exceeds ${MAX_FRAGMENT_BYTES} bytes`);
  }
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

function parseJsonStrict(raw, label) {
  if (typeof raw !== "string") throw new TypeError(`${label} must be a JSON string`);
  if (raw.length > MAX_FRAGMENT_BYTES * MAX_COLLECTIONS) {
    throw new RangeError(`${label} exceeds size limit`);
  }
  const parsed = JSON.parse(raw, (key, value) => {
    if (FORBIDDEN_KEYS.has(key)) {
      throw new RangeError(`Forbidden key "${key}" in ${label}`);
    }
    return value;
  });
  return parsed;
}

export function createCollection({
  id,
  title,
  description = "",
  items = [],
  owner = null,
  createdAt,
  updatedAt,
} = {}) {
  const cleanTitle = assertBoundedText(title, MAX_TITLE_LENGTH, "title", { required: true });
  const cleanDesc = assertBoundedText(description, MAX_DESCRIPTION_LENGTH, "description");
  const cleanId = id === undefined || id === null || id === ""
    ? defaultCollectionId(cleanTitle)
    : assertSafeGraphId(id, "id");
  const cleanOwner = assertSafeOwner(owner);
  const cleanItems = dedupeValidatedIds(items, MAX_COLLECTION_ITEMS, "items");
  const now = Date.now();
  const cAt = assertTimestamp(createdAt, now);
  const uAt = assertTimestamp(updatedAt, cAt);
  return {
    schema: COLLECTION_SCHEMA,
    id: cleanId,
    title: cleanTitle,
    description: cleanDesc,
    items: cleanItems,
    owner: cleanOwner,
    createdAt: cAt,
    updatedAt: uAt,
  };
}

export function decodeCollectionObject(obj) {
  assertAllowedKeys(obj, ALLOWED_COLLECTION_KEYS, "collection");
  if (obj.schema !== COLLECTION_SCHEMA) {
    throw new RangeError(`Unsupported collection schema: ${String(obj.schema)}`);
  }
  return createCollection({
    id: obj.id,
    title: obj.title,
    description: obj.description ?? "",
    items: obj.items ?? [],
    owner: obj.owner ?? null,
    createdAt: obj.createdAt,
    updatedAt: obj.updatedAt,
  });
}

export function encodeCollectionObject(collection) {
  const valid = decodeCollectionObject(collection);
  return {
    schema: COLLECTION_SCHEMA,
    id: valid.id,
    title: valid.title,
    description: valid.description,
    items: [...valid.items],
    owner: valid.owner,
    createdAt: valid.createdAt,
    updatedAt: valid.updatedAt,
  };
}

export function addToCollection(collection, itemId) {
  const valid = decodeCollectionObject(collection);
  const cleanItem = assertSafeGraphId(itemId, "itemId");
  const lower = cleanItem.toLowerCase();
  if (valid.items.some(existing => existing.toLowerCase() === lower)) {
    return { ...valid, items: [...valid.items] };
  }
  if (valid.items.length >= MAX_COLLECTION_ITEMS) {
    throw new RangeError(`Collection cannot exceed ${MAX_COLLECTION_ITEMS} items`);
  }
  return {
    ...valid,
    items: [...valid.items, cleanItem],
    updatedAt: Date.now(),
  };
}

export function removeFromCollection(collection, itemId) {
  const valid = decodeCollectionObject(collection);
  const cleanItem = assertSafeGraphId(itemId, "itemId", { allowPool: true });
  const lower = cleanItem.toLowerCase();
  const next = valid.items.filter(existing => existing.toLowerCase() !== lower);
  return {
    ...valid,
    items: next,
    updatedAt: next.length === valid.items.length ? valid.updatedAt : Date.now(),
  };
}

export function encodeCollectionShareFragment(collection) {
  const encoded = encodeCollectionObject(collection);
  return "#collection=" + encodeBase64Url(JSON.stringify(encoded));
}

export function decodeCollectionShareFragment(hash) {
  if (typeof hash !== "string") throw new TypeError("Share fragment must be a string");
  let token = hash.trim();
  const marker = token.indexOf("#collection=");
  if (marker >= 0) token = token.slice(marker + "#collection=".length);
  else if (token.startsWith("collection=")) token = token.slice("collection=".length);
  else if (token.startsWith("#")) token = token.slice(1);
  if (!token) throw new RangeError("Empty collection share fragment");
  const json = decodeBase64Url(token);
  const parsed = parseJsonStrict(json, "collection fragment");
  return decodeCollectionObject(parsed);
}

export function exportPortableSaves({ collections = [], recentIds = [] } = {}) {
  if (!Array.isArray(collections)) throw new TypeError("collections must be an array");
  if (collections.length > MAX_COLLECTIONS) {
    throw new RangeError(`Portable saves cannot exceed ${MAX_COLLECTIONS} collections`);
  }
  const encodedCollections = [];
  const seenCollectionIds = new Set();
  for (const col of collections) {
    const valid = encodeCollectionObject(col);
    const key = valid.id.toLowerCase();
    if (seenCollectionIds.has(key)) continue;
    seenCollectionIds.add(key);
    encodedCollections.push(valid);
  }
  const cleanRecent = dedupeValidatedIds(recentIds, MAX_RECENT_IDS, "recentIds");
  return {
    schema: PORTABLE_SAVES_SCHEMA,
    exportedAt: Date.now(),
    collections: encodedCollections,
    recentIds: cleanRecent,
  };
}

export function importPortableSaves(raw) {
  const obj = typeof raw === "string" ? parseJsonStrict(raw, "portable saves") : raw;
  assertAllowedKeys(obj, ALLOWED_PORTABLE_KEYS, "portable saves");
  if (obj.schema !== PORTABLE_SAVES_SCHEMA) {
    throw new RangeError(`Unsupported portable saves schema: ${String(obj.schema)}`);
  }
  const exportedAt = assertTimestamp(obj.exportedAt, Date.now());
  const rawCollections = obj.collections ?? [];
  if (!Array.isArray(rawCollections)) throw new TypeError("collections must be an array");
  if (rawCollections.length > MAX_COLLECTIONS) {
    throw new RangeError(`Portable saves cannot exceed ${MAX_COLLECTIONS} collections`);
  }
  const collections = [];
  const seenIds = new Set();
  for (const col of rawCollections) {
    const valid = decodeCollectionObject(col);
    const key = valid.id.toLowerCase();
    if (seenIds.has(key)) continue;
    seenIds.add(key);
    collections.push(valid);
  }
  const recentIds = dedupeValidatedIds(obj.recentIds ?? [], MAX_RECENT_IDS, "recentIds");
  return {
    schema: PORTABLE_SAVES_SCHEMA,
    exportedAt,
    collections,
    recentIds,
  };
}
