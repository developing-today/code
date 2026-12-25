import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

// #23795 (Codex P2 on PR #1318): on a fresh live-source process the
// /attention registry freshness chip read "fixtures" even when the
// live feed contained registry rows, because the attention path never
// called source.registry() and provenanceDetail() derives the chip
// from that facet's lazily populated provenance string — visiting
// /sessions first changed the chip without any source data changing.
// The /attention route now primes the registry facet before reading
// provenanceDetail(). This test boots a live-source server against a
// fresh feed carrying one registry row and asserts on the FIRST
// /attention response the process ever serves: no /sessions or
// /api/registry.json request touches this process beforehand.

let proc: Subprocess | undefined;
let baseUrl = "";
let firstAttentionHtml: string | undefined;

beforeAll(async () => {
  const dir = await mkdtemp(join(tmpdir(), "pm-attn-chip-"));
  const now = new Date().toISOString();
  const feed = {
    version: 1,
    generatedAt: now,
    quota: { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } },
    attention: [],
    orchestration: {
      version: 1,
      generatedAt: now,
      runId: "orch-attn-chip-test",
      provenance: { sources: ["attention registry chip test"], runId: "orch-attn-chip-test" },
      tiers: { needsDrew: [], needsOrchestrator: [] },
      dependencies: [],
      goals: [],
      actions: [],
    },
    registry: [
      {
        id: "ses-chip-1",
        source: "opencode-sandbox",
        label: "Chip probe session",
        agentId: "chip",
        agentLabel: "Chip probe",
        status: "active",
        taskRefs: [],
      },
    ],
  };
  const feedFile = join(dir, "fleet-feed.json");
  await writeFile(feedFile, JSON.stringify(feed));
  // Same collector pause as watchdog-priming.test.ts (#17579): in live
  // mode the in-process fleet-feed job would otherwise republish the
  // feed during the boot window and change what this process serves.
  await writeFile(join(dir, "fleet-feed.pause"), "attention-registry-chip fixture: collector paused\n");
  const port = 5100 + Math.floor(Math.random() * 800);
  baseUrl = `http://127.0.0.1:${port}`;
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: join(import.meta.dir, ".."),
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "live",
      PM_AGG_FEED_FILE: feedFile,
      PM_CORE_FEED_PAUSE_FILE: join(dir, "fleet-feed.pause"),
      PM_AGG_REGISTRY_FILE: join(dir, "registry.json"),
      PM_AGG_COMMENTS_FILE: join(dir, "comments.json"),
      PM_AGG_SNAPSHOTS_DIR: join(dir, "snapshots"),
      PM_AGG_OPENCHAMBER_STATE: join(dir, "no-state.json"),
      PM_AGG_QUOTA_VIEW: join(dir, "no-quota-view.md"),
      PM_AGG_QUOTA_REGISTRY: join(dir, "no-quota-registry.md"),
      PM_PROJECTOR_URL: "off",
      KANEO_ADMIN_EMAIL: "",
      KANEO_ADMIN_PASSWORD: "",
      GRIST_API_KEY: "",
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  // Poll until the server answers; the first successful body IS the
  // assertion target — nothing else touches this process beforehand,
  // and in particular no request ever exercises /sessions or
  // /api/registry.json, the reads that used to prime the facet.
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline && !firstAttentionHtml) {
    try {
      const res = await fetch(`${baseUrl}/attention`);
      if (res.ok) firstAttentionHtml = await res.text();
    } catch {
      /* not up yet */
    }
    if (!firstAttentionHtml) await Bun.sleep(150);
  }
  expect(firstAttentionHtml).toBeDefined();
}, 60_000);

afterAll(() => {
  proc?.kill();
});

describe("attention registry chip is truthful on a cold first request (#23795)", () => {
  // Use the shared lowercase facet label. A store-only fallback also
  // reports live, so prove that the fixture row survived validation.
  function expectLiveRegistry(html: string) {
    expect(html).toMatch(
      /<span class="fchip live" title="live \(1 session records · 1 from the latest feed[^"]*">registry · live · 1 session records/,
    );
    expect(html).not.toContain("registry · fixtures");
  }

  test("the first-ever /attention shell already renders the registry chip as live", () => {
    expectLiveRegistry(firstAttentionHtml ?? "");
  });

  test("the full /attention render keeps the registry chip live", async () => {
    const res = await fetch(`${baseUrl}/attention?full=1`);
    expect(res.ok).toBe(true);
    const html = await res.text();
    expectLiveRegistry(html);
  }, 120_000);
});
