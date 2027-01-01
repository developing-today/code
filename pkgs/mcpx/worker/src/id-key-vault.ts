// Per-client Ed25519 key vault for ID Launchpad & ID identity operations (M3).
//
// Custody model:
//   - Each MCPX client_id gets its own real WebCrypto Ed25519 keypair,
//     auto-provisioned on first authenticated id.* / launchpad.* call.
//   - Stored in OAUTH_KV at `id_key:<client_id>` with the 32-byte Ed25519 seed
//     envelope-encrypted via AES-256-GCM using Worker secret ID_KEY_VAULT_KEK
//     (base64 32-byte key) and additionalData = UTF8(client_id) so wrapped
//     records cannot be swapped across clients.
//   - Public metadata helpers NEVER return wrapped seeds, raw seeds, PKCS#8
//     bytes, private JWKs, or Launchpad session cookies.
//   - getLaunchpadSessionCookie() is strictly server-internal for launchpad-mcp.ts
//     to attach cookies to upstream requests without exposing them to callers.

export const DEFAULT_LAUNCHPAD_ORIGIN = "https://id-launchpad.developing-today.workers.dev";
export const ID_KEY_PREFIX = "id_key:";
export const ID_SESSION_PREFIX = "id_session:";

const FETCH_TIMEOUT_MS = 8000;
const MAX_AUTH_RESPONSE_BYTES = 64 * 1024;
const MAX_CLIENT_ID_LEN = 256;
const MIN_SESSION_TTL_S = 60;
const MAX_SESSION_TTL_S = 6 * 86400; // 6 days (server cookie lifetime is 7 days)
const DEFAULT_SESSION_TTL_S = 3600;
const PUBLIC_HEX_RE = /^[0-9a-f]{64}$/u;
const PUBLIC_ID_RE = /^u-[0-9a-f]{64}$/u;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/u;

// RFC 8410 Ed25519 PKCS#8 PrivateKeyInfo prefix (16 bytes) + 32-byte seed = 48 bytes.
const ED25519_PKCS8_PREFIX = new Uint8Array([
  0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
]);

export interface IdKeyVaultEnv {
  OAUTH_KV?: KVNamespace;
  ID_KEY_VAULT_KEK?: string;
  LAUNCHPAD_ORIGIN?: string;
}

export interface StoredClientKeyRecord {
  public_id: string;
  public_hex: string;
  wrapped_seed_b64: string;
  iv_b64: string;
  key_version: 1;
  created_at: string;
  launchpad_origin: string;
}

/** Public-only identity metadata safe to return to MCP callers and PM APIs. */
export interface PublicClientIdentity {
  public_id: string;
  public_hex: string;
  key_version: number;
  created_at: string;
  launchpad_origin: string;
}

export interface SignedChallenge {
  public_id: string;
  public_hex: string;
  signature_hex: string;
  signature_b64url: string;
}

interface StoredSessionRecord {
  cookie: string;
  public_id: string;
  expires_at: number;
}

export class IdKeyVaultError extends Error {
  readonly code: string;
  readonly status: number;

  constructor(code: string, status: number, message: string) {
    super(message);
    this.name = "IdKeyVaultError";
    this.code = code;
    this.status = status;
  }
}

type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

function toHex(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i]!.toString(16).padStart(2, "0");
  }
  return out;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]!);
  }
  return btoa(binary);
}

function bytesToBase64Url(bytes: Uint8Array): string {
  return bytesToBase64(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/u, "");
}

function base64ToBytes(b64: string): Uint8Array<ArrayBuffer> {
  const normalized = b64.trim();
  if (!normalized || !/^[A-Za-z0-9+/]+={0,2}$/u.test(normalized) || normalized.length % 4 !== 0) {
    throw new IdKeyVaultError("id_vault_invalid_encoding", 500, "Invalid base64 encoding in key vault.");
  }
  const binary = atob(normalized);
  const out = new Uint8Array(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i += 1) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function utf8Bytes(text: string): Uint8Array<ArrayBuffer> {
  const encoded = new TextEncoder().encode(text);
  const out = new Uint8Array(new ArrayBuffer(encoded.byteLength));
  out.set(encoded);
  return out;
}

const FORBIDDEN_SHARED_CLIENT_IDS = new Set(["pm-managed"]);

function validateClientId(clientId: string): string {
  const trimmed = typeof clientId === "string" ? clientId.trim() : "";
  if (!trimmed || trimmed.length > MAX_CLIENT_ID_LEN || CONTROL_CHAR_RE.test(trimmed)) {
    throw new IdKeyVaultError("invalid_client_id", 400, "A valid non-empty clientId is required.");
  }
  if (FORBIDDEN_SHARED_CLIENT_IDS.has(trimmed.toLowerCase())) {
    throw new IdKeyVaultError(
      "invalid_client_id",
      400,
      'Shared sentinel clientId "pm-managed" is forbidden for per-client Ed25519 key custody.',
    );
  }
  return trimmed;
}

export function resolveLaunchpadOrigin(env: IdKeyVaultEnv, overrideOrigin?: string): string {
  const candidate =
    (typeof overrideOrigin === "string" && overrideOrigin.trim()) ||
    (typeof env.LAUNCHPAD_ORIGIN === "string" && env.LAUNCHPAD_ORIGIN.trim()) ||
    DEFAULT_LAUNCHPAD_ORIGIN;
  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
      throw new Error("unsupported protocol");
    }
    return parsed.origin;
  } catch {
    throw new IdKeyVaultError("launchpad_unconfigured", 503, "Invalid LAUNCHPAD_ORIGIN URL.");
  }
}

function requireVaultConfig(env: IdKeyVaultEnv): { kv: KVNamespace; kekB64: string } {
  const kv = env?.OAUTH_KV;
  const kekB64 = typeof env?.ID_KEY_VAULT_KEK === "string" ? env.ID_KEY_VAULT_KEK.trim() : "";
  if (!kv || !kekB64) {
    throw new IdKeyVaultError(
      "id_vault_unconfigured",
      503,
      "ID key vault requires OAUTH_KV and ID_KEY_VAULT_KEK to be configured.",
    );
  }
  return { kv, kekB64 };
}

async function importKek(kekB64: string): Promise<CryptoKey> {
  let raw: Uint8Array<ArrayBuffer>;
  try {
    raw = base64ToBytes(kekB64);
  } catch {
    throw new IdKeyVaultError("id_vault_unconfigured", 503, "ID_KEY_VAULT_KEK must be valid base64.");
  }
  if (raw.byteLength !== 32) {
    raw.fill(0);
    throw new IdKeyVaultError(
      "id_vault_unconfigured",
      503,
      "ID_KEY_VAULT_KEK must decode to exactly 32 bytes (256-bit AES key).",
    );
  }
  try {
    return await crypto.subtle.importKey("raw", raw, { name: "AES-GCM" }, false, ["encrypt", "decrypt"]);
  } finally {
    raw.fill(0);
  }
}

function extractSeedFromPkcs8(pkcs8: Uint8Array): Uint8Array<ArrayBuffer> {
  if (pkcs8.byteLength !== 48) {
    throw new IdKeyVaultError("id_vault_key_error", 500, "Unexpected Ed25519 PKCS#8 key length.");
  }
  for (let i = 0; i < ED25519_PKCS8_PREFIX.byteLength; i += 1) {
    if (pkcs8[i] !== ED25519_PKCS8_PREFIX[i]) {
      throw new IdKeyVaultError("id_vault_key_error", 500, "Unexpected Ed25519 PKCS#8 header.");
    }
  }
  const seed = new Uint8Array(new ArrayBuffer(32));
  seed.set(pkcs8.subarray(16, 48));
  return seed;
}

function buildPkcs8FromSeed(seed: Uint8Array): Uint8Array<ArrayBuffer> {
  if (seed.byteLength !== 32) {
    throw new IdKeyVaultError("id_vault_key_error", 500, "Invalid Ed25519 seed length.");
  }
  const pkcs8 = new Uint8Array(new ArrayBuffer(48));
  pkcs8.set(ED25519_PKCS8_PREFIX, 0);
  pkcs8.set(seed, 16);
  return pkcs8;
}

function toPublicIdentity(rec: StoredClientKeyRecord): PublicClientIdentity {
  return {
    public_id: rec.public_id,
    public_hex: rec.public_hex,
    key_version: rec.key_version,
    created_at: rec.created_at,
    launchpad_origin: rec.launchpad_origin,
  };
}

function isValidStoredRecord(x: unknown): x is StoredClientKeyRecord {
  if (typeof x !== "object" || x === null || Array.isArray(x)) return false;
  const r = x as Record<string, unknown>;
  return (
    typeof r.public_id === "string" &&
    PUBLIC_ID_RE.test(r.public_id) &&
    typeof r.public_hex === "string" &&
    PUBLIC_HEX_RE.test(r.public_hex) &&
    r.public_id === `u-${r.public_hex}` &&
    typeof r.wrapped_seed_b64 === "string" &&
    r.wrapped_seed_b64.length > 0 &&
    typeof r.iv_b64 === "string" &&
    r.iv_b64.length > 0 &&
    r.key_version === 1 &&
    typeof r.created_at === "string" &&
    typeof r.launchpad_origin === "string"
  );
}

async function provisionClientRecord(
  clientId: string,
  kv: KVNamespace,
  kekB64: string,
  launchpadOrigin: string,
): Promise<StoredClientKeyRecord> {
  const kek = await importKek(kekB64);
  const generated = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  if (
    typeof generated !== "object" ||
    generated === null ||
    !("publicKey" in generated) ||
    !("privateKey" in generated)
  ) {
    throw new IdKeyVaultError("id_vault_key_error", 500, "WebCrypto did not return an Ed25519 key pair.");
  }
  const keyPair = generated as CryptoKeyPair;
  const rawPub = new Uint8Array((await crypto.subtle.exportKey("raw", keyPair.publicKey)) as ArrayBuffer);
  if (rawPub.byteLength !== 32) {
    throw new IdKeyVaultError("id_vault_key_error", 500, "Unexpected Ed25519 public key length.");
  }
  const publicHex = toHex(rawPub);
  const pkcs8 = new Uint8Array((await crypto.subtle.exportKey("pkcs8", keyPair.privateKey)) as ArrayBuffer);
  let seed: Uint8Array<ArrayBuffer> | null = null;
  try {
    seed = extractSeedFromPkcs8(pkcs8);
    const iv = new Uint8Array(new ArrayBuffer(12));
    crypto.getRandomValues(iv);
    const aad = utf8Bytes(clientId);
    const wrapped = new Uint8Array(
      await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: aad }, kek, seed),
    );
    const record: StoredClientKeyRecord = {
      public_id: `u-${publicHex}`,
      public_hex: publicHex,
      wrapped_seed_b64: bytesToBase64(wrapped),
      iv_b64: bytesToBase64(iv),
      key_version: 1,
      created_at: new Date().toISOString(),
      launchpad_origin: launchpadOrigin,
    };
    await kv.put(`${ID_KEY_PREFIX}${clientId}`, JSON.stringify(record));
    return record;
  } finally {
    pkcs8.fill(0);
    seed?.fill(0);
  }
}

async function loadOrProvisionRecord(
  clientId: string,
  env: IdKeyVaultEnv,
  launchpadOrigin?: string,
): Promise<StoredClientKeyRecord> {
  const validClientId = validateClientId(clientId);
  const { kv, kekB64 } = requireVaultConfig(env);
  const origin = resolveLaunchpadOrigin(env, launchpadOrigin);
  const existing = await kv.get(`${ID_KEY_PREFIX}${validClientId}`, "json");
  if (existing !== null) {
    if (!isValidStoredRecord(existing)) {
      throw new IdKeyVaultError("id_vault_corrupt_record", 500, "Stored key record failed integrity validation.");
    }
    return existing;
  }
  return provisionClientRecord(validClientId, kv, kekB64, origin);
}

/**
 * Return the client's public Ed25519 identity metadata (`u-<64hex>`),
 * auto-provisioning an encrypted keypair in `OAUTH_KV` if absent.
 * Never returns private key material or session cookies.
 */
export async function getOrCreateClientIdentity(
  clientId: string,
  env: IdKeyVaultEnv,
  launchpadOrigin?: string,
): Promise<PublicClientIdentity> {
  const record = await loadOrProvisionRecord(clientId, env, launchpadOrigin);
  return toPublicIdentity(record);
}

/**
 * Decrypt the client's Ed25519 seed transiently in memory, sign a UTF-8
 * challenge message, zero temporary buffers, and return the signature.
 * Fails if `ID_KEY_VAULT_KEK` is wrong or `clientId` AAD mismatches.
 */
export async function signLaunchpadChallenge(
  clientId: string,
  challengeMessage: string,
  env: IdKeyVaultEnv,
): Promise<SignedChallenge> {
  const validClientId = validateClientId(clientId);
  if (typeof challengeMessage !== "string" || !challengeMessage) {
    throw new IdKeyVaultError("invalid_challenge", 400, "Challenge message must be a non-empty string.");
  }
  const { kv, kekB64 } = requireVaultConfig(env);
  const existing = await kv.get(`${ID_KEY_PREFIX}${validClientId}`, "json");
  if (!isValidStoredRecord(existing)) {
    throw new IdKeyVaultError("id_vault_key_not_found", 404, "Client Ed25519 key record not found.");
  }
  const kek = await importKek(kekB64);
  const iv = base64ToBytes(existing.iv_b64);
  const wrapped = base64ToBytes(existing.wrapped_seed_b64);
  const aad = utf8Bytes(validClientId);

  let seed: Uint8Array<ArrayBuffer> | null = null;
  let pkcs8: Uint8Array<ArrayBuffer> | null = null;
  try {
    let decrypted: ArrayBuffer;
    try {
      decrypted = await crypto.subtle.decrypt({ name: "AES-GCM", iv, additionalData: aad }, kek, wrapped);
    } catch {
      throw new IdKeyVaultError(
        "id_vault_decrypt_failed",
        403,
        "Failed to decrypt client Ed25519 key (KEK or client_id AAD mismatch).",
      );
    }
    seed = new Uint8Array(decrypted);
    pkcs8 = buildPkcs8FromSeed(seed);
    const signingKey = await crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, false, ["sign"]);
    const messageBytes = utf8Bytes(challengeMessage);
    const signatureBytes = new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, signingKey, messageBytes));
    return {
      public_id: existing.public_id,
      public_hex: existing.public_hex,
      signature_hex: toHex(signatureBytes),
      signature_b64url: bytesToBase64Url(signatureBytes),
    };
  } finally {
    seed?.fill(0);
    pkcs8?.fill(0);
  }
}

async function readBoundedJson(response: Response): Promise<Record<string, unknown>> {
  if (response.status >= 300 && response.status < 400) {
    throw new IdKeyVaultError("launchpad_auth_failed", 502, "Unexpected redirect from Launchpad auth endpoint.");
  }
  if (!response.ok || response.redirected) {
    throw new IdKeyVaultError(
      "launchpad_auth_failed",
      502,
      `Launchpad auth endpoint returned HTTP ${response.status}.`,
    );
  }
  const contentType = response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase();
  if (contentType !== "application/json" || !response.body) {
    throw new IdKeyVaultError("launchpad_auth_failed", 502, "Launchpad auth returned non-JSON response.");
  }
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > MAX_AUTH_RESPONSE_BYTES)) {
    await response.body.cancel();
    throw new IdKeyVaultError("launchpad_auth_failed", 502, "Launchpad auth response exceeded size limit.");
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let text = "";
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      size += chunk.value.byteLength;
      if (size > MAX_AUTH_RESPONSE_BYTES) {
        throw new IdKeyVaultError("launchpad_auth_failed", 502, "Launchpad auth response exceeded size limit.");
      }
      text += decoder.decode(chunk.value, { stream: true });
    }
    text += decoder.decode();
    const parsed = JSON.parse(text) as unknown;
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      throw new IdKeyVaultError("launchpad_auth_failed", 502, "Launchpad auth returned malformed JSON.");
    }
    return parsed as Record<string, unknown>;
  } catch (err) {
    void reader.cancel().catch(() => {});
    if (err instanceof IdKeyVaultError) throw err;
    throw new IdKeyVaultError("launchpad_auth_failed", 502, "Failed to parse Launchpad auth JSON.");
  } finally {
    reader.releaseLock();
  }
}

function parseLaunchpadCookie(response: Response): { cookie: string; ttlSeconds: number } | null {
  const headers = response.headers as unknown as { getSetCookie?: () => string[]; get(name: string): string | null };
  const setCookies =
    typeof headers.getSetCookie === "function"
      ? headers.getSetCookie()
      : (() => {
          const single = headers.get("set-cookie");
          return single ? [single] : [];
        })();
  for (const header of setCookies) {
    const match = /(?:^|,\s*)(__Host-launchpad=[^;\s,]+)/u.exec(header);
    if (!match) continue;
    const maxAgeMatch = /Max-Age=([0-9]+)/iu.exec(header);
    const parsedAge = maxAgeMatch ? Number(maxAgeMatch[1]) : DEFAULT_SESSION_TTL_S;
    const ttlSeconds = Number.isFinite(parsedAge)
      ? Math.max(MIN_SESSION_TTL_S, Math.min(MAX_SESSION_TTL_S, Math.floor(parsedAge)))
      : DEFAULT_SESSION_TTL_S;
    return { cookie: match[1]!, ttlSeconds };
  }
  return null;
}

/**
 * Obtain (or return cached) Launchpad `__Host-launchpad` session cookie by
 * running the Ed25519 challenge-response against `POST /try/store/auth`.
 * SERVER-INTERNAL ONLY: never return the cookie string to MCP tool callers.
 */
export async function getLaunchpadSessionCookie(
  clientId: string,
  env: IdKeyVaultEnv,
  fetchFn: FetchFn = (url, init) => fetch(url, init),
): Promise<{ cookie: string; public_id: string; origin: string }> {
  const validClientId = validateClientId(clientId);
  const { kv } = requireVaultConfig(env);
  const record = await loadOrProvisionRecord(validClientId, env);
  const origin = resolveLaunchpadOrigin(env, record.launchpad_origin);
  const cacheKey = `${ID_SESSION_PREFIX}${validClientId}`;

  const cached = await kv.get(cacheKey, "json");
  if (
    typeof cached === "object" &&
    cached !== null &&
    !Array.isArray(cached) &&
    typeof (cached as StoredSessionRecord).cookie === "string" &&
    (cached as StoredSessionRecord).public_id === record.public_id &&
    typeof (cached as StoredSessionRecord).expires_at === "number" &&
    (cached as StoredSessionRecord).expires_at > Date.now()
  ) {
    return {
      cookie: (cached as StoredSessionRecord).cookie,
      public_id: record.public_id,
      origin,
    };
  }

  const authUrl = `${origin}/try/store/auth`;
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const startRes = await fetchFn(authUrl, {
      method: "POST",
      redirect: "manual",
      headers: {
        accept: "application/json",
        "content-type": "application/json",
      },
      body: JSON.stringify({ op: "key" }),
      signal: controller.signal,
    });
    const startBody = await readBoundedJson(startRes);
    const ticket = typeof startBody.ticket === "string" ? startBody.ticket : "";
    const options =
      typeof startBody.options === "object" && startBody.options !== null && !Array.isArray(startBody.options)
        ? (startBody.options as Record<string, unknown>)
        : null;
    const challenge = options && typeof options.challenge === "string" ? options.challenge : "";
    const expectedPrefix = `ID Launchpad sign-in\n${origin}\n`;
    if (!ticket || !challenge.startsWith(expectedPrefix)) {
      throw new IdKeyVaultError(
        "launchpad_auth_failed",
        502,
        "Launchpad auth challenge did not match expected origin-bound prefix.",
      );
    }

    const signed = await signLaunchpadChallenge(validClientId, challenge, env);
    const finishRes = await fetchFn(authUrl, {
      method: "POST",
      redirect: "manual",
      headers: {
        accept: "application/json",
        "content-type": "application/json",
      },
      body: JSON.stringify({
        op: "finish",
        ticket,
        response: { id: signed.public_hex, signature: signed.signature_hex },
      }),
      signal: controller.signal,
    });
    if (finishRes.status >= 300 && finishRes.status < 400) {
      throw new IdKeyVaultError("launchpad_auth_failed", 502, "Unexpected redirect completing Launchpad auth.");
    }
    if (!finishRes.ok || finishRes.redirected) {
      throw new IdKeyVaultError(
        "launchpad_auth_failed",
        502,
        `Launchpad auth finish returned HTTP ${finishRes.status}.`,
      );
    }
    const parsedCookie = parseLaunchpadCookie(finishRes);
    if (!parsedCookie) {
      throw new IdKeyVaultError(
        "launchpad_auth_failed",
        502,
        "Launchpad auth finish did not issue a __Host-launchpad session cookie.",
      );
    }
    const entry: StoredSessionRecord = {
      cookie: parsedCookie.cookie,
      public_id: record.public_id,
      expires_at: Date.now() + parsedCookie.ttlSeconds * 1000,
    };
    await kv.put(cacheKey, JSON.stringify(entry), { expirationTtl: parsedCookie.ttlSeconds });
    return { cookie: entry.cookie, public_id: entry.public_id, origin };
  } catch (err) {
    if (err instanceof IdKeyVaultError) throw err;
    throw new IdKeyVaultError("launchpad_auth_failed", 502, "Launchpad challenge-response authentication failed.");
  } finally {
    clearTimeout(timeout);
  }
}

/** Verify an Ed25519 signature produced by this vault (useful for diagnostics & tests). */
export async function verifyEd25519Signature(
  publicHex: string,
  message: string,
  signatureHex: string,
): Promise<boolean> {
  if (!PUBLIC_HEX_RE.test(publicHex) || !/^[0-9a-f]{128}$/u.test(signatureHex)) return false;
  const pubBytes = new Uint8Array(new ArrayBuffer(32));
  for (let i = 0; i < 32; i += 1) {
    pubBytes[i] = parseInt(publicHex.slice(i * 2, i * 2 + 2), 16);
  }
  const sigBytes = new Uint8Array(new ArrayBuffer(64));
  for (let i = 0; i < 64; i += 1) {
    sigBytes[i] = parseInt(signatureHex.slice(i * 2, i * 2 + 2), 16);
  }
  const pubKey = await crypto.subtle.importKey("raw", pubBytes, { name: "Ed25519" }, false, ["verify"]);
  return crypto.subtle.verify({ name: "Ed25519" }, pubKey, sigBytes, utf8Bytes(message));
}

/** Redact any vault secret values (KEK, cookies, tokens) from free-form text. */
export function scrubVaultSecrets(text: string, secrets: readonly (string | undefined)[]): string {
  let out = text;
  for (const s of secrets) {
    if (s && s.length >= 6) {
      out = out.split(s).join("[REDACTED]");
    }
  }
  return out.replace(/__Host-launchpad=[^;\s,"']+/giu, "__Host-launchpad=[REDACTED]");
}
