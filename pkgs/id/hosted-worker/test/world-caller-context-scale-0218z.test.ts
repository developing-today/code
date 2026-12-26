import test from "node:test";
import assert from "node:assert/strict";

import {
  WORLD_CALLER_CONTEXT_HEADER,
  WORLD_CALLER_CONTEXT_TTL_SECONDS,
  mintWorldCallerContext,
  verifyWorldCallerContext,
  type WorldCallerContextConfig,
} from "../src/world-caller-context.ts";
import type { FrontDoorCaller } from "../src/front-door-auth.ts";

function makeConfig(seed = 7): WorldCallerContextConfig {
  const secret = new Uint8Array(32);
  for (let i = 0; i < secret.length; i++) {
    secret[i] = (seed + i * 13) & 0xff;
  }
  return {
    secret,
    issuer: "hosted-front-door",
    audience: "id-world-session",
  };
}

test("mintWorldCallerContext and verifyWorldCallerContext round-trip across TTL window", async () => {
  const config = makeConfig(11);
  const caller: FrontDoorCaller = {
    bindingId: "0123456789abcdef0123456789abcdef",
    jurisdiction: "us",
  };
  const issuedAt = 1_700_000_000;
  const token = await mintWorldCallerContext(caller, config, issuedAt);

  assert.equal(WORLD_CALLER_CONTEXT_HEADER, "x-id-world-caller-context");
  assert.equal(token.split(".").length, 3);

  const verifiedAtStart = await verifyWorldCallerContext(token, config, issuedAt);
  assert.deepEqual(verifiedAtStart, {
    issuer: "hosted-front-door",
    audience: "id-world-session",
    bindingId: caller.bindingId,
    jurisdiction: "us",
    issuedAtSeconds: issuedAt,
    expiresAtSeconds: issuedAt + WORLD_CALLER_CONTEXT_TTL_SECONDS,
  });

  const verifiedLastSecond = await verifyWorldCallerContext(
    token,
    config,
    issuedAt + WORLD_CALLER_CONTEXT_TTL_SECONDS - 1,
  );
  assert.notEqual(verifiedLastSecond, null);

  // Before iat or at/after exp must return null.
  assert.equal(await verifyWorldCallerContext(token, config, issuedAt - 1), null);
  assert.equal(
    await verifyWorldCallerContext(token, config, issuedAt + WORLD_CALLER_CONTEXT_TTL_SECONDS),
    null,
  );
});

test("verifyWorldCallerContext rejects tampered tokens, wrong secrets, and issuer/audience mismatches", async () => {
  const config = makeConfig(23);
  const caller: FrontDoorCaller = {
    bindingId: "fedcba9876543210fedcba9876543210",
    jurisdiction: "eu",
  };
  const now = 1_700_001_000;
  const token = await mintWorldCallerContext(caller, config, now);

  // Wrong secret.
  assert.equal(await verifyWorldCallerContext(token, makeConfig(99), now), null);
  // Wrong issuer or audience.
  assert.equal(await verifyWorldCallerContext(token, { ...config, issuer: "other" }, now), null);
  assert.equal(await verifyWorldCallerContext(token, { ...config, audience: "other" }, now), null);

  // Tampered payload segment.
  const [h, p, s] = token.split(".");
  const flipped = p[0] === "A" ? "B" + p.slice(1) : "A" + p.slice(1);
  assert.equal(await verifyWorldCallerContext(`${h}.${flipped}.${s}`, config, now), null);
  assert.equal(await verifyWorldCallerContext("not.a.valid.jwt.token", config, now), null);
});

test("mintWorldCallerContext and verifyWorldCallerContext enforce secret length and clock invariants", async () => {
  const caller: FrontDoorCaller = {
    bindingId: "0123456789abcdef0123456789abcdef",
    jurisdiction: "fedramp",
  };
  const shortSecretConfig: WorldCallerContextConfig = {
    secret: new Uint8Array(16),
    issuer: "iss",
    audience: "aud",
  };

  await assert.rejects(() => mintWorldCallerContext(caller, shortSecretConfig, 100));
  await assert.rejects(() => verifyWorldCallerContext("a.b.c", shortSecretConfig, 100));
  await assert.rejects(() => mintWorldCallerContext(caller, { ...makeConfig(), issuer: "  " }, 100));
  await assert.rejects(() => mintWorldCallerContext(caller, makeConfig(), -1));
  await assert.rejects(() => verifyWorldCallerContext("a.b.c", makeConfig(), -1));
});
