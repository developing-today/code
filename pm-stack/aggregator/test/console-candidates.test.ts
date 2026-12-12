// #14084 S3: the console producer intake. Oracles: the intake takes only
// well-formed trouble rows behind the alerts-intake bearer; accepted rows
// stand by objectRef until replaced, cleared or aged out.
import { describe, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  CONSOLE_CANDIDATE_MAX_BATCH,
  CONSOLE_CANDIDATE_RETENTION_MS,
  ConsoleCandidateStore,
  consoleCandidatesFile,
  validateConsoleCandidateBatch,
} from "../src/console-candidates.ts";

const T0 = Date.parse("2026-12-02T18:00:00Z");
const candidate = (over: Record<string, unknown> = {}) => ({
  class: "trouble",
  objectRef: "console:trouble:unit:pm-aggregator.service",
  stateFingerprint: "failed",
  title: "A unit failed",
  body: "pm-aggregator.service",
  url: "/console/#more/services",
  observedAt: new Date(T0).toISOString(),
  breakthrough: true,
  ...over,
});

describe("validateConsoleCandidateBatch", () => {
  test("accepts a trouble batch and normalises its timestamp", () => {
    const parsed = validateConsoleCandidateBatch({
      candidates: [candidate({ observedAt: "2026-12-02T18:00:00+00:00" })],
      cleared: ["console:trouble:token:turso.x"],
    });
    expect(parsed).toEqual({
      ok: true,
      value: {
        candidates: [candidate()] as never,
        cleared: ["console:trouble:token:turso.x"],
      },
    });
  });

  test("refuses everything outside the trouble contract", () => {
    const bad: unknown[] = [
      null,
      [],
      {},
      { candidates: [] },
      { candidates: [candidate()], extra: 1 },
      { candidates: [candidate({ class: "needs-user" })] },
      { candidates: [candidate({ objectRef: "needs-drew:q-1" })] },
      { candidates: [candidate({ objectRef: "console:trouble:" })] },
      { candidates: [candidate(), candidate()] },
      { candidates: [candidate({ url: "https://evil.example/" })] },
      { candidates: [candidate({ url: "//evil.example/" })] },
      { candidates: [candidate({ observedAt: "yesterday" })] },
      { candidates: [candidate({ breakthrough: "yes" })] },
      { candidates: [candidate({ title: "" })] },
      { candidates: [candidate({ body: "x".repeat(1001) })] },
      { candidates: [candidate()], cleared: [candidate().objectRef] },
      { cleared: ["unit:x"] },
      {
        candidates: Array.from({ length: CONSOLE_CANDIDATE_MAX_BATCH + 1 }, (_, i) =>
          candidate({ objectRef: `console:trouble:unit:u${i}` }),
        ),
      },
    ];
    for (const body of bad) expect(validateConsoleCandidateBatch(body).ok).toBe(false);
  });
});

describe("ConsoleCandidateStore", () => {
  test("rows stand by objectRef until replaced, cleared or aged out", async () => {
    const dir = mkdtempSync(join(tmpdir(), "console-candidates-"));
    try {
      const file = consoleCandidatesFile(join(dir, "notifications.jsonl"));
      expect(file).toBe(join(dir, "console-candidates.json"));
      const store = new ConsoleCandidateStore(file);
      const failed = candidate() as never;
      const token = candidate({
        objectRef: "console:trouble:token:turso.x",
        stateFingerprint: "soon:2026-12-10",
      }) as never;
      expect(await store.apply({ candidates: [failed, token], cleared: [] }, T0)).toEqual({ active: 2 });
      // A new state for the same thing replaces the old one.
      const mending = candidate({ stateFingerprint: "working-again", breakthrough: false }) as never;
      await store.apply({ candidates: [mending], cleared: [] }, T0 + 1_000);
      expect((await store.current(T0 + 2_000)).map((c) => `${c.objectRef}|${c.stateFingerprint}`).sort()).toEqual([
        "console:trouble:token:turso.x|soon:2026-12-10",
        "console:trouble:unit:pm-aggregator.service|working-again",
      ]);
      await store.apply(
        { candidates: [], cleared: ["console:trouble:token:turso.x", "console:trouble:worker:none"] },
        T0 + 3_000,
      );
      expect((await store.current(T0 + 4_000)).map((c) => c.objectRef)).toEqual([
        "console:trouble:unit:pm-aggregator.service",
      ]);
      // A row the console never clears ages out.
      expect(await store.current(T0 + 1_000 + CONSOLE_CANDIDATE_RETENTION_MS)).toEqual([]);
      // A fresh store over the same file sees what was written.
      expect((await new ConsoleCandidateStore(file).current(T0 + 4_000)).length).toBe(1);
      expect(readFileSync(file, "utf8")).not.toContain("Bearer");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("an unreadable file is an empty set, not an error", async () => {
    const dir = mkdtempSync(join(tmpdir(), "console-candidates-"));
    try {
      const file = join(dir, "console-candidates.json");
      writeFileSync(file, "not json");
      expect(await new ConsoleCandidateStore(file).current(T0)).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

test("the intake route takes a batch only behind the alerts-intake bearer", async () => {
  const dir = mkdtempSync(join(tmpdir(), "console-intake-route-"));
  const saved = {
    dev: process.env.PM_AGG_DEV,
    bin: process.env.BWS_BIN,
    tokenFile: process.env.BWS_ACCESS_TOKEN_FILE,
    notifications: process.env.PM_AGG_NOTIFICATIONS_FILE,
  };
  try {
    const bws = join(dir, "bws");
    writeFileSync(
      bws,
      '#!/bin/sh\nif [ "$1" = secret ] && [ "$2" = list ]; then printf \'[{"id":"intake-id","key":"pm-aggregator.alerts-intake-token"}]\\n\'; exit 0; fi\nif [ "$1" = secret ] && [ "$2" = get ]; then printf \'{"value":"test-only-intake-token"}\\n\'; exit 0; fi\nexit 1\n',
    );
    chmodSync(bws, 0o700);
    writeFileSync(join(dir, "access-token"), "test-only-bws-access\n");
    process.env.BWS_BIN = bws;
    process.env.BWS_ACCESS_TOKEN_FILE = join(dir, "access-token");
    // Where the store lands if this file is the first to load the config.
    process.env.PM_AGG_NOTIFICATIONS_FILE ??= join(dir, "notifications.jsonl");
    // server-wiring refuses fixture mode outside dev mode when no source
    // is set; set the switch only for the import (see edge-answers.test.ts).
    if (process.env.PM_AGG_SOURCE !== "live" && process.env.PM_AGG_SOURCE !== "fixtures") process.env.PM_AGG_DEV = "1";
    const { handleAlertIntakeRoutes } = await import("../src/server-alert-routes.ts");
    const { cfg } = await import("../src/server-wiring.ts");
    const { forgetBwsSecret } = await import("../src/secrets.ts");
    forgetBwsSecret("pm-aggregator.alerts-intake-token");
    const path = "/api/notifications/console-candidates";
    const send = (body: unknown, auth?: string, method = "POST") =>
      handleAlertIntakeRoutes(
        new Request(`http://127.0.0.1${path}`, {
          method,
          headers: { "content-type": "application/json", ...(auth ? { authorization: auth } : {}) },
          ...(method === "POST" ? { body: JSON.stringify(body) } : {}),
        }),
        path,
      );
    const batch = { candidates: [candidate({ objectRef: `console:trouble:unit:route-${T0}` })] };
    expect((await send(batch))?.status).toBe(401);
    expect((await send(batch, "Bearer wrong"))?.status).toBe(401);
    expect((await send(batch, "Bearer test-only-intake-token", "GET"))?.status).toBe(405);
    expect(
      (await send({ candidates: [candidate({ class: "needs-user" })] }, "Bearer test-only-intake-token"))?.status,
    ).toBe(400);
    const ok = await send(batch, "Bearer test-only-intake-token");
    expect(ok?.status).toBe(200);
    expect(await ok?.json()).toMatchObject({ accepted: 1, cleared: 0 });
    const stood = await new ConsoleCandidateStore(consoleCandidatesFile(cfg.notificationsFile)).current();
    expect(stood.some((c) => c.objectRef === `console:trouble:unit:route-${T0}`)).toBe(true);
    // Leave the shared store as it was.
    expect(
      (await send({ cleared: [`console:trouble:unit:route-${T0}`] }, "Bearer test-only-intake-token"))?.status,
    ).toBe(200);
  } finally {
    for (const [key, env] of [
      ["PM_AGG_DEV", saved.dev],
      ["BWS_BIN", saved.bin],
      ["BWS_ACCESS_TOKEN_FILE", saved.tokenFile],
      ["PM_AGG_NOTIFICATIONS_FILE", saved.notifications],
    ] as const) {
      if (env === undefined) delete process.env[key];
      else process.env[key] = env;
    }
    rmSync(dir, { recursive: true, force: true });
  }
});
