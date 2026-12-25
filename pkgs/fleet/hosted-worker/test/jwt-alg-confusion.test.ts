// JWT algorithm-confusion negative tests (#24737, RFC 8725 §2) for
// the RP-token validator. Oracle: RFC 8725 — a verifier allowlists
// algorithms and binds each key to a single algorithm, so —
//
// - `alg: none` tokens are refused (unsigned is never valid);
// - RS256→HS256 key-type confusion is refused: a token HMAC-signed
//   with the provider's *public* key material as the HMAC secret
//   never verifies (the JWKS is public — anyone can mint it);
// - nested JWS/JWE layers are refused: a five-segment compact JWE,
//   or a JWE header (`alg: RSA-OAEP`, `enc: …`), is never unwrapped
//   implicitly by this validator.
//
// A positive control (a genuine RS256 token verifies) proves the
// refusals are properties of the attack shapes, not of the harness.
// Self-contained: own keypair + injected JWKS fetcher, no network.

import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/errors.ts";
import { validateRpToken, type Jwks, type RpValidationConfig } from "../src/jwt.ts";

const ISSUER = "https://sso.devtoday.test";
const AUDIENCE = "fleet-hosted";
const KID = "test-key-1";

function b64urlEncode(data: string | Uint8Array): string {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

const keyPair = await crypto.subtle.generateKey(
  {
    name: "RSASSA-PKCS1-v1_5",
    modulusLength: 2048,
    publicExponent: new Uint8Array([1, 0, 1]),
    hash: "SHA-256",
  },
  true,
  ["sign", "verify"],
);
const publicJwk = await crypto.subtle.exportKey("jwk", keyPair.publicKey);
const jwks: Jwks = { keys: [{ ...publicJwk, kid: KID, alg: "RS256" }] };
const fetcher = async () => jwks;
const cfg: RpValidationConfig = { issuer: ISSUER, audience: AUDIENCE, jwksUri: "https://sso.devtoday.test/jwks" };

function validPayload(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  const now = Math.floor(Date.now() / 1000);
  return { iss: ISSUER, aud: AUDIENCE, sub: "user-sub-1", iat: now, exp: now + 3600, roles: ["owner"], ...overrides };
}

function rawToken(
  header: Record<string, unknown>,
  payload: Record<string, unknown>,
  signature: Uint8Array | string,
): string {
  const input = `${b64urlEncode(JSON.stringify(header))}.${b64urlEncode(JSON.stringify(payload))}`;
  return `${input}.${typeof signature === "string" ? signature : b64urlEncode(signature)}`;
}

async function rs256Token(payload: Record<string, unknown>): Promise<string> {
  const input = `${b64urlEncode(JSON.stringify({ alg: "RS256", typ: "JWT", kid: KID }))}.${b64urlEncode(JSON.stringify(payload))}`;
  const sig = new Uint8Array(
    await crypto.subtle.sign("RSASSA-PKCS1-v1_5", keyPair.privateKey, new TextEncoder().encode(input)),
  );
  return `${input}.${b64urlEncode(sig)}`;
}

async function refusal(promise: Promise<unknown>): Promise<FailClosed> {
  try {
    await promise;
  } catch (e) {
    assert.ok(e instanceof FailClosed, `expected FailClosed, got ${String(e)}`);
    return e;
  }
  assert.fail("expected the token to be refused");
}

test("positive control: a genuine RS256 token validates", async () => {
  const claims = await validateRpToken(await rs256Token(validPayload()), cfg, fetcher);
  assert.equal(claims.subject, "user-sub-1");
});

test("alg=none tokens are refused", async () => {
  // Canonical unsigned shape: empty signature segment.
  const unsigned = rawToken({ alg: "none", typ: "JWT", kid: KID }, validPayload(), "");
  const e1 = await refusal(validateRpToken(unsigned, cfg, fetcher));
  assert.equal(e1.status, 401);
  // Same header with a junk signature segment attached.
  const junkSig = rawToken({ alg: "none", typ: "JWT", kid: KID }, validPayload(), b64urlEncode("not-a-signature"));
  const e2 = await refusal(validateRpToken(junkSig, cfg, fetcher));
  assert.equal(e2.status, 401);
  assert.equal(e2.code, "invalid_token");
});

test("RS256→HS256 confusion: an HMAC token keyed with the public key is refused", async () => {
  // The attacker knows everything the JWKS publishes. The classic
  // confusion attack uses that public material as an HMAC secret.
  const secret = new TextEncoder().encode(JSON.stringify(publicJwk));
  const hmacKey = await crypto.subtle.importKey("raw", secret, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const input = `${b64urlEncode(JSON.stringify({ alg: "HS256", typ: "JWT", kid: KID }))}.${b64urlEncode(JSON.stringify(validPayload()))}`;
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", hmacKey, new TextEncoder().encode(input)));
  const e = await refusal(validateRpToken(`${input}.${b64urlEncode(mac)}`, cfg, fetcher));
  assert.equal(e.status, 401);
  assert.equal(e.code, "invalid_token");
});

test("nested JWE layers are refused, never unwrapped", async () => {
  // Five-segment compact JWE carrying a nested JWT.
  const jweHeader = b64urlEncode(JSON.stringify({ alg: "RSA-OAEP", enc: "A256GCM", kid: KID, cty: "JWT" }));
  const inner = await rs256Token(validPayload());
  const nested = [
    jweHeader,
    b64urlEncode("encrypted-key"),
    b64urlEncode("iv"),
    b64urlEncode(inner),
    b64urlEncode("tag"),
  ].join(".");
  const e1 = await refusal(validateRpToken(nested, cfg, fetcher));
  assert.equal(e1.status, 401);
  // A three-segment token carrying a JWE header is refused at the
  // algorithm allowlist.
  const jweShaped = rawToken({ alg: "RSA-OAEP", enc: "A256GCM", kid: KID }, validPayload(), b64urlEncode("junk"));
  const e2 = await refusal(validateRpToken(jweShaped, cfg, fetcher));
  assert.equal(e2.status, 401);
  assert.equal(e2.code, "invalid_token");
});
