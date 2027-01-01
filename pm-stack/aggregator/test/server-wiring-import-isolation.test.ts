// Regression suite for the Bun file-order flake in pm-stack/aggregator:
// server-wiring.ts previously evaluated loadConfig() eagerly at module
// import time, causing any test that statically imported server-wiring.ts
// or server-alert-routes.ts before another test mutated PM_AGG_DEV /
// PM_AGG_SOURCE to crash with "#1195 PM_AGG_SOURCE=null".
//
// Oracle: fresh isolated subprocesses with PM_AGG_SOURCE and PM_AGG_DEV
// stripped prove BOTH halves of the contract simultaneously:
//   1. Importing server-wiring / route / page / context modules and
//      invoking pure or dependency-injected exports succeeds without
//      triggering loadConfig().
//   2. #1195 remains strictly fail-closed: touching runtime wiring
//      (cfg / getServerWiring()) or booting src/server.ts without
//      PM_AGG_SOURCE or PM_AGG_DEV=1 still throws the #1195 refusal.
import { describe, expect, test } from "bun:test";
import { join } from "node:path";

const AGGREGATOR_DIR = join(import.meta.dir, "..");

function cleanEnv(extra: Record<string, string | undefined> = {}): Record<string, string | undefined> {
  const { PM_AGG_SOURCE: _source, PM_AGG_DEV: _dev, ...rest } = process.env;
  void _source;
  void _dev;
  return { ...rest, ...extra };
}

function runSubprocess(script: string, extraEnv: Record<string, string | undefined> = {}) {
  return Bun.spawnSync([process.execPath, "-e", script], {
    cwd: AGGREGATOR_DIR,
    env: cleanEnv(extraEnv),
    stdout: "pipe",
    stderr: "pipe",
  });
}

describe("server-wiring import isolation and #1195 fail-closed contract", () => {
  test("oracle: importing server-* modules with PM_AGG_SOURCE/PM_AGG_DEV unset does not execute loadConfig()", () => {
    const child = runSubprocess(`
      const wiring = await import("./src/server-wiring.ts");
      const alertRoutes = await import("./src/server-alert-routes.ts");
      const decisionRoutes = await import("./src/server-decision-routes.ts");
      const pages = await import("./src/server-pages.ts");
      const contexts = await import("./src/server-contexts.ts");
      const writeRoutes = await import("./src/server-write-routes.ts");
      console.log(JSON.stringify({
        coverageSnapshot: typeof wiring.coverageSnapshot,
        handleAlertPreferences: typeof alertRoutes.handleAlertPreferences,
        handleAlertIntakeRoutes: typeof alertRoutes.handleAlertIntakeRoutes,
        handleDecisionRoutes: typeof decisionRoutes.handleDecisionRoutes,
        needsDrewAnswerUrl: typeof pages.needsDrewAnswerUrl,
        registerContextFreshnessHandlers: typeof contexts.registerContextFreshnessHandlers,
        handleWriteRoutes: typeof writeRoutes.handleWriteRoutes,
      }));
    `);
    expect(child.exitCode).toBe(0);
    expect(JSON.parse(child.stdout.toString())).toEqual({
      coverageSnapshot: "function",
      handleAlertPreferences: "function",
      handleAlertIntakeRoutes: "function",
      handleDecisionRoutes: "function",
      needsDrewAnswerUrl: "function",
      registerContextFreshnessHandlers: "function",
      handleWriteRoutes: "function",
    });
  });

  test("oracle: DI/pure exports (coverageSnapshot, handleAlertPreferences, /api/push/status) run cleanly with unset PM_AGG_SOURCE", () => {
    const child = runSubprocess(`
      const { coverageSnapshot } = await import("./src/server-wiring.ts");
      const { handleAlertPreferences, handleAlertIntakeRoutes } = await import("./src/server-alert-routes.ts");

      let stored = null;
      const appended = [];
      const snap = await coverageSnapshot(null, [], true, {
        coverageStore: {
          async read() { return stored; },
          async write(next) { stored = next; },
        },
        itemHistoryStore: {
          async append(cutoff) { appended.push(cutoff); return true; },
        },
      });

      const redirect = await handleAlertPreferences("/alerts/preferences", () => ({
        board: "test", roadmap: "test", items: "test", comments: "test",
        quota: "test", usage: "test", attention: "test", orchestration: "test",
      }));

      const pushStatus = await handleAlertIntakeRoutes(
        new Request("https://pm.security.cab/api/push/status"),
        "/api/push/status",
        async () => ({ listSubscriptions: async () => [] }),
      );

      console.log(JSON.stringify({
        hasCurrent: Boolean(snap.current),
        appendedCount: appended.length,
        redirectStatus: redirect.status,
        redirectLocation: redirect.headers.get("location"),
        pushStatus: pushStatus?.status,
      }));
    `);
    expect(child.exitCode).toBe(0);
    expect(JSON.parse(child.stdout.toString())).toEqual({
      hasCurrent: true,
      appendedCount: 1,
      redirectStatus: 302,
      redirectLocation: "https://pm.security.cab/console/#more/notify",
      pushStatus: 200,
    });
  });

  test("oracle (#1195): touching cfg/getServerWiring() without PM_AGG_SOURCE or PM_AGG_DEV=1 throws and leaves cache clean", () => {
    const child = runSubprocess(`
      const { cfg, getServerWiring } = await import("./src/server-wiring.ts");
      let proxyErr = "";
      try {
        void cfg.source;
      } catch (err) {
        proxyErr = err instanceof Error ? err.message : String(err);
      }
      let getterErr = "";
      try {
        getServerWiring();
      } catch (err) {
        getterErr = err instanceof Error ? err.message : String(err);
      }
      process.env.PM_AGG_DEV = "1";
      const recovered = getServerWiring().cfg.source;
      console.log(JSON.stringify({ proxyErr, getterErr, recovered }));
    `);
    expect(child.exitCode).toBe(0);
    const out = JSON.parse(child.stdout.toString()) as {
      proxyErr: string;
      getterErr: string;
      recovered: string;
    };
    expect(out.proxyErr).toContain("Refusing to serve fixture data outside explicit dev mode");
    expect(out.proxyErr).toContain("PM_AGG_SOURCE=null");
    expect(out.getterErr).toContain("Refusing to serve fixture data outside explicit dev mode");
    expect(out.getterErr).toContain("PM_AGG_SOURCE=null");
    expect(out.recovered).toBe("fixtures");
  });

  test("oracle (#1195): booting src/server.ts without PM_AGG_SOURCE or PM_AGG_DEV=1 still refuses to start", () => {
    const port = 5200 + Math.floor(Math.random() * 800);
    const child = Bun.spawnSync([process.execPath, "run", "src/server.ts"], {
      cwd: AGGREGATOR_DIR,
      env: cleanEnv({ PM_AGG_PORT: String(port), PM_AGG_FRESHNESS_PORT: String(port + 1000) }),
      stdout: "pipe",
      stderr: "pipe",
    });
    expect(child.exitCode).not.toBe(0);
    expect(child.stderr.toString()).toContain("Refusing to serve fixture data outside explicit dev mode");
    expect(child.stderr.toString()).toContain("PM_AGG_SOURCE=null");
  });
});
