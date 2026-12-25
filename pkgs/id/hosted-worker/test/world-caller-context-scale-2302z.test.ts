// Scale, cryptographic verification, and boundary tests for world-caller-context JWS minting
// (Refs #21827, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  mintWorldCallerContext,
  WORLD_CALLER_CONTEXT_HEADER,
  type WorldCallerContextConfig,
} from "../src/world-caller-context.ts";

function makeSecret(fill: number, length = 32): Uint8Array {
  const bytes = new Uint8Array(length);
  for (let i = 0; i < length; i++) {
    bytes[i] = (fill + i * 17) & 0xff;
  }
  return bytes;
}

async function verifyHs256(token: string, secret: Uint8Array): Promise<boolean> {
  const parts = token.split(".");
  assert.equal(parts.length, 3);
  const [headerPart, payloadPart, sigPart] = parts as [string, string, string];
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const sigBytes = Buffer.from(sigPart, "base64url");
  const signingInput = new TextEncoder().encode(`${headerPart}.${payloadPart}`);
  return crypto.subtle.verify("HMAC", key, sigBytes, signingInput);
}

test("mintWorldCallerContext produces verifiable HS256 compact JWS with 30-second TTL and no secret/irohId leakage", async () => {
  assert.equal(WORLD_CALLER_CONTEXT_HEADER, "x-id-world-caller-context");
  const secret = makeSecret(0x41, 48);
  const config: WorldCallerContextConfig = {
    secret,
    issuer: "https://hosted.developing.today",
    audience: "id-world-session",
  };
  const irohId = "9f".repeat(32);
  const bindingId = "ab".repeat(16);
  const nowSeconds = 1_798_000_000;

  const token = await mintWorldCallerContext(
    { bindingId, jurisdiction: "eu", irohId, clientSideEncryption: true },
    config,
    nowSeconds,
  );

  assert.equal(await verifyHs256(token, secret), true);
  assert.equal(await verifyHs256(token, makeSecret(0x42, 48)), false);

  const [headerPart, payloadPart] = token.split(".") as [string, string, string];
  const header = JSON.parse(Buffer.from(headerPart, "base64url").toString("utf8")) as Record<string, unknown>;
  const payload = JSON.parse(Buffer.from(payloadPart, "base64url").toString("utf8")) as Record<string, unknown>;

  assert.deepEqual(header, { alg: "HS256", typ: "id-world-caller+jwt" });
  assert.deepEqual(payload, {
    iss: config.issuer,
    aud: config.audience,
    sub: bindingId,
    jurisdiction: "eu",
    iat: nowSeconds,
    exp: nowSeconds + 30,
  });
  assert.equal(token.includes(irohId), false);
});

test("mutating the caller's secret buffer immediately after invoking mintWorldCallerContext cannot alter signing key", async () => {
  const original = makeSecret(0x7c, 32);
  const snapshot = new Uint8Array(original);
  const config: WorldCallerContextConfig = {
    secret: original,
    issuer: "issuer-a",
    audience: "aud-a",
  };

  const pending = mintWorldCallerContext({ bindingId: "cd".repeat(16), jurisdiction: "us" }, config, 0);
  original.fill(0);
  const token = await pending;

  assert.equal(await verifyHs256(token, snapshot), true);
  assert.equal(await verifyHs256(token, original), false);
});

test("mintWorldCallerContext rejects short secrets, blank issuer/audience, and invalid clocks", async () => {
  const caller = { bindingId: "ef".repeat(16), jurisdiction: "fedramp" as const };
  const validSecret = makeSecret(0x11, 32);

  await assert.rejects(
    mintWorldCallerContext(caller, { secret: makeSecret(1, 31), issuer: "iss", audience: "aud" }, 100),
    /at least 32 bytes/,
  );
  await assert.rejects(
    mintWorldCallerContext(caller, { secret: validSecret, issuer: "   ", audience: "aud" }, 100),
    /issuer and audience/,
  );
  await assert.rejects(
    mintWorldCallerContext(caller, { secret: validSecret, issuer: "iss", audience: "" }, 100),
    /issuer and audience/,
  );
  for (const badNow of [-1, 1.5, Number.NaN, Number.MAX_SAFE_INTEGER - 29]) {
    await assert.rejects(
      mintWorldCallerContext(caller, { secret: validSecret, issuer: "iss", audience: "aud" }, badNow),
      /safe nonnegative integer clock/,
    );
  }

  // Exact upper safe boundary succeeds.
  const maxToken = await mintWorldCallerContext(
    caller,
    { secret: validSecret, issuer: "iss", audience: "aud" },
    Number.MAX_SAFE_INTEGER - 30,
  );
  assert.equal(await verifyHs256(maxToken, validSecret), true);
});

test("100 concurrent multi-tenant mints produce distinct verified tokens with exact claim binding", async () => {
  const secret = makeSecret(0x2a, 64);
  const config: WorldCallerContextConfig = {
    secret,
    issuer: "https://front-door.example",
    audience: "world-service",
  };
  const jurisdictions: ReadonlyArray<"us" | "eu" | "fedramp"> = ["us", "eu", "fedramp"];
  const baseTime = 1_798_100_000;

  const minted = await Promise.all(
    Array.from({ length: 100 }, async (_, i) => {
      const bindingId = i.toString(16).padStart(32, "0");
      const jurisdiction = jurisdictions[i % jurisdictions.length]!;
      const token = await mintWorldCallerContext({ bindingId, jurisdiction }, config, baseTime + i);
      return { i, bindingId, jurisdiction, token };
    }),
  );

  const uniqueTokens = new Set(minted.map((m) => m.token));
  assert.equal(uniqueTokens.size, 100);

  for (const item of minted) {
    assert.equal(await verifyHs256(item.token, secret), true);
    const payloadPart = item.token.split(".")[1]!;
    const payload = JSON.parse(Buffer.from(payloadPart, "base64url").toString("utf8")) as {
      sub: string;
      jurisdiction: string;
      iat: number;
      exp: number;
    };
    assert.equal(payload.sub, item.bindingId);
    assert.equal(payload.jurisdiction, item.jurisdiction);
    assert.equal(payload.iat, baseTime + item.i);
    assert.equal(payload.exp, baseTime + item.i + 30);
  }
});
