import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";

const catalogPath = fileURLToPath(new URL("../src/packaged.json", import.meta.url));

test("browser catalog includes web-capable apps including newly adapted harbor-hex", async () => {
  const catalog = JSON.parse(await readFile(catalogPath, "utf8"));
  const seedPlanner = catalog.find(app => app.id === "seed-germination-planner");
  assert.equal(seedPlanner?.title, "Seed Germination Planner");
  assert.ok(seedPlanner.platforms.includes("Web"));
  const harborHex = catalog.find(app => app.id === "harbor-hex");
  assert.ok(harborHex, "harbor-hex now declares web adapter and roc-web-wasm");
  assert.ok(harborHex.platforms.includes("Web"));
});
