// Hosted Worker route for the first verified login account and binding (#15480).
//
// Oracle: the central tenancy migrations enforce one provider subject,
// one active binding per account, and the account foreign key. Only the
// configured login service may submit records already verified upstream.

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import worker from "../src/worker.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");
const NOW = "2026-12-10T00:00:00Z";
const TOKEN = "trusted-login-service-write-token";

function database(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const migrations = readdirSync(migrationsDir)
    .filter((file) => file.endsWith(".sql"))
    .sort();
  db.exec(migrations.map((file) => readFileSync(join(migrationsDir, file), "utf8")).join("\n"));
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

function record() {
  return {
    account: {
      account_id: "acct-initial",
      sub: "oidc:issuer:subject-1",
      email_contact: "owner@example.invalid",
      created_at: NOW,
      tier: "standard",
    },
    binding: {
      binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      account_id: "acct-initial",
      iroh_id: "b".repeat(64),
      bound_at: NOW,
    },
  };
}

function post(body: unknown, token = TOKEN) {
  const headers = new Headers({ "content-type": "application/json" });
  if (token) headers.set("authorization", `Bearer ${token}`);
  return new Request("https://hosted.internal/v1/internal/tenancy/initial-binding", {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
}

function read(path: string, token = TOKEN) {
  const headers = new Headers();
  if (token) headers.set("authorization", `Bearer ${token}`);
  return new Request(`https://hosted.internal${path}`, { method: "GET", headers });
}

function rows(db: DatabaseSync) {
  return {
    accounts: db
      .prepare("SELECT account_id, sub, state, tier FROM account")
      .all()
      .map((row) => ({ ...row })),
    bindings: db
      .prepare("SELECT binding_id, account_id, iroh_id, status FROM binding")
      .all()
      .map((row) => ({ ...row })),
  };
}

test("trusted login service writes the first account and binding through the central registry", async () => {
  const db = database();
  const env = {
    TENANCY_DB: registryDatabase(db),
    TENANCY_REGISTRY_WRITE_TOKEN: TOKEN,
  } as never;

  const response = await worker.fetch(post(record()), env);

  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    result: "registered",
    account_id: "acct-initial",
    sub: "oidc:issuer:subject-1",
    binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    iroh_id: "b".repeat(64),
    binding_status: "active",
  });
  assert.deepEqual(rows(db), {
    accounts: [{ account_id: "acct-initial", sub: "oidc:issuer:subject-1", state: "active", tier: "standard" }],
    bindings: [
      {
        binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        account_id: "acct-initial",
        iroh_id: "b".repeat(64),
        status: "active",
      },
    ],
  });
});

test("authenticated central reads return account and binding state and represent absence explicitly", async () => {
  // Oracle: each GET reflects rows written in the tenancy database; absence is
  // explicit and an unauthenticated request cannot read identity state.
  const db = database();
  const env = { TENANCY_DB: registryDatabase(db), TENANCY_REGISTRY_WRITE_TOKEN: TOKEN } as never;
  assert.equal(
    (await worker.fetch(read("/v1/internal/tenancy/account?sub=oidc%3Aissuer%3Asubject-1"), env)).status,
    200,
  );
  const missing = await worker.fetch(read("/v1/internal/tenancy/account?sub=oidc%3Aissuer%3Asubject-1"), env);
  assert.deepEqual(await missing.json(), { result: "missing" });
  assert.equal(
    (await worker.fetch(read("/v1/internal/tenancy/account?sub=oidc%3Aissuer%3Asubject-1", "wrong"), env)).status,
    401,
  );
  assert.equal((await worker.fetch(post(record()), env)).status, 200);
  const account = await worker.fetch(read("/v1/internal/tenancy/account?sub=oidc%3Aissuer%3Asubject-1"), env);
  assert.deepEqual(await account.json(), {
    result: "found",
    accountId: "acct-initial",
    sub: "oidc:issuer:subject-1",
    state: "active",
    tier: "standard",
  });
  const binding = await worker.fetch(
    read("/v1/internal/tenancy/binding?binding_id=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    env,
  );
  assert.deepEqual(await binding.json(), {
    result: "found",
    bindingId: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    bindingStatus: "active",
    accountState: "active",
    accountId: "acct-initial",
    irohId: "b".repeat(64),
  });
  const absent = await worker.fetch(
    read("/v1/internal/tenancy/binding?binding_id=cccccccccccccccccccccccccccccccc"),
    env,
  );
  assert.deepEqual(await absent.json(), { result: "missing" });
});

test("initial binding writes require the configured trusted login service", async () => {
  const db = database();
  const env = {
    TENANCY_DB: registryDatabase(db),
    TENANCY_REGISTRY_WRITE_TOKEN: TOKEN,
  } as never;

  const response = await worker.fetch(post(record(), "wrong-token"), env);

  assert.equal(response.status, 401);
  assert.equal(((await response.json()) as { error: string }).error, "registry_write_auth_required");
  assert.deepEqual(rows(db), { accounts: [], bindings: [] });
});

test("initial account and binding must name the same service-minted account", async () => {
  const db = database();
  const body = record();
  body.binding.account_id = "acct-other";
  const response = await worker.fetch(post(body), {
    TENANCY_DB: registryDatabase(db),
    TENANCY_REGISTRY_WRITE_TOKEN: TOKEN,
  } as never);

  assert.equal(response.status, 400);
  assert.equal(((await response.json()) as { error: string }).error, "account_binding_mismatch");
  assert.deepEqual(rows(db), { accounts: [], bindings: [] });
});

test("initial binding route stays closed without its login service token", async () => {
  const response = await worker.fetch(post(record()), {
    TENANCY_DB: registryDatabase(database()),
  } as never);

  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "registry_write_unconfigured");
});
