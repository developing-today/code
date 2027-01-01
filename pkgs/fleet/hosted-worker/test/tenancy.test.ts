// Tenancy mapping tests (#12583). Oracle: design §4.1 + component E's
// keying rule — accounts are keyed by the minted binding_id, never by
// email or provider subject; the directory record is the only mapping,
// so an unmapped subject resolves to nothing (fail closed), whatever
// its string looks like.

import assert from "node:assert/strict";
import { test } from "node:test";
import { authenticate, authorizeRoute, sha256Hex } from "../src/auth.ts";
import { configFromEnv } from "../src/config.ts";
import { FailClosed } from "../src/errors.ts";
import { dispatch } from "../src/router.ts";
import {
  BINDING_ID_RE,
  CompositeTenancyDirectory,
  FixtureTenancyDirectory,
  MembershipLookupError,
  normalizeGroupId,
  parseTenancyFixture,
} from "../src/tenancy.ts";
import { bearerReq, BINDING_A, BINDING_B, ISSUER, SERVICE_TOKEN } from "./helpers.ts";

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
    service_tokens: [{ sha256: sha, binding_id: BINDING_A, routes: ["stamping"], active: true }],
  });
  const extra = new FixtureTenancyDirectory({
    service_tokens: [{ sha256: sha, binding_id: BINDING_B, routes: ["queue"], active: true }],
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

test("config: TENANCY_EXTRA_2_JSON alone configures service auth (#17141)", async () => {
  // Oracle (#17141): the second extra source is a full tenancy
  // source in its own right — with neither the primary fixture nor
  // the first extra present, a token recorded only there resolves
  // through the config-built directory.
  const extra2 = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex("door-token-17141"),
        binding_id: BINDING_B,
        routes: ["secrets"],
        active: true,
      },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_2_JSON: extra2 });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex("door-token-17141"));
  assert.equal(hit?.bindingId, BINDING_B);
  assert.deepEqual(hit?.routes, ["secrets"]);
});

test("config: TENANCY_EXTRA_6_JSON alone configures bridge service auth (#14951)", async () => {
  const extra6 = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex("bridge-token-14951"),
        binding_id: BINDING_B,
        routes: ["bridge"],
        active: true,
      },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_6_JSON: extra6 });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex("bridge-token-14951"));
  assert.equal(hit?.bindingId, BINDING_B);
  assert.deepEqual(hit?.routes, ["bridge"]);
});

test("config: TENANCY_EXTRA_7_JSON alone configures mcp-tools service auth (#32235)", async () => {
  // Oracle (#32235): the seventh extra source is a full tenancy
  // source in its own right — the mcpx-broker service token record
  // for the typed fleet.* MCP tools door resolves through the
  // config-built directory with its label and route intact.
  const extra7 = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex("mcpx-broker-token-32235"),
        binding_id: BINDING_B,
        routes: ["mcp-tools"],
        active: true,
        label: "mcpx-broker",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_7_JSON: extra7 });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex("mcpx-broker-token-32235"));
  assert.equal(hit?.bindingId, BINDING_B);
  assert.deepEqual(hit?.routes, ["mcp-tools"]);
  assert.equal(hit?.label, "mcpx-broker");
});

test("config: TENANCY_EXTRA_8_JSON loads hosts+fleet service token and denies unrelated doors (#35795)", async () => {
  // Oracle (#35795 / P0-1): the eighth additive tenancy source must
  // load a service token scoped to ["hosts", "fleet"], authorize both
  // the "hosts" and "fleet" doors (including live dispatch to
  // GET /v1/hosts), and fail closed with 403 service_token_route_scope
  // on unrelated doors such as "secrets".
  const hostsToken = "pm-service-hosts-token-35795-0123456789abcdef";
  const extra8 = JSON.stringify({
    service_tokens: [
      {
        sha256: await sha256Hex(hostsToken),
        binding_id: BINDING_B,
        routes: ["hosts", "fleet"],
        active: true,
        label: "pm-service-hosts",
      },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_8_JSON: extra8 });
  assert.equal(config.serviceAuthConfigured, true);
  const hit = await config.tenancy?.findServiceToken(await sha256Hex(hostsToken));
  assert.equal(hit?.bindingId, BINDING_B);
  assert.deepEqual(hit?.routes, ["hosts", "fleet"]);
  assert.equal(hit?.label, "pm-service-hosts");

  const deps = { config };
  const ctx = await authenticate(bearerReq("/v1/hosts", hostsToken), deps);
  assert.equal(ctx.kind, "service");
  assert.equal(ctx.serviceLabel, "pm-service-hosts");
  authorizeRoute(ctx, "hosts");
  authorizeRoute(ctx, "fleet");
  assert.throws(
    () => authorizeRoute(ctx, "secrets"),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "service_token_route_scope",
  );

  const hostsRes = await dispatch(bearerReq("/v1/hosts", hostsToken), deps);
  assert.equal(hostsRes.status, 200);
  const hostsBody = (await hostsRes.json()) as { ok: boolean };
  assert.equal(hostsBody.ok, true);

  const secretsRes = await dispatch(bearerReq("/v1/secrets/lookup?name=demo", hostsToken), deps);
  assert.equal(secretsRes.status, 403);
  assert.equal(((await secretsRes.json()) as { error: string }).error, "service_token_route_scope");
});

test("config: the second extra source adds records without shadowing the first (#17141)", async () => {
  // Oracle (#17141): sources compose in precedence order — a token
  // recorded only in the first extra still resolves when the second
  // extra is present, a token recorded only in the second resolves
  // too, and on a shared digest the earlier source's record stands.
  const BINDING_C = "cccccccccccccccccccccccccccccccc";
  const shared = await sha256Hex("shared-token-17141");
  const extra = JSON.stringify({
    service_tokens: [
      { sha256: await sha256Hex("queue-token-17141"), binding_id: BINDING_B, routes: ["queue"], active: true },
      { sha256: shared, binding_id: BINDING_B, routes: ["queue"], active: true },
    ],
  });
  const extra2 = JSON.stringify({
    service_tokens: [
      { sha256: await sha256Hex("secrets-token-17141"), binding_id: BINDING_C, routes: ["secrets"], active: true },
      { sha256: shared, binding_id: BINDING_C, routes: ["secrets"], active: true },
    ],
  });
  const config = configFromEnv({ TENANCY_EXTRA_JSON: extra, TENANCY_EXTRA_2_JSON: extra2 });
  assert.equal(config.serviceAuthConfigured, true);
  const queueHit = await config.tenancy?.findServiceToken(await sha256Hex("queue-token-17141"));
  assert.equal(queueHit?.bindingId, BINDING_B);
  const secretsHit = await config.tenancy?.findServiceToken(await sha256Hex("secrets-token-17141"));
  assert.equal(secretsHit?.bindingId, BINDING_C);
  assert.deepEqual(secretsHit?.routes, ["secrets"]);
  const sharedHit = await config.tenancy?.findServiceToken(shared);
  assert.equal(sharedHit?.bindingId, BINDING_B);
  assert.deepEqual(sharedHit?.routes, ["queue"]);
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

test("membership oracle: lookup is keyed by canonical bindingId and normalized group id", async () => {
  // Oracle: only the exact bindingId/group pair in the fixture resolves;
  // names, emails, and caller-supplied group spellings are not identity.
  const dir = new FixtureTenancyDirectory({
    group_memberships: [
      {
        binding_id: BINDING_A,
        group_id: "repo-code",
        active: true,
        revision: 4,
        recorded_at: "2026-12-04T22:00:00.000Z",
      },
    ],
  });
  assert.deepEqual(await dir.lookupGroupMembership(BINDING_A, "REPO-CODE"), {
    bindingId: BINDING_A,
    groupId: "repo-code",
    active: true,
    revision: 4,
    recordedAt: "2026-12-04T22:00:00.000Z",
  });
  assert.equal(await dir.lookupGroupMembership(BINDING_B, "repo-code"), null);
  assert.equal(await dir.lookupGroupMembership(BINDING_A, "repo-other"), null);
  assert.equal(normalizeGroupId(" Repo-Code "), "repo-code");
});

test("membership oracle: the latest revision defines removal and an absent row denies", async () => {
  // Oracle: a later inactive event is authoritative for new decisions;
  // no older active record may restore membership.
  const dir = new FixtureTenancyDirectory({
    group_memberships: [
      {
        binding_id: BINDING_A,
        group_id: "repo-code",
        active: true,
        revision: 1,
        recorded_at: "2026-12-04T21:00:00.000Z",
      },
      {
        binding_id: BINDING_A,
        group_id: "repo-code",
        active: false,
        revision: 2,
        recorded_at: "2026-12-04T22:00:00.000Z",
      },
    ],
  });
  assert.equal((await dir.lookupGroupMembership(BINDING_A, "repo-code"))?.active, false);
  assert.equal(await dir.lookupGroupMembership(BINDING_B, "repo-code"), null);
});

test("membership oracle: duplicate latest revisions fail closed as ambiguous", async () => {
  const dir = new FixtureTenancyDirectory({
    group_memberships: [
      {
        binding_id: BINDING_A,
        group_id: "repo-code",
        active: true,
        revision: 2,
        recorded_at: "2026-12-04T22:00:00.000Z",
      },
      {
        binding_id: BINDING_A,
        group_id: "repo-code",
        active: false,
        revision: 2,
        recorded_at: "2026-12-04T22:00:01.000Z",
      },
    ],
  });
  await assert.rejects(
    () => dir.lookupGroupMembership(BINDING_A, "repo-code"),
    (error: unknown) => error instanceof MembershipLookupError && error.code === "ambiguous",
  );
});

test("membership fixtures reject non-canonical IDs, invalid revisions, and timestamps", () => {
  const base = {
    binding_id: BINDING_A,
    group_id: "repo-code",
    active: true,
    revision: 1,
    recorded_at: "2026-12-04T22:00:00.000Z",
  };
  assert.throws(() => new FixtureTenancyDirectory({ group_memberships: [{ ...base, binding_id: "email" }] }));
  assert.throws(() => new FixtureTenancyDirectory({ group_memberships: [{ ...base, group_id: "../kv" }] }));
  assert.throws(() => new FixtureTenancyDirectory({ group_memberships: [{ ...base, revision: 0 }] }));
  assert.throws(() => new FixtureTenancyDirectory({ group_memberships: [{ ...base, recorded_at: "yesterday" }] }));
});
