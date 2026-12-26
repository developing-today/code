import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

const bench = fileURLToPath(new URL("./graph-scale-bench.mjs", import.meta.url));

test("graph-only stream run skips save output while retaining graph measurement", () => {
  const run = spawnSync(
    process.execPath,
    [
      bench,
      "--tiers", "1",
      "--large-mib", "1",
      "--shards", "1",
      "--samples", "10",
      "--skip-tiers",
      "--skip-tiny",
      "--skip-churn",
      "--skip-save",
    ],
    { encoding: "utf8", timeout: 60_000 },
  );

  assert.equal(run.status, 0, run.stderr);
  const report = JSON.parse(run.stdout);
  assert.equal(report.largeMediaStreaming.length, 1);
  assert.equal(report.largeMediaStreaming[0].totalMiB, 1);
  assert.equal(report.saveObjectsLargeStreaming, null);
});
