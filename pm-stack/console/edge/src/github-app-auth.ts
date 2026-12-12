import { timed, unread } from "../../src/timed.ts";

const encoder = new TextEncoder();
// A stand-in transport or another Worker client must never inherit a token
// minted by a different transport. Weak keys also release retired clients.
const clients = new WeakMap<
  typeof fetch,
  {
    tokens: Map<string, { token: string; expiresAt: number }>;
    pending: Map<string, Promise<string>>;
  }
>();

function base64Url(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/=/g, "").replace(/\+/g, "-").replace(/\//g, "_");
}

function derLength(length: number): number[] {
  if (length < 0x80) return [length];
  const bytes: number[] = [];
  for (let value = length; value > 0; value >>= 8) bytes.unshift(value & 0xff);
  return [0x80 | bytes.length, ...bytes];
}

function pkcs1ToPkcs8(pkcs1: Uint8Array): Uint8Array {
  const algorithm = [0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00];
  const inner = [0x02, 0x01, 0x00, ...algorithm, 0x04, ...derLength(pkcs1.length), ...pkcs1];
  return new Uint8Array([0x30, ...derLength(inner.length), ...inner]);
}

function decodePrivateKey(pem: string): { der: Uint8Array; pkcs1: boolean } {
  const match = pem.trim().match(/^-----BEGIN (RSA )?PRIVATE KEY-----([\s\S]+?)-----END \1?PRIVATE KEY-----$/);
  if (!match) throw new Error("github_app_private_key_invalid_pem");
  const binary = atob(match[2].replace(/\s/g, ""));
  const der = Uint8Array.from(binary, (character) => character.charCodeAt(0));
  return { der, pkcs1: Boolean(match[1]) };
}

async function appJwt(appId: string, pem: string, now: number): Promise<string> {
  if (!/^[1-9]\d*$/.test(appId) || !Number.isSafeInteger(Number(appId))) {
    throw new Error("github_app_id_invalid");
  }
  const { der, pkcs1 } = decodePrivateKey(pem);
  const keyData = pkcs1 ? pkcs1ToPkcs8(der) : der;
  const key = await crypto.subtle.importKey(
    "pkcs8",
    keyData as BufferSource,
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const issuedAt = Math.floor(now / 1000);
  const header = base64Url(encoder.encode(JSON.stringify({ alg: "RS256", typ: "JWT" })));
  const claims = base64Url(encoder.encode(JSON.stringify({ iat: issuedAt - 60, exp: issuedAt + 540, iss: appId })));
  const unsigned = `${header}.${claims}`;
  const signature = new Uint8Array(await crypto.subtle.sign("RSASSA-PKCS1-v1_5", key, encoder.encode(unsigned)));
  return `${unsigned}.${base64Url(signature)}`;
}

/** Mint and cache an installation token, refreshing one minute before expiry. */
export async function githubAppInstallationToken(
  appId: string,
  privateKey: string,
  installationId: string,
  fetchImpl: typeof fetch = fetch,
  now: () => number = Date.now,
): Promise<string> {
  if (!appId || !privateKey || !installationId) throw new Error("github_app_credentials_incomplete");
  if (!/^[1-9]\d*$/.test(installationId) || !Number.isSafeInteger(Number(installationId))) {
    throw new Error("github_app_installation_id_invalid");
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(privateKey)));
  const fingerprint = Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join("");
  const cacheKey = `${appId}:${installationId}:${fingerprint}`;
  let cache = clients.get(fetchImpl);
  if (!cache) {
    cache = { tokens: new Map(), pending: new Map() };
    clients.set(fetchImpl, cache);
  }
  const cached = cache.tokens.get(cacheKey);
  if (cached && cached.expiresAt > now() + 60_000) return cached.token;
  const pending = cache.pending.get(cacheKey);
  if (pending) return pending;

  const request = (async () => {
    const jwt = await appJwt(appId, privateKey, now());
    const { token, expiry } = await timed(30_000, async (signal) => {
      const response = await fetchImpl(`https://api.github.com/app/installations/${installationId}/access_tokens`, {
        method: "POST",
        headers: {
          authorization: `Bearer ${jwt}`,
          accept: "application/vnd.github+json",
          "user-agent": "pm-console-edge",
        },
        signal,
      });
      if (!response.ok) {
        unread(response);
        throw new Error(`github_app_token_failed_${response.status}`);
      }
      const payload: unknown = await response.json();
      if (payload === null || typeof payload !== "object") throw new Error("github_app_token_response_invalid");
      const token = (payload as { token?: unknown }).token;
      const expiresAt = (payload as { expires_at?: unknown }).expires_at;
      const expiry = typeof expiresAt === "string" ? Date.parse(expiresAt) : NaN;
      if (typeof token !== "string" || token.length === 0 || !Number.isFinite(expiry) || expiry <= now() + 60_000) {
        throw new Error("github_app_token_response_invalid");
      }
      return { token, expiry };
    });
    cache!.tokens.set(cacheKey, { token, expiresAt: expiry });
    return token;
  })();
  cache.pending.set(cacheKey, request);
  try {
    return await request;
  } finally {
    if (cache.pending.get(cacheKey) === request) cache.pending.delete(cacheKey);
  }
}
