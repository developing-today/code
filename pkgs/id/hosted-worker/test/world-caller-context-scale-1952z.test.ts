import assert from "node:assert/strict";
import test from "node:test";
import {
  WORLD_CALLER_CONTEXT_HEADER,
  WORLD_CALLER_CONTEXT_TTL_SECONDS,
  mintWorldCallerContext,
  verifyWorldCallerContext,
  type WorldCallerContextConfig,
} from "../src/world-caller-context.ts";

function makeBindingId(index: number): string {
  return index.toString(16).padStart(32, "0");
}

function makeSecret(seed: number, length = 32): Uint8Array {
  const bytes = new Uint8Array(length);
  for (let i = 0; i < length; i++) {
    bytes[i] = (seed + i * 17) & 0xff;
  }
  return bytes;
}

test("world caller context handles 64 concurrent mint and verify operations across jurisdictions", async () => {
  assert.equal(WORLD_CALLER_CONTEXT_HEADER, "x-id-world-caller-context");
  assert.equal(WORLD_CALLER_CONTEXT_TTL_SECONDS, 30);

  const config: WorldCallerContextConfig = {
    secret: makeSecret(0x3a, 48),
    issuer: "https://id.developing.today",
    audience: "world-session-prod",
  };
  const baseNow = 1_766_680_000;

  const jobs = Array.from({ length: 64 }, async (_, i) => {
    const bindingId = makeBindingId(i + 1);
    const jurisdiction = i % 2 === 0 ? ("us" as const) : ("eu" as const);
    const now = baseNow + i;
    const token = await mintWorldCallerContext({ bindingId, jurisdiction }, config, now);

    const verifiedAtStart = await verifyWorldCallerContext(token, config, now);
    assert.deepEqual(verifiedAtStart, {
      issuer: config.issuer,
      audience: config.audience,
      bindingId,
      jurisdiction,
      issuedAtSeconds: now,
      expiresAtSeconds: now + WORLD_CALLER_CONTEXT_TTL_SECONDS,
    });

    const verifiedAtEdge = await verifyWorldCallerContext(
      token,
      config,
      now + WORLD_CALLER_CONTEXT_TTL_SECONDS - 1,
    );
    assert.ok(verifiedAtEdge !== null);
    assert.equal(await verifyWorldCallerContext(token, config, now - 1), null);
    assert.equal(
      await verifyWorldCallerContext(token, config, now + WORLD_CALLER_CONTEXT_TTL_SECONDS),
      null,
    );
  });

  await Promise.all(jobs);
});

test("mintWorldCallerContext snapshots secret bytes synchronously before first await", async () => {
  const original = makeSecret(0x7c, 32);
  const mutable = new Uint8Array(original);
  const now = 1_766_680_500;
  const caller = { bindingId: makeBindingId(99), jurisdiction: "us" as const };

  const pending = mintWorldCallerContext(
    caller,
    { secret: mutable, issuer: "https://id.developing.today", audience: "world-session" },
    now,
  );
  // Mutate caller-owned buffer immediately after call; signing must use the snapshot.
  mutable.fill(0);

  const token = await pending;
  const withOriginal = await verifyWorldCallerContext(
    token,
    { secret: original, issuer: "https://id.developing.today", audience: "world-session" },
    now,
  );
  assert.ok(withOriginal !== null);
  assert.equal(withOriginal.bindingId, caller.bindingId);

  const withZeroed = await verifyWorldCallerContext(
    token,
    { secret: new Uint8Array(32), issuer: "https://id.developing.today", audience: "world-session" },
    now,
  );
  assert.equal(withZeroed, null);
});

test("verifyWorldCallerContext rejects malformed tokens and config guardrails throw on invalid parameters", async () => {
  const config: WorldCallerContextConfig = {
    secret: makeSecret(0x55, 32),
    issuer: "https://id.developing.today",
    audience: "world-session",
  };
  const now = 1_766_681_000;

  for (const badToken of [
    "",
    "a.b",
    "a.b.c.d",
    "bad+char.payload.sig",
    "header.bad/char.sig",
    "header.payload.bad=pad",
    null as unknown as string,
  ]) {
    assert.equal(await verifyWorldCallerContext(badToken, config, now), null);
  }

  const caller = { bindingId: makeBindingId(7), jurisdiction: "eu" as const };
  await assert.rejects(
    () => mintWorldCallerContext(caller, { ...config, secret: new Uint8Array(31) }, now),
    /at least 32 bytes/,
  );
  await assert.rejects(
    () => mintWorldCallerContext(caller, { ...config, issuer: "   " }, now),
    /issuer and audience/,
  );
  await assert.rejects(
    () => mintWorldCallerContext(caller, { ...config, audience: "" }, now),
    /issuer and audience/,
  );
  await assert.rejects(
    () => mintWorldCallerContext(caller, config, Number.MAX_SAFE_INTEGER - 10),
    /safe nonnegative integer clock/,
  );
  await assert.rejects(
    () => verifyWorldCallerContext("a.b.c", { ...config, secret: new Uint8Array(8) }, now),
    /at least 32 bytes/,
  );
  await assert.rejects(
    () => verifyWorldCallerContext("a.b.c", config, -5),
    /safe nonnegative integer clock/,
  );
});
