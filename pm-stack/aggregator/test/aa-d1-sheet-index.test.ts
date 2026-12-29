import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { aaNumericInputsSql, aaSectionQueries, assertAaNumericInputs } from "../src/aa-turso-sql.ts";

test("D1 sheet lookup index narrows scans without changing validation or read-through", () => {
  const db = new Database(":memory:");
  try {
    db.exec(
      "CREATE TABLE ainventory_sheet_rows (id INTEGER PRIMARY KEY, source_id INTEGER, import_batch TEXT, sheet_name TEXT, row_index INTEGER, data TEXT);",
    );
    const old = "11111111-1111-1111-1111-111111111111";
    const active = "22222222-2222-2222-2222-222222222222";
    const added = "33333333-3333-3333-3333-333333333333";
    const insert = db.query(
      "INSERT INTO ainventory_sheet_rows (import_batch,sheet_name,row_index,data) VALUES (?,?,?,?)",
    );
    const put = (batch: string, sheet: string, row: number, cells: unknown[]) =>
      insert.run(batch, sheet, row, JSON.stringify({ cells }));
    db.transaction(() => {
      for (let i = 0; i < 1000; i++) put(old, "Rankings", i + 4, ["x", "", "", "", "", "", "BAD", "", "", 3, 4, 5]);
      put(active, "Controls", 7, ["", "", "40"]);
      put(active, "Controls", 8, ["", "", ".7"]);
      put(active, "Controls", 9, ["", "", ".3"]);
      put(active, "Test_Runs", 3, ["three"]);
      put(active, "Test_Runs", 2, ["two"]);
      put(active, "An unrelated tab", 4, ["BAD", "BAD", "BAD"]);
    })();

    const cells = (batch: string) =>
      (db.query(aaNumericInputsSql(batch)).all() as { cell: unknown }[]).sort((a, b) =>
        String(a.cell).localeCompare(String(b.cell)),
      );
    const rows = (batch: string) => db.query(aaSectionQueries(batch).testRunRows).get();
    const plan = (sql: string) =>
      (db.query("EXPLAIN QUERY PLAN " + sql).all() as { detail: string }[]).map(({ detail }) => detail);

    const before = cells(active);
    const beforeRows = rows(active);
    expect(before).toHaveLength(3);
    expect(plan(aaNumericInputsSql(active))).toContain("SCAN s");

    // Run the exact deployable SQL twice to exercise idempotence.
    const indexSql = readFileSync(new URL("../scripts/ainventory-sheet-rows-d1-index.sql", import.meta.url), "utf8");
    db.exec(indexSql);
    db.exec(indexSql);
    const name = "ainventory_sheet_rows_batch_sheet_row_idx";
    for (const sql of [aaNumericInputsSql(active), aaSectionQueries(active).testRunRows]) {
      expect(plan(sql).some((detail) => detail.includes("SEARCH") && detail.includes(name))).toBe(true);
    }
    expect(cells(active)).toEqual(before);
    expect(rows(active)).toEqual(beforeRows);
    expect(() => assertAaNumericInputs(cells(active))).not.toThrow();
    expect(() => assertAaNumericInputs(cells(old))).toThrow("malformed numeric input");

    put(added, "Controls", 7, ["", "", "100"]);
    expect(cells(added)).toEqual([{ cell: "100" }]);
    put(active, "Controls", 7, ["", "", "BAD"]);
    expect(() => assertAaNumericInputs(cells(active))).toThrow("malformed numeric input");
    db.query("DELETE FROM ainventory_sheet_rows WHERE import_batch=? AND sheet_name=? AND row_index=?").run(
      active,
      "Controls",
      7,
    );
    expect(cells(active)).toHaveLength(2);
    expect(() => assertAaNumericInputs(cells(active))).not.toThrow();
    expect(cells(added)).toEqual([{ cell: "100" }]);
  } finally {
    db.close();
  }
});
