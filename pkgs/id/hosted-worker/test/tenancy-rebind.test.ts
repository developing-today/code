// The verified rebind writer of the central tenancy registry (#15480).
//
// Oracle: #2258 §4 ("Rebind = replacing the iroh_id in an existing
// binding record", the binding id is stable across rebinds) and the
// §4.4 rebind record in pkgs/id/src/hosted_binding.rs: the service
// signs every field but the two signatures, the new key countersigns
// {binding_id, old_iroh_id, new_iroh_id, via}, each canonical message
// is the domain then each field, each preceded by its byte length as a
// big-endian u32. Every refusal below must leave the binding row
// exactly as it was.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  REBIND_RECORD_DOMAIN,
  TenancyRegistry,
  rebindRecordCanonicalBytes,
  rebindRecordCountersignBytes,
  verifyRebindRecord,
} from "../src/tenancy-registry.ts";
import type { SignedRebindRecord, TenancyDatabase } from "../src/tenancy-registry.ts";
import { FailClosed } from "../src/routing.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");

function freshTenancyDb(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const files = readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort();
  db.exec(files.map((f) => readFileSync(join(migrationsDir, f), "utf8")).join("\n"));
  return db;
}

function registryDatabase(db: DatabaseSync): TenancyDatabase {
  return {
    prepare(query: string) {
      return {
        bind(...values: Array<string | number | null>) {
          const statement = db.prepare(query);
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return (statement.get(...values) as T | undefined) ?? null;
            },
            async run() {
              return statement.run(...values);
            },
          };
        },
      };
    },
  } as unknown as TenancyDatabase;
}

const hex = (bytes: Uint8Array) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

interface Signer {
  publicRaw: Uint8Array;
  publicHex: string;
  sign(message: Uint8Array): Promise<string>;
}

async function signer(): Promise<Signer> {
  const pair = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const publicRaw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  return {
    publicRaw,
    publicHex: hex(publicRaw),
    async sign(message) {
      return hex(new Uint8Array(await crypto.subtle.sign("Ed25519", pair.privateKey, message as BufferSource)));
    },
  };
}

const NOW = "2026-12-09T00:00:00Z";
const ACCOUNT_A = "acct-a";
const ACCOUNT_B = "acct-b";
const BINDING_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BINDING_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

function insertAccount(db: DatabaseSync, accountId: string, state = "active") {
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, ?, 'standard')",
  ).run(accountId, `subject-${accountId}`, NOW, state);
}

function insertBinding(db: DatabaseSync, bindingId: string, accountId: string, irohId: string, status = "active") {
  db.prepare("INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, ?, ?)").run(
    bindingId,
    accountId,
    irohId,
    status,
    NOW,
  );
}

function bindingRows(db: DatabaseSync) {
  // node:sqlite rows have a null prototype; copy them into plain objects.
  return db
    .prepare("SELECT binding_id, account_id, iroh_id, status, superseded_by FROM binding ORDER BY binding_id")
    .all()
    .map((row) => ({ ...row }));
}

async function signedRecord(
  service: Signer,
  newKey: Signer,
  fields: { bindingId: string; oldIrohId: string; via?: "old-key-signature" | "delayed-rebind" },
): Promise<SignedRebindRecord> {
  const unsigned: SignedRebindRecord = {
    rebindId: "rebind-1",
    bindingId: fields.bindingId,
    oldIrohId: fields.oldIrohId,
    newIrohId: newKey.publicHex,
    effectiveAt: NOW,
    via: fields.via ?? "old-key-signature",
    serviceSignature: "",
    newKeyCountersignature: "",
  };
  return {
    ...unsigned,
    serviceSignature: await service.sign(rebindRecordCanonicalBytes(unsigned)),
    newKeyCountersignature: await newKey.sign(rebindRecordCountersignBytes(unsigned)),
  };
}

async function setup() {
  const db = freshTenancyDb();
  const service = await signer();
  const oldKey = await signer();
  const newKey = await signer();
  insertAccount(db, ACCOUNT_A);
  insertBinding(db, BINDING_A, ACCOUNT_A, oldKey.publicHex);
  const registry = new TenancyRegistry(registryDatabase(db));
  return { db, service, oldKey, newKey, registry };
}

function code(expected: string) {
  return (err: unknown) => err instanceof FailClosed && err.code === expected;
}

test("canonical bytes match the length-prefixed layout of hosted_binding.rs", () => {
  const record: SignedRebindRecord = {
    rebindId: "r",
    bindingId: "b",
    oldIrohId: "o",
    newIrohId: "n",
    effectiveAt: "t",
    via: "delayed-rebind",
    serviceSignature: "",
    newKeyCountersignature: "",
  };
  const field = (s: string) => [0, 0, 0, s.length, ...Array.from(s, (c) => c.charCodeAt(0))];
  assert.equal(REBIND_RECORD_DOMAIN, "id-rebind-record/v1");
  assert.deepEqual(
    Array.from(rebindRecordCanonicalBytes(record)),
    [REBIND_RECORD_DOMAIN, "r", "b", "o", "n", "t", "delayed-rebind"].flatMap(field),
  );
  assert.deepEqual(
    Array.from(rebindRecordCountersignBytes(record)),
    [REBIND_RECORD_DOMAIN, "b", "o", "n", "delayed-rebind"].flatMap(field),
  );
});

test("a verified rebind replaces the root key in place and keeps the binding id", async () => {
  const { db, service, oldKey, newKey, registry } = await setup();
  const record = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });
  assert.equal(await verifyRebindRecord(service.publicRaw, record), true);

  const result = await registry.applyRebind(record, service.publicRaw);
  assert.deepEqual(result, {
    bindingId: BINDING_A,
    bindingStatus: "active",
    accountState: "active",
    irohId: newKey.publicHex,
  });
  assert.deepEqual(bindingRows(db), [
    { binding_id: BINDING_A, account_id: ACCOUNT_A, iroh_id: newKey.publicHex, status: "active", superseded_by: null },
  ]);

  // A retry of the same applied record returns the same row and writes nothing new.
  assert.deepEqual(await registry.applyRebind(record, service.publicRaw), result);
  assert.equal(bindingRows(db).length, 1);
});

test("a due delayed rebind takes a rebind_pending binding back to active under the new key", async () => {
  const { db, service, oldKey, newKey, registry } = await setup();
  db.prepare("UPDATE binding SET status = 'rebind_pending' WHERE binding_id = ?").run(BINDING_A);
  const record = await signedRecord(service, newKey, {
    bindingId: BINDING_A,
    oldIrohId: oldKey.publicHex,
    via: "delayed-rebind",
  });
  const result = await registry.applyRebind(record, service.publicRaw);
  assert.equal(result.bindingStatus, "active");
  assert.equal(result.irohId, newKey.publicHex);
});

test("failed authorization leaves the binding row unchanged", async () => {
  const { db, service, oldKey, newKey, registry } = await setup();
  const before = bindingRows(db);
  const good = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });

  const impostor = await signer();
  const otherNew = await signer();
  const cases: Array<[string, SignedRebindRecord]> = [
    [
      "signed by another service key",
      await signedRecord(impostor, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex }),
    ],
    [
      "countersigned by a key other than the new key",
      { ...good, newKeyCountersignature: await otherNew.sign(rebindRecordCountersignBytes(good)) },
    ],
    ["a field changed after signing", { ...good, via: "delayed-rebind" }],
    ["a different new key than the one signed", { ...good, newIrohId: otherNew.publicHex }],
    ["a truncated signature", { ...good, serviceSignature: good.serviceSignature.slice(0, 126) }],
  ];
  for (const [label, record] of cases) {
    await assert.rejects(registry.applyRebind(record, service.publicRaw), code("rebind_record_unverified"), label);
    assert.deepEqual(bindingRows(db), before, label);
  }
});

test("a malformed record is refused before any check or write", async () => {
  const { db, service, oldKey, newKey, registry } = await setup();
  const before = bindingRows(db);
  const good = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });
  const cases: Array<[string, SignedRebindRecord]> = [
    ["not a minted binding id", { ...good, bindingId: "not-a-binding" }],
    ["old key equals new key", { ...good, oldIrohId: good.newIrohId }],
    ["uppercase key hex", { ...good, oldIrohId: good.oldIrohId.toUpperCase() }],
    ["unknown via", { ...good, via: "sign-in" as "delayed-rebind" }],
    ["no rebind id", { ...good, rebindId: "" }],
    ["unparseable effective time", { ...good, effectiveAt: "soon" }],
  ];
  for (const [label, record] of cases) {
    await assert.rejects(registry.applyRebind(record, service.publicRaw), code("invalid_rebind_record"), label);
    assert.deepEqual(bindingRows(db), before, label);
  }
});

test("a verified record the registry no longer matches changes nothing", async () => {
  const { db, service, oldKey, newKey, registry } = await setup();

  // Stale: the binding already moved to another key.
  const third = await signer();
  db.prepare("UPDATE binding SET iroh_id = ? WHERE binding_id = ?").run(third.publicHex, BINDING_A);
  let before = bindingRows(db);
  const stale = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });
  await assert.rejects(registry.applyRebind(stale, service.publicRaw), code("registry_rebind_stale"));
  assert.deepEqual(bindingRows(db), before);
  db.prepare("UPDATE binding SET iroh_id = ? WHERE binding_id = ?").run(oldKey.publicHex, BINDING_A);

  // Conflict: another account's live binding already holds the new key.
  insertAccount(db, ACCOUNT_B);
  insertBinding(db, BINDING_B, ACCOUNT_B, newKey.publicHex, "rebind_pending");
  before = bindingRows(db);
  const conflict = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });
  await assert.rejects(registry.applyRebind(conflict, service.publicRaw), code("registry_rebind_key_conflict"));
  assert.deepEqual(bindingRows(db), before);
  db.prepare("DELETE FROM binding WHERE binding_id = ?").run(BINDING_B);

  // Suspended account.
  db.prepare("UPDATE account SET state = 'suspended' WHERE account_id = ?").run(ACCOUNT_A);
  before = bindingRows(db);
  await assert.rejects(registry.applyRebind(conflict, service.publicRaw), code("registry_account_inactive"));
  assert.deepEqual(bindingRows(db), before);
  db.prepare("UPDATE account SET state = 'active' WHERE account_id = ?").run(ACCOUNT_A);

  // Superseded binding.
  db.prepare("UPDATE binding SET status = 'superseded' WHERE binding_id = ?").run(BINDING_A);
  before = bindingRows(db);
  await assert.rejects(registry.applyRebind(conflict, service.publicRaw), code("registry_binding_superseded"));
  assert.deepEqual(bindingRows(db), before);

  // Missing binding.
  const missing = await signedRecord(service, newKey, { bindingId: BINDING_B, oldIrohId: oldKey.publicHex });
  await assert.rejects(registry.applyRebind(missing, service.publicRaw), code("registry_binding_missing"));
});

test("without a configured registry a verified rebind fails closed", async () => {
  const { service, oldKey, newKey } = await setup();
  const record = await signedRecord(service, newKey, { bindingId: BINDING_A, oldIrohId: oldKey.publicHex });
  await assert.rejects(
    new TenancyRegistry().applyRebind(record, service.publicRaw),
    code("tenancy_registry_unavailable"),
  );
});
