// Pinning test for the #3352 argument contract on
// scripts/quota-forecast-backtest.ts (#12696): unknown arguments, a
// stray positional, and a present-but-valueless option are usage
// errors (exit 2) naming the offending argument, before any file is
// read or written; a valid run over a fixture store writes the
// report, the ledger, and the facts.
import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = join(import.meta.dir, "../scripts/quota-forecast-backtest.ts");

async function runScript(args: string[]): Promise<{ code: number; stderr: string; stdout: string }> {
  const proc = Bun.spawn([process.execPath, script, ...args], { stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()]);
  return { code: await proc.exited, stdout, stderr };
}

describe("quota-forecast-backtest argument contract (#3352)", () => {
  test("unknown argument, stray positional, and valueless option all exit 2 naming the token", async () => {
    const bad = await runScript(["--store-dir", "/nonexistent", "--bogus"]);
    expect(bad.code).toBe(2);
    expect(bad.stderr).toContain("--bogus");

    const stray = await runScript(["--store-dir", "/nonexistent", "extra"]);
    expect(stray.code).toBe(2);
    expect(stray.stderr).toContain("extra");

    const valueless = await runScript(["--store-dir"]);
    expect(valueless.code).toBe(2);
    expect(valueless.stderr).toContain("--store-dir");

    const missing = await runScript([]);
    expect(missing.code).toBe(2);
    expect(missing.stderr).toContain("--store-dir");
  });

  test("a valid run over a fixture store writes report, ledger, and facts", async () => {
    const dir = await mkdtemp(join(tmpdir(), "quota-forecast-backtest-"));
    try {
      const store = join(dir, "store");
      await mkdir(store);
      const reset = "2026-11-20T05:00:00.000Z";
      const lines: string[] = [];
      for (let i = 0; i < 10; i++) {
        lines.push(
          JSON.stringify({
            ts: new Date(Date.parse("2026-11-20T00:00:00Z") + i * 1_800_000).toISOString(),
            serviceId: "cline-pass",
            metricId: "5h",
            value: 10 * (i + 1),
            unit: "pct",
            limit: 100,
            resetsAt: reset,
            source: "api",
            observedBy: "test",
          }),
        );
      }
      await writeFile(join(store, "usage-2026-11.jsonl"), lines.join("\n") + "\n");
      const reportOut = join(dir, "report.md");
      const ledgerOut = join(dir, "ledger.json");
      const factsOut = join(dir, "facts.jsonl");
      const run = await runScript([
        "--store-dir",
        store,
        "--report-out",
        reportOut,
        "--ledger-out",
        ledgerOut,
        "--facts-out",
        factsOut,
      ]);
      expect(run.code).toBe(0);
      const report = await readFile(reportOut, "utf8");
      expect(report).toContain("Per-pool calibration");
      const ledger = JSON.parse(await readFile(ledgerOut, "utf8")) as {
        kind: string;
        pools: { pool: string; rollup: { precision: number | null } }[];
      };
      expect(ledger.kind).toBe("quota-forecast-accuracy");
      expect(ledger.pools.find((p) => p.pool === "cline-pass")?.rollup.precision).toBe(1);
      const facts = (await readFile(factsOut, "utf8")).trim().split("\n");
      expect(facts.length).toBe(8);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });

  // Oracle: the production scorer (buildForecastAccuracyLedger) over
  // this fixture's known outcome — a resetsAt transition bracketed by
  // readings at 01:00 and 02:00 realizes at the 01:30 midpoint, and
  // the one predicted range [01:00, 02:00] covers it with width 1h.
  test("a run with --predictions scores reset-duration predictions into the ledger (#13258)", async () => {
    const dir = await mkdtemp(join(tmpdir(), "quota-forecast-backtest-predictions-"));
    try {
      const store = join(dir, "store");
      await mkdir(store);
      const readings = [
        { ts: "2026-11-20T00:00:00.000Z", value: 100, resetsAt: "2026-11-20T10:00:00.000Z" },
        { ts: "2026-11-20T01:00:00.000Z", value: 100, resetsAt: "2026-11-20T10:00:00.000Z" },
        { ts: "2026-11-20T02:00:00.000Z", value: 25, resetsAt: "2026-11-20T15:00:00.000Z" },
      ].map((r) =>
        JSON.stringify({
          ts: r.ts,
          serviceId: "_openai.alt",
          metricId: "5h",
          value: r.value,
          unit: "pct",
          limit: 100,
          resetsAt: r.resetsAt,
          source: "api",
          observedBy: "test",
        }),
      );
      await writeFile(join(store, "usage-2026-11.jsonl"), readings.join("\n") + "\n");
      const predictions = [
        {
          schema: "c4-prediction-log/v1",
          id: "test-p1",
          kind: "reset_duration",
          subject: { pool: "_openai.alt", window: "5h" },
          issued_at: "2026-11-20T00:30:00.000Z",
          basis: { name: "reset_cadence" },
          methodology_version: "c4-meth:test",
          state: "predicted",
          prediction: { earliest: "2026-11-20T01:00:00.000Z", latest: "2026-11-20T02:00:00.000Z" },
        },
        {
          schema: "c4-prediction-log/v1",
          id: "test-p2",
          kind: "reset_duration",
          subject: { pool: "_openai.alt", window: "5h" },
          issued_at: "2026-11-20T00:45:00.000Z",
          basis: { name: "reset_cadence" },
          methodology_version: "c4-meth:test",
          state: "no_basis",
          prediction: null,
        },
        { schema: "c4-prediction-log/v1", id: "test-other", kind: "downtime_window" },
        { schema: "c4-prediction-log/v1", id: "test-malformed", kind: "reset_duration", state: "predicted" },
      ];
      const predictionsPath = join(dir, "quota-predictions.jsonl");
      await writeFile(predictionsPath, predictions.map((p) => JSON.stringify(p)).join("\n") + "\n");

      const ledgerOut = join(dir, "ledger.json");
      const reportOut = join(dir, "report.md");
      const run = await runScript([
        "--store-dir",
        store,
        "--predictions",
        predictionsPath,
        "--ledger-out",
        ledgerOut,
        "--report-out",
        reportOut,
      ]);
      expect(run.code).toBe(0);
      expect(run.stderr).toContain("skipped 1 malformed reset_duration record(s)");
      expect(run.stderr).toContain("1 scored reset-duration predictions");
      const ledger = JSON.parse(await readFile(ledgerOut, "utf8")) as {
        resetDuration: {
          baselines: {
            pool: string;
            window: string;
            predictionsScored: number;
            predictionsUnscored: number;
            coverage: number | null;
            meanWidthMs: number | null;
          }[];
          facts: { id: string; covered: boolean; widthMs: number; realizedAt: string }[];
        };
      };
      expect(ledger.resetDuration.facts.length).toBe(1);
      expect(ledger.resetDuration.facts[0]?.id).toBe("test-p1");
      expect(ledger.resetDuration.facts[0]?.covered).toBe(true);
      expect(ledger.resetDuration.facts[0]?.widthMs).toBe(3_600_000);
      expect(ledger.resetDuration.facts[0]?.realizedAt).toBe("2026-11-20T01:30:00.000Z");
      const baseline = ledger.resetDuration.baselines.find((b) => b.pool === "_openai.alt" && b.window === "5h");
      expect(baseline?.predictionsScored).toBe(1);
      expect(baseline?.predictionsUnscored).toBe(1);
      expect(baseline?.coverage).toBe(1);
      expect(baseline?.meanWidthMs).toBe(3_600_000);
      const report = await readFile(reportOut, "utf8");
      expect(report).toContain("Reset-duration range accuracy (C4.2)");
      expect(report).not.toContain("No reset-duration prediction/outcome pairs supplied");

      // Without --predictions the C4.2 section stays unmeasured.
      const bareLedgerOut = join(dir, "ledger-bare.json");
      const bare = await runScript(["--store-dir", store, "--ledger-out", bareLedgerOut]);
      expect(bare.code).toBe(0);
      const bareLedger = JSON.parse(await readFile(bareLedgerOut, "utf8")) as {
        resetDuration: { baselines: unknown[]; facts: unknown[] };
      };
      expect(bareLedger.resetDuration.facts.length).toBe(0);
      expect(bareLedger.resetDuration.baselines.length).toBe(0);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});
