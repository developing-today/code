import { FailClosed, parseJurisdiction, type R2BucketLike, type Jurisdiction } from "./routing.ts";
import { parseContentId } from "./references.ts";

/** World-owned bytes use their own R2 bindings, separate from user blobs. */
export const WORLD_BLOBS_BINDING_FOR_JURISDICTION = {
  us: "WORLD_BLOBS_US",
  eu: "WORLD_BLOBS_EU",
  fedramp: "WORLD_BLOBS_FEDRAMP",
} as const satisfies Record<Jurisdiction, string>;

export interface WorldBlobBucket extends R2BucketLike {
  list(options: { prefix: string; cursor?: string }): Promise<{
    objects: { key: string }[];
    truncated: boolean;
    cursor?: string;
  }>;
}

export interface WorldBlobsEnv {
  WORLD_BLOBS_US?: WorldBlobBucket;
  WORLD_BLOBS_EU?: WorldBlobBucket;
  WORLD_BLOBS_FEDRAMP?: WorldBlobBucket;
}

/** The immutable stored world identity; never pass a requester's jurisdiction. */
export interface WorldBlobOwner {
  jurisdiction: string | null;
  /** The validated world name from the partition-local world catalog. */
  name: string;
}

export interface WorldBlobReadCapability {
  jurisdiction: Jurisdiction;
  worldName: string;
  contentId: string;
  operation: "read";
  expiresAt: string;
  mac: string;
}

const WORLD_BLOB_CAPABILITY_VERSION = "world-blob-cap/v1";
const WORLD_NAME_RE = /^[a-z0-9_-]{1,64}$/;

function worldName(raw: string): string {
  if (typeof raw !== "string" || !WORLD_NAME_RE.test(raw)) {
    throw new FailClosed(400, "invalid_world_name", "world name is invalid; failing closed");
  }
  return raw;
}

/** A stable R2 object key scoped by the stored world partition and name. */
export function worldBlobObjectKey(world: WorldBlobOwner, contentId: string): string {
  const jurisdiction = parseJurisdiction(world.jurisdiction);
  const name = worldName(world.name);
  const content = parseContentId(contentId);
  return `worlds/${jurisdiction}/${name}/${content}`;
}

function capabilityBinding(cap: Omit<WorldBlobReadCapability, "mac">): string {
  return [
    WORLD_BLOB_CAPABILITY_VERSION,
    cap.operation,
    cap.jurisdiction,
    cap.worldName,
    cap.contentId,
    cap.expiresAt,
  ].join("|");
}

async function capabilityMac(key: Uint8Array, binding: string): Promise<string> {
  const cryptoKey = await crypto.subtle.importKey(
    "raw",
    key as BufferSource,
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const signature = await crypto.subtle.sign("HMAC", cryptoKey, new TextEncoder().encode(binding) as BufferSource);
  return Array.from(new Uint8Array(signature), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Mint after the world-reference authorization check has granted access. */
export async function mintWorldBlobReadCapability(
  key: Uint8Array,
  world: WorldBlobOwner,
  contentId: string,
  expiresAt: string,
): Promise<WorldBlobReadCapability> {
  if (!(key instanceof Uint8Array) || key.byteLength < 32) {
    throw new FailClosed(500, "world_blob_capability_unavailable", "world blob capability key is not configured");
  }
  const jurisdiction = parseJurisdiction(world.jurisdiction);
  const unsigned = {
    jurisdiction,
    worldName: worldName(world.name),
    contentId: parseContentId(contentId),
    operation: "read" as const,
    expiresAt,
  };
  if (Number.isNaN(Date.parse(expiresAt))) {
    throw new FailClosed(400, "invalid_capability_expiry", "capability expiry is not parseable");
  }
  return { ...unsigned, mac: await capabilityMac(key, capabilityBinding(unsigned)) };
}

/** Refuse foreign or expired grants before a caller obtains an R2 key. */
export async function verifyWorldBlobReadCapability(
  key: Uint8Array,
  world: WorldBlobOwner,
  contentId: string,
  capability: WorldBlobReadCapability,
  now: string,
): Promise<void> {
  const jurisdiction = parseJurisdiction(world.jurisdiction);
  const name = worldName(world.name);
  const content = parseContentId(contentId);
  if (capability.operation !== "read") {
    throw new FailClosed(403, "capability_wrong_operation", "world blob capability does not grant read");
  }
  if (capability.jurisdiction !== jurisdiction || capability.worldName !== name) {
    throw new FailClosed(403, "capability_wrong_world", "world blob capability is for a different world");
  }
  if (capability.contentId !== content) {
    throw new FailClosed(403, "capability_wrong_object", "world blob capability is for a different object");
  }
  const expiresMs = Date.parse(capability.expiresAt);
  const nowMs = Date.parse(now);
  if (Number.isNaN(expiresMs) || Number.isNaN(nowMs)) {
    throw new FailClosed(400, "capability_bad_time", "world blob capability time is not parseable");
  }
  if (nowMs >= expiresMs) {
    throw new FailClosed(401, "capability_expired", "world blob capability has expired");
  }
  if (!(key instanceof Uint8Array) || key.byteLength < 32) {
    throw new FailClosed(500, "world_blob_capability_unavailable", "world blob capability key is not configured");
  }
  const { mac, ...unsigned } = capability;
  const expected = await capabilityMac(key, capabilityBinding(unsigned));
  if (typeof mac !== "string" || mac.length !== expected.length || !timingSafeEqual(mac, expected)) {
    throw new FailClosed(401, "capability_bad_mac", "world blob capability MAC does not verify");
  }
}

function timingSafeEqual(left: string, right: string): boolean {
  let difference = 0;
  for (let i = 0; i < left.length; i++) difference |= left.charCodeAt(i) ^ right.charCodeAt(i);
  return difference === 0;
}

/** Select the R2 bucket for the jurisdiction recorded on the world. */
export function worldBlobsBindingFor(env: WorldBlobsEnv, world: WorldBlobOwner): WorldBlobBucket {
  const jurisdiction = parseJurisdiction(world.jurisdiction);
  const binding = WORLD_BLOBS_BINDING_FOR_JURISDICTION[jurisdiction];
  const bucket = env[binding];
  if (!bucket || typeof bucket.list !== "function") {
    throw new FailClosed(
      503,
      "world_blobs_unavailable",
      `world blob bucket binding ${binding} is not configured for jurisdiction ${jurisdiction}; failing closed`,
    );
  }
  return bucket;
}
