import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";

const catalogPath = fileURLToPath(new URL("../src/packaged.json", import.meta.url));

test("browser catalog includes web apps and excludes world-only apps", async () => {
  const catalog = JSON.parse(await readFile(catalogPath, "utf8"));
  const seedPlanner = catalog.find(app => app.id === "seed-germination-planner");
  assert.equal(seedPlanner?.title, "Seed Germination Planner");
  assert.ok(seedPlanner.platforms.includes("Web"));
  assert.equal(catalog.some(app => app.id === "harbor-hex"), false);
});
