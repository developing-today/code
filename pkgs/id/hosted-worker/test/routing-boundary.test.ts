// #3400: the raw USERS namespace binding is owned exclusively by the
// routing module (src/routing.ts). No application path may bypass it:
// object IDs and stubs must come from the SAME jurisdiction-restricted
// namespace via userStub(). This static test enforces that boundary so a
// future raw-binding bypass fails loudly here instead of silently
// producing a second, empty user store for a missing jurisdiction.
//
// Allowed touches:
// - src/routing.ts: the module itself.
// - src/worker.ts: the front door, which passes env.USERS into
//   userStub() but never derives IDs or stubs itself.
// - src/tenant-ops.ts: the platform-only tenant Worker transfer passes
//   its persisted tenant identity/jurisdiction into userStub() to reach
//   the previous UserDO; it never derives IDs or stubs itself.
// - src/tenant-worker-binding.ts: WFP binding metadata only.
// - src/test-harness.ts: the test-only entry point (wrangler.test.toml);
//   it self-declares TEST-ONLY and the app wrangler.toml must not
//   reference it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const testDir = fileURLToPath(new URL(".", import.meta.url));
const srcDir = join(testDir, "..", "src");
const pkgDir = join(testDir, "..");

function collectTs(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir).sort()) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      collectTs(full, out);
    } else if (entry.endsWith(".ts")) {
      out.push(full);
    }
  }
  return out;
}

function filesContaining(pattern: RegExp): string[] {
  return collectTs(srcDir)
    .filter((full) => pattern.test(readFileSync(full, "utf8")))
    .map((full) => full.slice(srcDir.length + 1).replace(/\\/g, "/"));
}

test("namespace derivation exists only in the routing module and the test harness", () => {
  assert.deepEqual(filesContaining(/idFromName/), ["routing.ts", "test-harness.ts"]);
});

test("jurisdiction restriction is selected only in the routing module and the test harness", () => {
  assert.deepEqual(filesContaining(/\.jurisdiction\(/), ["routing.ts", "test-harness.ts"]);
});

test("raw USERS references are confined to routing, WFP metadata, the front door, and platform transfer", () => {
  assert.deepEqual(filesContaining(/\bUSERS\b/), [
    "routing.ts",
    "tenant-ops.ts",
    "tenant-worker-binding.ts",
    "worker.ts",
  ]);
});

test("platform transfer reaches the row-bound source only through userStub (oracle: guarded namespace-use boundary)", () => {
  const ops = readFileSync(join(srcDir, "tenant-ops.ts"), "utf8");
  const upload = ops.match(/private async uploadWorker\b[\s\S]*?(?=\n  private async )/)?.[0];
  assert.ok(upload, "the platform transfer must remain in uploadWorker");
  // This is a control-plane exception, not permission for arbitrary ops
  // paths to use the namespace. Keep both actual binding reads here:
  // the missing-binding guard and the jurisdiction-restricted helper.
  const bindingReads = /\b(?:this\.)?env\.USERS\b/g;
  assert.deepEqual(ops.match(bindingReads), ["this.env.USERS", "this.env.USERS"]);
  assert.deepEqual(upload.match(bindingReads), ["this.env.USERS", "this.env.USERS"]);
  const guard = 'this.requireActor(actor, ["platform"], "tenant Worker upload")';
  assert.ok(upload.includes(guard), "only the platform actor may start source transfer");
  assert.ok(upload.indexOf(guard) < upload.indexOf("this.env.USERS"), "authorization precedes namespace access");
  assert.ok(
    upload.includes("const jurisdiction = parseJurisdiction(row.jurisdiction)"),
    "jurisdiction comes from the persisted tenant row",
  );
  assert.ok(
    upload.includes("userStub(this.env.USERS, row.tenant_id, jurisdiction)"),
    "source routing uses the row's identity and jurisdiction",
  );
  assert.equal((ops.match(/\buserStub\s*\(/g) ?? []).length, 1, "no other ops path may create a source stub");
});

test("the front door never derives IDs or stubs itself", () => {
  const worker = readFileSync(join(srcDir, "worker.ts"), "utf8");
  assert.ok(!/idFromName/.test(worker), "worker.ts must not call idFromName");
  assert.ok(!/\.jurisdiction\(/.test(worker), "worker.ts must not select a jurisdiction namespace");
  assert.ok(worker.includes("userStub(env.USERS,"), "worker.ts must route through userStub(env.USERS, ...)");
});

test("the test harness stays test-only", () => {
  const harness = readFileSync(join(srcDir, "test-harness.ts"), "utf8");
  assert.ok(harness.includes("TEST-ONLY"), "test-harness.ts must keep its TEST-ONLY declaration");
  const appConfig = readFileSync(join(pkgDir, "wrangler.toml"), "utf8");
  assert.ok(!appConfig.includes("test-harness"), "the app wrangler.toml must not reference the test harness");
});
