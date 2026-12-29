// Lane C (0043z) scale and hardening tests for src/identity-link.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  DOORS,
  linkDoor,
  listIdentityLinks,
  resolveAccountIdByDoor,
  unlinkDoor,
  type IdentityLinkSql,
  type LinkSession,
} from "../src/identity-link.ts";

const migrationsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const T0 = "2026-12-25T00:00:00.000Z";

function freshDb(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const file of readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrationsDir, file), "utf8"));
  }
  return db;
}

function makeSql(db: DatabaseSync): IdentityLinkSql {
  return {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
}

function seedAccount(db: DatabaseSync, accountId: string, bindingId: string) {
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, 'active', 'standard')",
  ).run(accountId, `sub-${accountId}`, T0);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, 'active', ?)",
  ).run(bindingId, accountId, `iroh-${accountId}`, T0);
}

test("links and resolves 40 accounts across all 4 doors while blocking cross-account claims even after unlink", () => {
  const db = freshDb();
  const sql = makeSql(db);
  let idSeq = 0;
  const deps = { now: () => T0, newId: () => `lnk-${++idSeq}` };

  const sessions: LinkSession[] = [];
  for (let i = 0; i < 40; i += 1) {
    const acct = `acct-${i}`;
    const binding = (i + 1).toString(16).padStart(32, "0");
    seedAccount(db, acct, binding);
    const session: LinkSession = { accountId: acct, bindingId: binding };
    sessions.push(session);

    for (const door of DOORS) {
      const res = linkDoor(sql, session, { door, providerSub: `${door}-user-${i}` }, deps);
      assert.equal(res.ok, true);
      assert.equal(resolveAccountIdByDoor(sql, door, `${door}-user-${i}`), acct);
    }
    assert.equal(listIdentityLinks(sql, acct).length, 4);
  }

  // Account 0 unlinks github; Account 1 still cannot claim Account 0's historical github sub
  const unlinked = unlinkDoor(sql, sessions[0], "github", deps);
  assert.equal(unlinked.ok, true);
  assert.equal(resolveAccountIdByDoor(sql, "github", "github-user-0"), null);

  const hijacked = linkDoor(sql, sessions[1], { door: "github", providerSub: "github-user-0" }, deps);
  assert.deepEqual(hijacked, { ok: false, reason: "door_identity_claimed" });

  // Account 0 can re-link its own historical door-identity
  const relinked = linkDoor(sql, sessions[0], { door: "github", providerSub: "github-user-0" }, deps);
  assert.equal(relinked.ok, true);
  assert.equal(resolveAccountIdByDoor(sql, "github", "github-user-0"), "acct-0");
});

test("last-door guard blocks solo unlink and atomic replacement swap rolls back cleanly on audit failure", () => {
  const db = freshDb();
  const baseSql = makeSql(db);
  const binding = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  seedAccount(db, "acct-swap", binding);
  const session: LinkSession = { accountId: "acct-swap", bindingId: binding };
  let idSeq = 0;
  const deps = { now: () => T0, newId: () => `swap-${++idSeq}` };

  assert.equal(linkDoor(baseSql, session, { door: "github", providerSub: "gh-only" }, deps).ok, true);

  // Solo unlink must fail closed with last_door_guard
  assert.deepEqual(unlinkDoor(baseSql, session, "github", deps), { ok: false, reason: "last_door_guard" });

  // Inject audit failure during atomic replacement swap
  let failAudit = true;
  const flakySql: IdentityLinkSql = {
    exec(query, ...params) {
      if (failAudit && /^\s*insert\s+into\s+identity_link_event/i.test(query)) {
        throw new Error("simulated_audit_write_failure");
      }
      return baseSql.exec(query, ...params);
    },
  };

  assert.throws(
    () => unlinkDoor(flakySql, session, "github", deps, { door: "google", providerSub: "gg-new" }),
    /simulated_audit_write_failure/,
  );

  // Neither the replacement link nor the unlink may have committed
  assert.equal(resolveAccountIdByDoor(baseSql, "github", "gh-only"), "acct-swap");
  assert.equal(resolveAccountIdByDoor(baseSql, "google", "gg-new"), null);

  // Retry succeeds cleanly once audit persistence recovers
  failAudit = false;
  const swapped = unlinkDoor(flakySql, session, "github", deps, { door: "google", providerSub: "gg-new" });
  assert.equal(swapped.ok, true);
  assert.equal(resolveAccountIdByDoor(baseSql, "github", "gh-only"), null);
  assert.equal(resolveAccountIdByDoor(baseSql, "google", "gg-new"), "acct-swap");
});
