// Two separately compiled hosts and an OS process boundary. Synthetic local
// loans only: this does not model sync, a browser UI, or physical scanners.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const moduleAt = (file) => readFile(new URL("../apps/lending/" + file, import.meta.url));
const checkout = "checkout DRILL-01 BORROWER-ALICE";
const correctReturn = "return DRILL-01 BORROWER-ALICE";
const snapshotLoans = app => JSON.parse(app.snapshot()).loans;
const deskRecords = app => JSON.parse(app.records());
const expectedLoan = [{ equipment: "DRILL-01", borrower: "BORROWER-ALICE" }];

if (process.argv[2] === "--produce") {
  const plaza = await open({ plaza: await moduleAt("program/lending.wasm") }, "plaza", 11);
  plaza.update(1, checkout);
  assert.deepEqual(snapshotLoans(plaza), expectedLoan);
  assert.equal(deskRecords(plaza).active_loan_count, 1);
  process.stdout.write(plaza.snapshot());
} else {
  const source = spawnSync(process.execPath, [fileURLToPath(import.meta.url), "--produce"], {
    encoding: "utf8", timeout: 20_000, maxBuffer: 1024 * 1024,
  });
  if (source.error) throw source.error;
  assert.equal(source.status, 0, source.stderr);
  assert.deepEqual(JSON.parse(source.stdout).loans, expectedLoan);
  const webBytes = { web: await moduleAt("web/lending-web.wasm") };
  const app = await open(webBytes, "web", 24);
  assert.deepEqual(snapshotLoans(app), []);
  app.restore(source.stdout);
  assert.equal(app.snapshot(), source.stdout);
  for (const [input, error] of [
    [checkout, /already on loan/],
    ["return DRILL-01 BORROWER-BOB", /borrower code does not match/],
  ]) {
    app.update(1, input);
    assert.equal(deskRecords(app).ok, false);
    assert.match(deskRecords(app).message, error);
    assert.equal(app.snapshot(), source.stdout);
  }
  app.update(1, correctReturn);
  assert.equal(deskRecords(app).ok, true);
  assert.match(deskRecords(app).message, /RETURNED DRILL-01/);
  assert.deepEqual(snapshotLoans(app), []);
  const returned = app.snapshot();
  const cold = await open(webBytes, "web", 25);
  cold.restore(returned);
  cold.update(1, correctReturn);
  assert.equal(deskRecords(cold).ok, false);
  assert.match(deskRecords(cold).message, /already available/);
  assert.equal(cold.snapshot(), returned);
  cold.update(1, "glance");
  const publicView = cold.records();
  const drill = JSON.parse(publicView).equipment.find(item => item.code === "DRILL-01");
  assert.equal(drill.available, true);
  assert.doesNotMatch(publicView, /borrower|BORROWER/i);
  assert.deepEqual(JSON.parse(source.stdout).loans, expectedLoan);
  console.log("LENDING_PLAZA_WEB_ONCE_OK");
}
