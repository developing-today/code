// Google service-account auth for drive-door: mint a Drive access
// token from the service account's JSON key without any Google
// client library — build the RS256 JWT by hand, sign it with
// WebCrypto, and exchange it at the OAuth2 token endpoint.
//
// The key arrives as the Worker secret GOOGLE_SA_KEY_JSON (the whole
// downloaded key file, as JSON text). It is never in this repo and
// never logged; only the SA's client_email is ever named, in error
// messages. The scope is drive.readonly — the door cannot write to
// Drive even if a caller asks, and the SA's only grant is Viewer on
// the four exchange roots (see src/index.ts ROOTS).
//
// Tokens are cached per isolate until shortly before expiry; a
// failed exchange is never cached, so the next request retries.

export const DRIVE_READONLY_SCOPE = "https://www.googleapis.com/auth/drive.readonly";
const TOKEN_URL = "https://oauth2.googleapis.com/token";
const GRANT_TYPE = "urn:ietf:params:oauth:grant-type:jwt-bearer";
/** Refresh this long before the stated expiry. */
const EXPIRY_MARGIN_MS = 60_000;

export interface ServiceAccountKey {
  client_email: string;
  private_key: string;
}

export class GoogleAuthError extends Error {
  readonly stage: "key-parse" | "key-import" | "token-exchange";
  constructor(stage: GoogleAuthError["stage"], message: string) {
    super(message);
    this.stage = stage;
  }
}

/** Parse the GOOGLE_SA_KEY_JSON secret text. Throws GoogleAuthError. */
export function parseServiceAccountKey(json: string): ServiceAccountKey {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    throw new GoogleAuthError("key-parse", "GOOGLE_SA_KEY_JSON is not valid JSON");
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new GoogleAuthError("key-parse", "GOOGLE_SA_KEY_JSON is not a JSON object");
  }
  const v = value as { client_email?: unknown; private_key?: unknown };
  if (typeof v.client_email !== "string" || v.client_email === "") {
    throw new GoogleAuthError("key-parse", "GOOGLE_SA_KEY_JSON has no client_email");
  }
  if (typeof v.private_key !== "string" || !v.private_key.includes("PRIVATE KEY")) {
    throw new GoogleAuthError("key-parse", "GOOGLE_SA_KEY_JSON has no PEM private_key");
  }
  return { client_email: v.client_email, private_key: v.private_key };
}

function base64UrlEncode(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function base64UrlEncodeText(text: string): string {
  return base64UrlEncode(new TextEncoder().encode(text));
}

function pemToDer(pem: string): Uint8Array {
  const body = pem
    .replace(/-----BEGIN [^-]+-----/, "")
    .replace(/-----END [^-]+-----/, "")
    .replace(/\s+/g, "");
  const bin = atob(body);
  const der = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) der[i] = bin.charCodeAt(i);
  return der;
}

async function importSigningKey(key: ServiceAccountKey): Promise<CryptoKey> {
  try {
    return await crypto.subtle.importKey(
      "pkcs8",
      pemToDer(key.private_key) as BufferSource,
      { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
      false,
      ["sign"],
    );
  } catch (e) {
    throw new GoogleAuthError(
      "key-import",
      `could not import the SA private key: ${String((e as Error)?.message ?? e).slice(0, 120)}`,
    );
  }
}

/** Build and sign the JWT assertion for the token exchange. */
export async function buildAssertion(
  key: ServiceAccountKey,
  signingKey: CryptoKey,
  nowSeconds: number,
): Promise<string> {
  const header = base64UrlEncodeText(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const claims = base64UrlEncodeText(
    JSON.stringify({
      iss: key.client_email,
      scope: DRIVE_READONLY_SCOPE,
      aud: TOKEN_URL,
      iat: nowSeconds,
      exp: nowSeconds + 3600,
    }),
  );
  const signingInput = `${header}.${claims}`;
  const signature = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", signingKey, new TextEncoder().encode(signingInput));
  return `${signingInput}.${base64UrlEncode(new Uint8Array(signature))}`;
}

interface CachedToken {
  email: string;
  token: string;
  expiresAtMs: number;
}

let cached: CachedToken | null = null;

/** Test seam: forget the per-isolate token cache. */
export function resetTokenCache(): void {
  cached = null;
}

/**
 * An access token for the service account, from cache when fresh.
 * Throws GoogleAuthError on any failure; failures are not cached.
 */
export async function accessToken(
  key: ServiceAccountKey,
  fetchFn: typeof fetch = fetch,
  nowMs: number = Date.now(),
): Promise<string> {
  if (cached && cached.email === key.client_email && cached.expiresAtMs - EXPIRY_MARGIN_MS > nowMs) {
    return cached.token;
  }
  const signingKey = await importSigningKey(key);
  const assertion = await buildAssertion(key, signingKey, Math.floor(nowMs / 1000));
  const body = new URLSearchParams({ grant_type: GRANT_TYPE, assertion });
  let res: Response;
  try {
    res = await fetchFn(TOKEN_URL, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body,
    });
  } catch (e) {
    throw new GoogleAuthError(
      "token-exchange",
      `token endpoint unreachable: ${String((e as Error)?.message ?? e).slice(0, 120)}`,
    );
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new GoogleAuthError("token-exchange", `token endpoint answered ${res.status}: ${text.slice(0, 120)}`);
  }
  const payload = (await res.json()) as { access_token?: unknown; expires_in?: unknown };
  if (typeof payload.access_token !== "string" || payload.access_token === "") {
    throw new GoogleAuthError("token-exchange", "token endpoint answer carried no access_token");
  }
  const expiresInS = typeof payload.expires_in === "number" && payload.expires_in > 0 ? payload.expires_in : 3600;
  cached = { email: key.client_email, token: payload.access_token, expiresAtMs: nowMs + expiresInS * 1000 };
  return cached.token;
}
