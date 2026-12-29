import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// #22061 oracle: POST /api/alerts must validate extension
// compatibility and every extension value BEFORE store.postIncident
// persists anything — postIncident inserts the incident / increments
// occurrences durably, so a 400 returned after it left the rejected
// submission behind in the ledger. This is a source-order contract
// test (the route handler needs the live intake bearer + stores, so
// the ordering invariant is pinned where it is decided).
const src = readFileSync(join(import.meta.dir, "../src/server-alert-routes.ts"), "utf8");
const handlerStart = src.indexOf('path === "/api/alerts"');
const handler = src.slice(handlerStart);
const postIncidentAt = handler.indexOf("store.postIncident");

describe("alert intake validation order (#22061)", () => {
  test("the handler persists via postIncident", () => {
    expect(handlerStart).toBeGreaterThan(-1);
    expect(postIncidentAt).toBeGreaterThan(-1);
  });

  test("extension exclusivity is rejected before persistence", () => {
    const at = handler.indexOf("extensions are mutually exclusive");
    expect(at).toBeGreaterThan(-1);
    expect(at).toBeLessThan(postIncidentAt);
    const coRide = handler.indexOf("healthHook extension may only co-ride with stackHealth");
    expect(coRide).toBeGreaterThan(-1);
    expect(coRide).toBeLessThan(postIncidentAt);
  });

  test("every extension value is validated before persistence", () => {
    for (const call of [
      "validateNeedsUser(needsUserExtension.value)",
      "validateStackHealth(ext.stackHealth)",
      "validateDecisionSet(ext.decisionSet)",
      "validateHealthHook(ext.healthHook)",
    ]) {
      const at = handler.indexOf(call);
      expect(at).toBeGreaterThan(-1);
      expect(at).toBeLessThan(postIncidentAt);
    }
  });
});
