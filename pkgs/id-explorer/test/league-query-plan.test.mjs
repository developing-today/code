import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { catalogDb } from "./catalog-db.mjs";
import { leagueResponse } from "../src/league.mjs";
import { runsPublicSchemaSql } from "../src/runs.mjs";

for (const cohort of ["b".repeat(64), "default", "all"]) {
  test(`league reads use an indexed runs_public search for ${cohort} cohort`, async (t) => {
    const db = new DatabaseSync(":memory:");
    const storage = catalogDb();
    t.after(() => { db.close(); storage.close(); });
    for (const stmt of runsPublicSchemaSql) db.exec(stmt);

    const plans = [];
    const GRAPH = {
      prepare(sql) {
        const query = (args) => ({
          async all() {
            if (/FROM runs_public\s+WHERE app_id=\?/.test(sql)) {
              const scoreArgs = cohort === "default" || cohort === "all" ? ["bricks"] : ["bricks", cohort];
              // The same statement reads scores and up to 128 custom board IDs.
              // Both branches must bind the same app, without broadening the score cohort.
              assert.deepEqual(args, [...scoreArgs, "bricks", 128]);
              plans.push(db.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map((row) => row.detail));
            }
            return { results: db.prepare(sql).all(...args) };
          },
        });
        return { bind: (...args) => query(args), all: () => query([]).all() };
      },
    };
    const response = await leagueResponse(
      new Request(`https://id.test/try/league/api?scope=bricks&cohort=${cohort}`),
      storage, null, () => true, { GRAPH },
    );
    assert.equal(response.status, 200);
    assert.equal((await response.json()).sources.runsPublic, true);
    assert.equal(plans.length, 1, JSON.stringify(plans));
    const [plan] = plans;
    const union = plan.findIndex((detail) => detail === "UNION ALL");
    assert.ok(union > 0, JSON.stringify(plan));
    const scorePlan = plan.slice(0, union);
    const scoreSearches = scorePlan.filter((detail) => /^(SCAN|SEARCH) runs_public\b/.test(detail));
    assert.equal(scoreSearches.length, 1, JSON.stringify(scorePlan));
    assert.match(scoreSearches[0], cohort === "default" || cohort === "all"
      ? /SEARCH runs_public USING INDEX runs_public_board_all_rank .*app_id=\?/
      : /SEARCH runs_public USING INDEX runs_public_board_rank .*app_id=\?.*settings_hash=\?/);
    assert.ok(scorePlan.every((detail) => !detail.includes("TEMP B-TREE")), JSON.stringify(scorePlan));
    assert.ok(plan.slice(union + 1).some((detail) =>
      /^SEARCH runs_public .*app_id=\?/.test(detail)), JSON.stringify(plan));
  });
}
