// D1's schema and SQLite data are the oracle for the exact source rows and
// their latest-first ordering. The HTTP route must expose only this fixed
// projection to an authenticated feed service caller.
import assert from "node:assert/strict";
import { test } from "node:test";
import { sha256Hex } from "../src/auth.ts";
import { buildDeps } from "../src/worker.ts";
import { dispatch } from "../src/router.ts";
import { withDb } from "./d1-double.ts";
import { bearerReq, BINDING_A } from "./helpers.ts";

const TOKEN = ["ainventory", "feed", "test", "credential", "0123456789abcdef"].join("-");
const OLD = "11111111-1111-1111-1111-111111111111";
const LATEST = "22222222-2222-2222-2222-222222222222";

test("authenticated source route returns the D1 drive-workbook register newest first", withDb(async (d1) => {
  d1.db.exec(`create table ainventory_sources(
    id integer primary key, name text, kind text, drive_file_id text,
    drive_modified_at text, import_batch text, imported_at text, note text
  )`);
  d1.db.prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)").run(
    1, "old workbook", "drive-workbook", "file-old", "2026-11-01", OLD, "2026-11-01T00:00:00Z", null,
  );
  d1.db.prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)").run(
    2, "latest workbook", "drive-workbook", "file-latest", "2026-11-02", LATEST, "2026-11-02T00:00:00Z", "private note",
  );
  d1.db.prepare("insert into ainventory_sources values(?,?,?,?,?,?,?,?)").run(
    3, "other source", "manual", null, null, null, null, null,
  );

  const fixture = JSON.stringify({ service_tokens: [{
    sha256: await sha256Hex(TOKEN), binding_id: BINDING_A, routes: ["feed"], active: true,
  }] });
  const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture, FLEET_CONFIG_D1: d1 });
  const response = await dispatch(bearerReq("/v1/feed/ainventory-sources", TOKEN), deps);
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    route: "fleet-config-ainventory-sources",
    batches: [
      { importBatch: LATEST, name: "latest workbook", importedAt: "2026-11-02T00:00:00Z", driveModifiedAt: "2026-11-02" },
      { importBatch: OLD, name: "old workbook", importedAt: "2026-11-01T00:00:00Z", driveModifiedAt: "2026-11-01" },
    ],
  });
}));

test("source route refuses unauthenticated and unsupported reads", async () => {
  const fixture = JSON.stringify({ service_tokens: [{
    sha256: await sha256Hex(TOKEN), binding_id: BINDING_A, routes: ["feed"], active: true,
  }] });
  const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture });
  const unauthenticated = await dispatch(new Request("https://fleet-hosted.test/v1/feed/ainventory-sources"), deps);
  assert.equal(unauthenticated.status, 401);
  const unsupported = await dispatch(new Request(
    "https://fleet-hosted.test/v1/feed/ainventory-sources?sql=select%20*",
    { headers: { authorization: `Bearer ${TOKEN}` } },
  ), deps);
  assert.equal(unsupported.status, 400);
});

test("source route fails closed when the fleet-config D1 binding is absent", async () => {
  const fixture = JSON.stringify({ service_tokens: [{
    sha256: await sha256Hex(TOKEN), binding_id: BINDING_A, routes: ["feed"], active: true,
  }] });
  const deps = buildDeps({ TENANCY_FIXTURE_JSON: fixture });
  const response = await dispatch(bearerReq("/v1/feed/ainventory-sources", TOKEN), deps);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "ainventory_source_store_not_configured");
});
