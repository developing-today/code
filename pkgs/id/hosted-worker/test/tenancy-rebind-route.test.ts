// Hosted Worker entry point for the signed rebind writer (#15480).
//
// Oracle: #2258 §4 and the canonical RebindRecord in hosted_binding.rs.
// A matching service signature and new-key countersignature may update
// only the named central binding; malformed or forged records change none.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import worker from "../src/worker.ts";
import {
  REBIND_RECORD_DOMAIN,
  rebindRecordCanonicalBytes,
  rebindRecordCountersignBytes,
  type TenancyDatabase,
  type SignedRebindRecord,
} from "../src/tenancy-registry.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");
const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NOW = "2026-12-10T00:00:00Z";

function database(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const migrations = readdirSync(migrationsDir)
    .filter((file) => file.endsWith(".sql"))
    .sort();
  db.exec(migrations.map((file) => readFileSync(join(migrationsDir, file), "utf8")).join("\n"));
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES ('acct', 'subject', NULL, ?, 'active', 'standard')",
  ).run(NOW);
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
  };
}

const hex = (bytes: Uint8Array) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

async function signer() {
  const pair = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
  const publicRaw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  return {
    publicRaw,
    publicHex: hex(publicRaw),
    async sign(message: Uint8Array) {
      return hex(new Uint8Array(await crypto.subtle.sign("Ed25519", pair.privateKey, message as BufferSource)));
    },
  };
}

async function signedRecord(
  service: Awaited<ReturnType<typeof signer>>,
  newKey: Awaited<ReturnType<typeof signer>>,
  oldIrohId: string,
): Promise<SignedRebindRecord> {
  const unsigned: SignedRebindRecord = {
    rebindId: "rebind-route-1",
    bindingId: BINDING,
    oldIrohId,
    newIrohId: newKey.publicHex,
    effectiveAt: NOW,
    via: "old-key-signature",
    serviceSignature: "",
    newKeyCountersignature: "",
  };
  return {
    ...unsigned,
    serviceSignature: await service.sign(rebindRecordCanonicalBytes(unsigned)),
    newKeyCountersignature: await newKey.sign(rebindRecordCountersignBytes(unsigned)),
  };
}

function rustWireRecord(record: SignedRebindRecord): Record<string, string> {
  return {
    rebind_id: record.rebindId,
    binding_id: record.bindingId,
    old_iroh_id: record.oldIrohId,
    new_iroh_id: record.newIrohId,
    effective_at: record.effectiveAt,
    via: record.via,
    service_signature: record.serviceSignature,
    new_key_countersignature: record.newKeyCountersignature,
  };
}

function post(body: unknown) {
  return new Request("https://hosted.internal/v1/internal/bindings/rebind", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

test("signed rebind route writes through the central registry using the Rust wire record", async () => {
  const db = database();
  const oldKey = await signer();
  const newKey = await signer();
  const service = await signer();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'acct', ?, 'active', ?)",
  ).run(BINDING, oldKey.publicHex, NOW);
  const record = await signedRecord(service, newKey, oldKey.publicHex);

  const response = await worker.fetch(post(rustWireRecord(record)), {
    TENANCY_DB: registryDatabase(db),
    REBIND_SERVICE_PUBLIC_KEY: service.publicHex,
  } as never);

  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    result: "rebound",
    binding_id: BINDING,
    iroh_id: newKey.publicHex,
    status: "active",
  });
  assert.equal(db.prepare("SELECT iroh_id FROM binding WHERE binding_id = ?").get(BINDING)?.iroh_id, newKey.publicHex);
});

test("the rebind route refuses a forged service signature without changing the binding", async () => {
  const db = database();
  const oldKey = await signer();
  const newKey = await signer();
  const trustedService = await signer();
  const otherService = await signer();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'acct', ?, 'active', ?)",
  ).run(BINDING, oldKey.publicHex, NOW);
  const forged = await signedRecord(otherService, newKey, oldKey.publicHex);

  const response = await worker.fetch(post(rustWireRecord(forged)), {
    TENANCY_DB: registryDatabase(db),
    REBIND_SERVICE_PUBLIC_KEY: trustedService.publicHex,
  } as never);

  assert.equal(response.status, 403);
  assert.equal(((await response.json()) as { error: string }).error, "rebind_record_unverified");
  assert.equal(db.prepare("SELECT iroh_id FROM binding WHERE binding_id = ?").get(BINDING)?.iroh_id, oldKey.publicHex);
});

test("the rebind route fails closed until its trusted service key and registry are configured", async () => {
  const response = await worker.fetch(post({}), {} as never);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "rebind_service_unconfigured");
});

test("the canonical signature domain matches the hosted binding service", () => {
  assert.equal(REBIND_RECORD_DOMAIN, "id-rebind-record/v1");
});

test("a committed rebind tells the binding's UserDO, in its own jurisdiction only, to drop its registry stamp", async () => {
  const db = database();
  const oldKey = await signer();
  const newKey = await signer();
  const service = await signer();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'acct', ?, 'active', ?)",
  ).run(BINDING, oldKey.publicHex, NOW);
  db.prepare(
    "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'db', 'https://db.example', 'eu', 'turso', 'active', 1, ?)",
  ).run(BINDING, NOW);
  const calls: { jurisdiction: string[]; name: string[]; paths: string[]; drop: (string | null)[] } = {
    jurisdiction: [],
    name: [],
    paths: [],
    drop: [],
  };
  const users = {
    jurisdiction(j: string) {
      calls.jurisdiction.push(j);
      return users;
    },
    idFromName(name: string) {
      calls.name.push(name);
      return { name };
    },
    get() {
      return {
        async fetch(r: Request) {
          calls.paths.push(`${r.method} ${new URL(r.url).pathname}`);
          calls.drop.push(r.headers.get("x-hosted-registry-drop"));
          return new Response(null, { status: 204 });
        },
      };
    },
  };
  const record = await signedRecord(service, newKey, oldKey.publicHex);
  const response = await worker.fetch(post(rustWireRecord(record)), {
    TENANCY_DB: registryDatabase(db),
    REBIND_SERVICE_PUBLIC_KEY: service.publicHex,
    USERS: users,
  } as never);
  assert.equal(response.status, 200);
  assert.deepEqual(calls, {
    jurisdiction: ["eu"],
    name: [BINDING],
    paths: ["POST /v1/registry/drop"],
    drop: ["1"],
  });
});

test("a refused rebind drops nothing", async () => {
  const db = database();
  const oldKey = await signer();
  const newKey = await signer();
  const service = await signer();
  const forger = await signer();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'acct', ?, 'active', ?)",
  ).run(BINDING, oldKey.publicHex, NOW);
  let fetched = 0;
  const users = {
    jurisdiction() {
      return users;
    },
    idFromName(name: string) {
      return { name };
    },
    get() {
      return {
        async fetch() {
          fetched++;
          return new Response(null, { status: 204 });
        },
      };
    },
  };
  const record = await signedRecord(forger, newKey, oldKey.publicHex);
  const response = await worker.fetch(post(rustWireRecord(record)), {
    TENANCY_DB: registryDatabase(db),
    REBIND_SERVICE_PUBLIC_KEY: service.publicHex,
    USERS: users,
  } as never);
  assert.equal(response.status, 403);
  assert.equal(fetched, 0);
});
