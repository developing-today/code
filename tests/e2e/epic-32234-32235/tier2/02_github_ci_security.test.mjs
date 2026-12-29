// Tier 2 — Boundary, Corner & Security Cases: M1 (github-ci)
// Oracle: PROJECT.md F2–F6 fail-closed HMAC, replay dedupe, out-of-order timestamp guard, admin auth.

import "../harness/loader.mjs";
import assert from "node:assert/strict";
import { join } from "node:path";
import { describe, it } from "node:test";
import { SqliteD1Gateway, hmacSha256Header } from "../harness/fakes.mjs";
import { importWorker, resolveM1Root } from "../harness/paths.mjs";

const M1_ROOT = resolveM1Root();
const WEBHOOK_SECRET = "e2e-m1-sec-secret";
const ADMIN_TOKEN = "e2e-m1-admin-sec-token";

async function loadM1() {
  return importWorker(join(M1_ROOT, "pkgs/github-ci/worker/src/index.ts"));
}

function makeEnv(gw, extra = {}) {
  return {
    GITHUB_WEBHOOK_SECRET: WEBHOOK_SECRET,
    TURSO_PLATFORM_URL: "d1gw://fleet-platform",
    TURSO_PLATFORM_TOKEN: "unused",
    TURSO_QUEUE_URL: "d1gw://fleet-queue",
    TURSO_QUEUE_TOKEN: "unused",
    ADMIN_TOKEN,
    D1GW: gw,
    ...extra,
  };
}

describe("Tier 2 / M1 github-ci security & boundary cases", { skip: M1_ROOT ? false : "M1 worktree not found" }, () => {
  it("rejects missing or invalid X-Hub-Signature-256 HMAC", async () => {
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const raw = JSON.stringify({ zen: "keep calm" });
      const noSig = await worker.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: { "x-github-event": "ping", "content-type": "application/json" },
          body: raw,
        }),
        env,
      );
      assert.ok([401, 403].includes(noSig.status));

      const badSig = await worker.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: {
            "x-github-event": "ping",
            "content-type": "application/json",
            "x-hub-signature-256": hmacSha256Header("wrong-secret", raw),
          },
          body: raw,
        }),
        env,
      );
      assert.ok([401, 403].includes(badSig.status));
    } finally {
      gw.close();
    }
  });

  it("ignores out-of-order older webhook timestamp so ref OID never regresses", async () => {
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const newer = JSON.stringify({
        ref: "refs/heads/main",
        before: "1".repeat(40),
        after: "2".repeat(40),
        head_commit: { timestamp: "2026-12-26T05:00:00Z" },
        repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T05:00:00Z" },
      });
      await worker.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-github-event": "push",
            "x-github-delivery": "del-ooo-new",
            "x-hub-signature-256": hmacSha256Header(WEBHOOK_SECRET, newer),
          },
          body: newer,
        }),
        env,
      );

      // Older event arrives later with a different delivery ID
      const older = JSON.stringify({
        ref: "refs/heads/main",
        before: "0".repeat(40),
        after: "1".repeat(40),
        head_commit: { timestamp: "2026-12-26T04:00:00Z" },
        repository: { full_name: "developing-today/code", default_branch: "main", pushed_at: "2026-12-26T04:00:00Z" },
      });
      await worker.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-github-event": "push",
            "x-github-delivery": "del-ooo-old",
            "x-hub-signature-256": hmacSha256Header(WEBHOOK_SECRET, older),
          },
          body: older,
        }),
        env,
      );

      const rows = gw.queryAll(
        "fleet-queue",
        "SELECT oid FROM github_mirror_refs WHERE repo = ? AND ref_name = ?",
        "developing-today/code",
        "refs/heads/main",
      );
      assert.equal(rows.length, 1);
      assert.equal(rows[0].oid, "2".repeat(40), "stale out-of-order push must not regress ref oid");
    } finally {
      gw.close();
    }
  });

  it("ignores non-fleet repos and fails closed on unauthenticated /admin/*", async () => {
    const worker = await loadM1();
    const gw = new SqliteD1Gateway();
    try {
      const env = makeEnv(gw);
      const nonFleet = JSON.stringify({
        ref: "refs/heads/main",
        after: "3".repeat(40),
        repository: { full_name: "random-org/unrelated", default_branch: "main" },
      });
      const nfRes = await worker.default.fetch(
        new Request("https://github-ci.security.cab/webhook", {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-github-event": "push",
            "x-hub-signature-256": hmacSha256Header(WEBHOOK_SECRET, nonFleet),
          },
          body: nonFleet,
        }),
        env,
      );
      assert.equal(nfRes.status, 202);

      const noAuth = await worker.default.fetch(new Request("https://github-ci.security.cab/admin/sync-queue"), env);
      assert.equal(noAuth.status, 401);

      const unconf = await worker.default.fetch(
        new Request("https://github-ci.security.cab/admin/sync-queue", {
          headers: { authorization: `Bearer ${ADMIN_TOKEN}` },
        }),
        makeEnv(gw, { ADMIN_TOKEN: "" }),
      );
      assert.equal(unconf.status, 503);

      const badRepair = await worker.default.fetch(
        new Request("https://github-ci.security.cab/admin/repair", {
          method: "POST",
          headers: { authorization: `Bearer ${ADMIN_TOKEN}`, "content-type": "application/json" },
          body: JSON.stringify({ repos: ["evil-org/not-fleet"] }),
        }),
        env,
      );
      assert.equal(badRepair.status, 400);
    } finally {
      gw.close();
    }
  });
});
