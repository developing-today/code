import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

let liveProc: Subprocess | undefined;
let missingProc: Subprocess | undefined;
let liveShell: { status: number; body: string };
let missingShell: { status: number; body: string };

const ORCHESTRATION = {
  version: 1,
  generatedAt: new Date().toISOString(),
  runId: "orch-today-cold-start-24789",
  provenance: { sources: ["cold-start test"], runId: "orch-today-cold-start-24789" },
  tiers: { needsDrew: [], needsOrchestrator: [] },
  dependencies: [],
  goals: [],
  actions: [],
};

function startServer(dir: string, port: number, feedFile: string): Subprocess {
  return spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: join(import.meta.dir, ".."),
    env: {
      ...Bun.env,
      PM_AGG_SOURCE: "live",
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_FEED_FILE: feedFile,
      PM_CORE_FEED_PAUSE_FILE: join(dir, "fleet-feed.pause"),
      PM_AGG_REGISTRY_FILE: join(dir, "registry.json"),
      PM_AGG_COMMENTS_FILE: join(dir, "comments.json"),
      PM_AGG_ACTIONS_FILE: join(dir, "actions.json"),
      PM_AGG_SNAPSHOTS_DIR: join(dir, "snapshots"),
      PM_AGG_OPENCHAMBER_STATE: join(dir, "no-state.json"),
      PM_AGG_QUOTA_VIEW: join(dir, "no-quota-view.md"),
      PM_AGG_QUOTA_REGISTRY: join(dir, "no-quota-registry.md"),
      PM_AGG_QUOTA_CURRENT_FILE: join(dir, "no-quota-current.json"),
      PM_PROJECTOR_URL: "off",
      KANEO_ADMIN_EMAIL: "",
      KANEO_ADMIN_PASSWORD: "",
      GRIST_API_KEY: "",
    },
    stdout: "pipe",
    stderr: "inherit",
  });
}

async function firstShell(port: number): Promise<{ status: number; body: string }> {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    try {
      // The first successful request is deliberately /today: probing
      // /health first would prime the orchestration diagnostic and hide
      // the cold-start regression.
      const response = await fetch(`http://127.0.0.1:${port}/today`);
      return { status: response.status, body: await response.text() };
    } catch {
      await Bun.sleep(150);
    }
  }
  throw new Error(`aggregator on ${port} did not accept the first /today request`);
}

beforeAll(async () => {
  const liveDir = await mkdtemp(join(tmpdir(), "pm-today-orchestration-24789-live-"));
  const livePort = 20_000 + Math.floor(Math.random() * 4_000);
  const generatedAt = new Date().toISOString();
  await writeFile(
    join(liveDir, "fleet-feed.json"),
    JSON.stringify({
      version: 1,
      generatedAt,
      quota: { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } },
      attention: [],
      orchestration: { ...ORCHESTRATION, generatedAt },
    }),
  );
  // The in-process collector otherwise races the cold first request
  // and can replace the seeded orchestration with a runner-local feed.
  await writeFile(join(liveDir, "fleet-feed.pause"), "keep the seeded feed stable\n");
  liveProc = startServer(liveDir, livePort, join(liveDir, "fleet-feed.json"));
  liveShell = await firstShell(livePort);

  const missingDir = await mkdtemp(join(tmpdir(), "pm-today-orchestration-24789-missing-"));
  const missingPort = livePort + 5_000;
  await writeFile(join(missingDir, "fleet-feed.pause"), "keep the missing feed absent\n");
  missingProc = startServer(missingDir, missingPort, join(missingDir, "unreadable-feed.json"));
  missingShell = await firstShell(missingPort);
}, 60_000);

afterAll(() => {
  liveProc?.kill();
  missingProc?.kill();
});

describe("first live /today shell orchestration diagnosis (#24789)", () => {
  test("renders the current orchestration section on the cold first request", () => {
    expect(liveShell.status).toBe(200);
    expect(liveShell.body).toMatch(
      /<a class="today-health-link ok" href="\/health" title="Orchestration freshness">orchestrator [^<]+<\/a>/,
    );
    expect(liveShell.body).not.toContain("orchestrator absent");
  });

  test("an unreadable feed remains fail-soft and reports unknown", () => {
    expect(missingShell.status).toBe(200);
    expect(missingShell.body).toMatch(
      /<a class="today-health-link unknown" href="\/health" title="Orchestration freshness">orchestrator unknown<\/a>/,
    );
    expect(missingShell.body).not.toContain("orchestrator absent");
  });
});
