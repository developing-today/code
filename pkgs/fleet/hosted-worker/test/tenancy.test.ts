// Tenancy mapping tests (#12583). Oracle: design §4.1 + component E's
// keying rule — accounts are keyed by the minted binding_id, never by
// email or provider subject; the directory record is the only mapping,
// so an unmapped subject resolves to nothing (fail closed), whatever
// its string looks like.

import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import {
  BINDING_ID_RE,
  CompositeTenancyDirectory,
  FixtureTenancyDirectory,
  parseTenancyFixture,
} from "../src/tenancy.ts";
import { BINDING_A, BINDING_B, ISSUER, SERVICE_TOKEN } from "./helpers.ts";

test("a mapped subject resolves to its binding_id and active flag", async () => {
  const dir = new FixtureTenancyDirectory({
    subjects: [{ issuer: ISSUER, subject: "user-sub-1", binding_id: BINDING_A, active: true }],
  });
  const record = await dir.resolveSubject(ISSUER, "user-sub-1");
  assert.deepEqual(record, { bindingId: BINDING_A, active: true });
});

test("an unmapped subject resolves to null, even an email-shaped one", async () => {
  const dir = new FixtureTenancyDirectory({ subjects: [] });
  // Keying rule: identity is never derived from the subject string —
  // an email-shaped subject with no directory record is nothing.
  assert.equal(await dir.resolveSubject(ISSUER, "drewrypope@gmail.com"), null);
  assert.equal(await dir.resolveSubject(ISSUER, "user-sub-1"), null);
});

test("the same subject under another issuer is a different mapping", async () => {
  const dir = new FixtureTenancyDirectory({
    subjects: [{ issuer: ISSUER, subject: "user-sub-1", binding_id: BINDING_A, active: true }],
  });
  assert.equal(await dir.resolveSubject("https://other-idp.test", "user-sub-1"), null);
});

test("a service token is found by its SHA-256, never by plaintext shape", async () => {
  const dir = new FixtureTenancyDirectory({
    service_tokens: [
      {
        sha256: await sha256Hex(SERVICE_TOKEN),
        binding_id: BINDING_A,
        routes: ["stamping"],
        active: true,
        label: "pm-service-test",
      },
    ],
  });
  const hit = await dir.findServiceToken(await sha256Hex(SERVICE_TOKEN));
  assert.equal(hit?.bindingId, BINDING_A);
  assert.deepEqual(hit?.routes, ["stamping"]);
  assert.equal(await dir.findServiceToken(await sha256Hex("some-other-token")), null);
});

test("a fixture with a non-minted binding_id is rejected at construction", () => {
  assert.throws(
    () =>
      new FixtureTenancyDirectory({
        subjects: [{ issuer: ISSUER, subject: "s", binding_id: "not-a-binding", active: true }],
      }),
    /not a minted binding id/,
  );
  assert.throws(
    () => parseTenancyFixture('{"subjects": [{"issuer":"i","subject":"s","binding_id":"nope","active":true}]}'),
    /not a minted binding id/,
  );
});

test("the binding_id shape is the minted 32-lowercase-hex contract", () => {
  assert.ok(BINDING_ID_RE.test(BINDING_A));
  assert.ok(!BINDING_ID_RE.test("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
  assert.ok(!BINDING_ID_RE.test("aaaa"));
  assert.ok(!BINDING_ID_RE.test("drewrypope@gmail.com"));
});

test("composite: a token recorded only in the extra source resolves (#17074)", async () => {
  // Oracle (#17074): issuance adds a record to the extra source
  // without touching the primary — the new caller resolves with its
  // own binding, routes, active flag and label, and the primary's
  // records resolve exactly as before.
  const primary = new FixtureTenancyDirectory({
    subjects: [{ issuer: ISSUER, subject: "user-sub-1", binding_id: BINDING_A, active: true }],
  });
  const extra = new FixtureTenancyDirectory({
    service_tokens: [
      {
        sha256: await sha256Hex("seat-token-17074"),
        binding_id: BINDING_B,
        routes: ["queue"],
        active: true,
        label: "archer-seat",
      },
    ],
  });
  const dir = new CompositeTenancyDirectory([primary, extra]);
  const hit = await dir.findServiceToken(await sha256Hex("seat-token-17074"));
  assert.equal(hit?.bindingId, BINDING_B);
  assert.deepEqual(hit?.routes, ["queue"]);
  assert.equal(hit?.label, "archer-seat");
  assert.deepEqual(await dir.resolveSubject(ISSUER, "user-sub-1"), {
    bindingId: BINDING_A,
    active: true,
  });
  assert.equal(await dir.findServiceToken(await sha256Hex("never-issued")), null);
});

test("composite: on a key collision the primary record stands (#17074)", async () => {
  // Oracle (#17074): the extra source can add callers but never
  // silently override the standing record — the same token digest
  // recorded in both sources resolves to the primary's record.
  const sha = await sha256Hex("shared-token");
  const primary = new FixtureTenancyDirectory({
    service_tokens: [
      { sha256: sha, binding_id: BINDING_A, routes: ["stamping"], active: true },
    ],
  });
  const extra = new FixtureTenancyDirectory({
    service_tokens: [
      { sha256: sha, binding_id: BINDING_B, routes: ["queue"], active: true },
    ],
  });
  const dir = new CompositeTenancyDirectory([primary, extra]);
  const hit = await dir.findServiceToken(sha);
  assert.equal(hit?.bindingId, BINDING_A);
  assert.deepEqual(hit?.routes, ["stamping"]);
});

test("config: TENANCY_EXTRA_JSON alone configures service auth (#17074)", async () => {
  // Oracle (#17074): with no primary fixture at all, the extra
  // source still configures tenancy — an issued seat token resolves
  // through the config-built directory.
  const extra = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex("seat-token-17074"),
        binding_id: BINDING_B,
        routes: ["queue"],
        active: true,
      },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_JSON: extra });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex("seat-token-17074"));
  assert.equal(hit?.bindingId, BINDING_B);
});

test("config: a malformed extra source never unconfigures the primary (#17074)", async () => {
  // Oracle (#17074): each source fails on its own — a malformed
  // extra contributes nothing and the primary's records still
  // resolve; both malformed leaves tenancy unconfigured (fail
  // closed), exactly as a malformed primary alone did.
  const primary = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(SERVICE_TOKEN),
        binding_id: BINDING_A,
        routes: ["stamping"],
        active: true,
      },
    ],
  });
  const config = configFromEnv({
    TENANCY_FIXTURE_JSON: primary,
    TENANCY_EXTRA_JSON: "{not json",
  });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex(SERVICE_TOKEN));
  assert.equal(hit?.bindingId, BINDING_A);
  const dead = configFromEnv({ TENANCY_EXTRA_JSON: "{not json" });
  assert.equal(dead.serviceAuthConfigured, false);
  assert.equal(dead.tenancy, null);
});
