import assert from "node:assert/strict";
import test from "node:test";
import {
  WORLD_CALLER_CONTEXT_HEADER,
  WORLD_CALLER_CONTEXT_TTL_SECONDS,
  mintWorldCallerContext,
  verifyWorldCallerContext,
} from "../src/world-caller-context.ts";

const BINDING_ID = "0123456789abcdef0123456789abcdef";

function makeSecret(fill: number): Uint8Array {
  return new Uint8Array(32).fill(fill);
}

test("world caller context mints and verifies across exact TTL clock boundaries", async () => {
  assert.equal(WORLD_CALLER_CONTEXT_HEADER, "x-id-world-caller-context");
  assert.equal(WORLD_CALLER_CONTEXT_TTL_SECONDS, 30);

  const secret = makeSecret(0x42);
  const config = { secret, issuer: "https://id.developing.today", audience: "world-session" };
  const caller = { bindingId: BINDING_ID, jurisdiction: "us" as const };
  const now = 1_766_656_800;

  const token = await mintWorldCallerContext(caller, config, now);
  assert.equal(token.split(".").length, 3);

  const atStart = await verifyWorldCallerContext(token, config, now);
  assert.deepEqual(atStart, {
    issuer: config.issuer,
    audience: config.audience,
    bindingId: BINDING_ID,
    jurisdiction: "us",
    issuedAtSeconds: now,
    expiresAtSeconds: now + 30,
  });

  const atLastSecond = await verifyWorldCallerContext(token, config, now + 29);
  assert.ok(atLastSecond !== null);

  assert.equal(await verifyWorldCallerContext(token, config, now + 30), null);
  assert.equal(await verifyWorldCallerContext(token, config, now - 1), null);
});

test("world caller context rejects tampering, wrong secret, and mismatched audience or issuer", async () => {
  const secret = makeSecret(0x11);
  const config = { secret, issuer: "https://id.developing.today", audience: "world-session" };
  const caller = { bindingId: BINDING_ID, jurisdiction: "eu" as const };
  const now = 1_766_656_900;

  const token = await mintWorldCallerContext(caller, config, now);
  const parts = token.split(".");
  const tamperedSig = `${parts[0]}.${parts[1]}.${parts[2].slice(0, -1)}${parts[2].endsWith("a") ? "b" : "a"}`;

  assert.equal(await verifyWorldCallerContext(tamperedSig, config, now), null);
  assert.equal(await verifyWorldCallerContext("not.a.valid.jwt.shape", config, now), null);
  assert.equal(
    await verifyWorldCallerContext(token, { ...config, secret: makeSecret(0x22) }, now),
    null,
  );
  assert.equal(
    await verifyWorldCallerContext(token, { ...config, audience: "other-service" }, now),
    null,
  );
  assert.equal(
    await verifyWorldCallerContext(token, { ...config, issuer: "https://other.example" }, now),
    null,
  );
});

test("world caller context enforces minimum secret length and nonnegative integer clocks", async () => {
  const caller = { bindingId: BINDING_ID, jurisdiction: "us" as const };
  await assert.rejects(
    () =>
      mintWorldCallerContext(
        caller,
        { secret: new Uint8Array(16), issuer: "iss", audience: "aud" },
        1000,
      ),
    /at least 32 bytes/,
  );
  await assert.rejects(
    () =>
      mintWorldCallerContext(
        caller,
        { secret: makeSecret(0x55), issuer: "iss", audience: "aud" },
        -1,
      ),
    /safe nonnegative integer clock/,
  );
});
