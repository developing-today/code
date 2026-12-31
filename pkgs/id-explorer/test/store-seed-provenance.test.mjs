import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { storeActor, storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const repoRoot = resolve(here, "../../..");

const COMMIT_PINNED_DT_TREE_RE =
  /^https:\/\/github\.com\/developing-today\/code\/tree\/([0-9a-f]{40})\/(.+)$/;

test("oracle: 100% of /try/store/api listings have non-empty license, author, copyright, and a 40-hex commit-pinned sourceUrl whose repo path exists on disk (Round 7 G3)", async t => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "owner@example.org", "owner@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();

  assert.ok(Array.isArray(listings) && listings.length >= 400, `Expected >=400 listings, got ${listings?.length}`);

  const missingLicense = [];
  const missingSourceUrl = [];
  const badSourceUrl = [];
  const missingOnDisk = [];

  for (const item of listings) {
    if (typeof item.license !== "string" || !item.license.trim()) {
      missingLicense.push(item.id);
    }
    if (typeof item.author !== "string" || !item.author.trim()) {
      missingLicense.push(`${item.id}(author)`);
    }
    if (typeof item.copyright !== "string" || !item.copyright.trim()) {
      missingLicense.push(`${item.id}(copyright)`);
    }
    if (typeof item.sourceUrl !== "string" || !item.sourceUrl.trim()) {
      missingSourceUrl.push(item.id);
      continue;
    }
    const match = COMMIT_PINNED_DT_TREE_RE.exec(item.sourceUrl);
    if (!match) {
      badSourceUrl.push(`${item.id}: ${item.sourceUrl}`);
      continue;
    }
    const repoRelPath = match[2];
    const absPath = resolve(repoRoot, repoRelPath);
    if (!existsSync(absPath)) {
      missingOnDisk.push(`${item.id}: ${repoRelPath}`);
    }
  }

  assert.deepEqual(missingLicense, [], `Listings missing license/author/copyright: ${missingLicense.join(", ")}`);
  assert.deepEqual(missingSourceUrl, [], `Listings missing sourceUrl: ${missingSourceUrl.join(", ")}`);
  assert.deepEqual(badSourceUrl, [], `Listings with non-40-hex commit-pinned sourceUrl: ${badSourceUrl.join(", ")}`);
  assert.deepEqual(missingOnDisk, [], `Listings whose sourceUrl repo path does not exist on disk: ${missingOnDisk.join(", ")}`);

  // Spot-check the 12 web-native/platform seeds and everyday-tool seeds explicitly
  const byId = new Map(listings.map(x => [x.id, x]));
  for (const id of [
    "flight", "warehouse-sim", "crew-calls", "signal-loom", "table-workshop",
    "peers", "graph", "summit-circuit", "powder-gates", "windward", "skyline-roll",
    "web-wasm", "bill-split", "trip-cost",
  ]) {
    const item = byId.get(id);
    assert.ok(item, `Expected seed listing "${id}" in /try/store/api`);
    assert.ok(item.license && item.license.trim(), `${id} must have license`);
    assert.match(item.sourceUrl, COMMIT_PINNED_DT_TREE_RE, `${id} must have 40-hex commit-pinned sourceUrl`);
  }
});
