// Signed Worker-to-world-service identity building block (#21827).
// Not wired to any route: callers MUST authenticate and check the active
// central binding/account before minting. No request input belongs here.
import type { FrontDoorCaller } from "./front-door-auth.ts";
import { parseBindingId, parseJurisdiction } from "./routing.ts";
import { bytesToBase64Url } from "../../../hosted-primitives/src/encoding.ts";

/** Internal header the hosted Rust world-session service verifies. */
import { base64UrlToBytes } from "../../../hosted-primitives/src/encoding.ts";
export const WORLD_CALLER_CONTEXT_HEADER = "x-id-world-caller-context";

/** Lifetime of a minted world-caller-context JWS in seconds. */
export const WORLD_CALLER_CONTEXT_TTL_SECONDS = 30;

const TEXT_ENCODER = new TextEncoder();
const JWS_HEADER_B64 = bytesToBase64Url(
  TEXT_ENCODER.encode(JSON.stringify({ alg: "HS256", typ: "id-world-caller+jwt" })),
);
const MAX_CACHED_KEYS = 16;
const hmacKeyCache = new Map<string, Promise<CryptoKey>>();

function getCachedHmacKey(secretSnapshot: Uint8Array): Promise<CryptoKey> {
  const cacheKey = bytesToBase64Url(secretSnapshot);
  const existing = hmacKeyCache.get(cacheKey);
  if (existing !== undefined) {
    // Refresh recency for simple bounded LRU behavior.
    hmacKeyCache.delete(cacheKey);
    hmacKeyCache.set(cacheKey, existing);
    return existing;
  }
  const keyPromise = crypto.subtle
    .importKey("raw", new Uint8Array(secretSnapshot), { name: "HMAC", hash: "SHA-256" }, false, ["sign"])
    .catch((err) => {
      hmacKeyCache.delete(cacheKey);
      throw err;
    });
  if (hmacKeyCache.size >= MAX_CACHED_KEYS) {
    const oldest = hmacKeyCache.keys().next().value;
    if (oldest !== undefined) {
      hmacKeyCache.delete(oldest);
    }
  }
  hmacKeyCache.set(cacheKey, keyPromise);
  return keyPromise;
}

export interface WorldCallerContextConfig {
  /** Random operator-provisioned shared secret, never a caller credential. */
  secret: Uint8Array;
  issuer: string;
  audience: string;
}

/** Mint a 30-second compact JWS. Does not authorize a world capability. */
export async function mintWorldCallerContext(
  caller: FrontDoorCaller,
  config: WorldCallerContextConfig,
  nowSeconds: number,
): Promise<string> {
  if (!(config.secret instanceof Uint8Array) || config.secret.byteLength < 32) {
    throw new Error("world caller context requires a dedicated secret of at least 32 bytes");
  }
  if (
    typeof config.issuer !== "string" ||
    config.issuer.trim() === "" ||
    typeof config.audience !== "string" ||
    config.audience.trim() === ""
  ) {
    throw new Error("world caller context requires issuer and audience");
  }
  if (
    !Number.isSafeInteger(nowSeconds) ||
    nowSeconds < 0 ||
    !Number.isSafeInteger(nowSeconds + WORLD_CALLER_CONTEXT_TTL_SECONDS)
  ) {
    throw new Error("world caller context requires a safe nonnegative integer clock");
  }
  const bindingId = parseBindingId(caller.bindingId);
  const jurisdiction = parseJurisdiction(caller.jurisdiction);
  const encoder = new TextEncoder();
  const encode = (value: unknown) => bytesToBase64Url(encoder.encode(JSON.stringify(value)));
  const header = encode({ alg: "HS256", typ: "id-world-caller+jwt" });
  const payload = encode({
    iss: config.issuer,
    aud: config.audience,
    sub: bindingId,
    jurisdiction,
    iat: nowSeconds,
    exp: nowSeconds + WORLD_CALLER_CONTEXT_TTL_SECONDS,
  });
  // Copy key material before the first await; caller mutation cannot change
  // which key signs these claims. Never export or attach the secret.
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(config.secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const signingInput = `${header}.${payload}`;
  const signature = await crypto.subtle.sign("HMAC", key, encoder.encode(signingInput));
  return `${signingInput}.${bytesToBase64Url(new Uint8Array(signature))}`;
}

export interface VerifiedWorldCallerContext {
  readonly issuer: string;
  readonly audience: string;
  readonly bindingId: string;
  readonly jurisdiction: string;
  readonly issuedAtSeconds: number;
  readonly expiresAtSeconds: number;
}

const BASE64URL_SEGMENT_RE = /^[A-Za-z0-9_-]+$/;

/**
 * Verify a compact JWS produced by {@link mintWorldCallerContext}.
 * Returns the validated caller context, or `null` on any signature, format,
 * issuer/audience, or clock-window failure.
 */
export async function verifyWorldCallerContext(
  token: string,
  config: WorldCallerContextConfig,
  nowSeconds: number,
): Promise<VerifiedWorldCallerContext | null> {
  if (!(config.secret instanceof Uint8Array) || config.secret.byteLength < 32) {
    throw new Error("world caller context requires a dedicated secret of at least 32 bytes");
  }
  if (
    typeof config.issuer !== "string" ||
    config.issuer.trim() === "" ||
    typeof config.audience !== "string" ||
    config.audience.trim() === ""
  ) {
    throw new Error("world caller context requires issuer and audience");
  }
  if (!Number.isSafeInteger(nowSeconds) || nowSeconds < 0) {
    throw new Error("world caller context requires a safe nonnegative integer clock");
  }
  if (typeof token !== "string") return null;
  const parts = token.split(".");
  if (parts.length !== 3) return null;
  const [headerPart, payloadPart, sigPart] = parts;
  if (
    !BASE64URL_SEGMENT_RE.test(headerPart) ||
    !BASE64URL_SEGMENT_RE.test(payloadPart) ||
    !BASE64URL_SEGMENT_RE.test(sigPart)
  ) {
    return null;
  }

  let signatureBytes: Uint8Array;
  try {
    signatureBytes = base64UrlToBytes(sigPart);
  } catch {
    return null;
  }

  const encoder = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(config.secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const signingInput = `${headerPart}.${payloadPart}`;
  const valid = await crypto.subtle.verify("HMAC", key, new Uint8Array(signatureBytes), encoder.encode(signingInput));
  if (!valid) return null;

  const decoder = new TextDecoder();
  let header: Record<string, unknown>;
  let payload: Record<string, unknown>;
  try {
    header = JSON.parse(decoder.decode(base64UrlToBytes(headerPart))) as Record<string, unknown>;
    payload = JSON.parse(decoder.decode(base64UrlToBytes(payloadPart))) as Record<string, unknown>;
  } catch {
    return null;
  }

  if (header.alg !== "HS256" || header.typ !== "id-world-caller+jwt") return null;
  if (payload.iss !== config.issuer || payload.aud !== config.audience) return null;
  if (
    typeof payload.iat !== "number" ||
    typeof payload.exp !== "number" ||
    !Number.isSafeInteger(payload.iat) ||
    !Number.isSafeInteger(payload.exp) ||
    payload.exp <= payload.iat ||
    payload.exp - payload.iat > WORLD_CALLER_CONTEXT_TTL_SECONDS ||
    nowSeconds < payload.iat ||
    nowSeconds >= payload.exp
  ) {
    return null;
  }
  if (typeof payload.sub !== "string" || typeof payload.jurisdiction !== "string") return null;

  try {
    const bindingId = parseBindingId(payload.sub);
    const jurisdiction = parseJurisdiction(payload.jurisdiction);
    return {
      issuer: config.issuer,
      audience: config.audience,
      bindingId,
      jurisdiction,
      issuedAtSeconds: payload.iat,
      expiresAtSeconds: payload.exp,
    };
  } catch {
    return null;
  }
}
