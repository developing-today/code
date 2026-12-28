import assert from "node:assert/strict";
import test from "node:test";

test("Launchpad catalog read budgets hold with 100,000 visits and 2,048 viewers", async (t) => {
  // Keep lease and projection expiry independent of CI scheduling speed.
  t.mock.timers.enable({ apis: ["Date"], now: 1_800_000_000_000 });
  await import("./catalog-burst.mjs");
});

test("a partially installed warehouse schema is repaired once on reopen", async (t) => {
  const { catalogDb } = await import("./catalog-db.mjs");
  const { Catalog } = await import("../src/catalog.mjs");
  const db = catalogDb();
  t.after(() => db.close());
  new Catalog(db.sql, []);
  db.sql.exec("INSERT INTO arcade_layout VALUES (0,'flight',123,'admin')");
  db.sql.exec("DROP INDEX cabinet_history_lookup");
  new Catalog(db.sql, []);
  assert.equal(db.sql.exec("SELECT id FROM arcade_layout WHERE slot=0").toArray()[0].id, "flight");
  assert.equal(db.sql.exec("SELECT name FROM sqlite_master WHERE type='index' AND name='cabinet_history_lookup'").toArray().length, 1);
  const statements = [];
  new Catalog({ exec(query, ...args) {
    statements.push(query);
    return db.sql.exec(query, ...args);
  } }, []);
  assert.ok(!statements.some(q => /^CREATE .* (?:cabinet_|arcade_layout)/.test(q)));
});
