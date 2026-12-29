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
              plans.push({ args, details: db.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map((row) => row.detail) });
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
    const [{ args, details }] = plans;
    // The second arm of UNION ALL lists up to 128 custom boards for the same app.
    const rankedArgs = cohort === "default" || cohort === "all" ? ["bricks"] : ["bricks", cohort];
    assert.deepEqual(args, [...rankedArgs, "bricks", 128]);
    const searches = details.filter((detail) => detail.startsWith("SEARCH runs_public "));
    assert.equal(searches.length, 2, JSON.stringify(details));
    assert.match(searches[0], cohort === "default" || cohort === "all"
      ? /SEARCH runs_public USING INDEX runs_public_board_all_rank .*app_id=\?/
      : /SEARCH runs_public USING INDEX runs_public_board_rank .*app_id=\?.*settings_hash=\?/);
    assert.match(searches[1], /USING (?:COVERING )?INDEX runs_public_custom_boards .*app_id=\?/);
    assert.doesNotMatch(details.join("\n"), /TEMP B-TREE|SCAN runs_public/);
  });
}
