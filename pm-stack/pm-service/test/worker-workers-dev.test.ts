import { describe, expect, test } from "bun:test";
import { handlePmServiceFetch } from "../src/worker.ts";
import type { D1DatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";

/**
 * Oracle: #19525's acceptance criteria. The pm-service workers.dev
 * host serves GET /health only (the deploy workflow's version gate);
 * every other workers.dev method/path is a 404, and the oracle for
 * "does not reach the tenant store" is this counting D1 fake: its
 * prepare() count must stay 0 across every gated request, even with
 * a D1 configured and no browser auth present. The same API path on
 * a non-workers.dev host (the service-binding / pm.security.cab
 * route) must still consult the store — the gate is host-scoped,
 * not a global API shutdown.
 */
class CountingD1 implements D1DatabaseLike {
  prepares = 0;
  prepare(_sql: string): D1PreparedStatementLike {
    this.prepares += 1;
    const statement: D1PreparedStatementLike = {
      bind: () => statement,
      all: async <T>() => ({ success: true, results: [] as T[] }),
    };
    return statement;
  }
}

const WORKERS_DEV = "https://pm-service.developing-today.workers.dev";

describe("pm-service workers.dev health-only gate (#19525)", () => {
  test("GET /health on workers.dev still returns the deployment health record", async () => {
    const d1 = new CountingD1();
    const response = await handlePmServiceFetch(new Request(`${WORKERS_DEV}/health`), {
      VERSION: "test-commit-sha",
      PM_TENANT_D1: d1,
    });
    expect(response.status).toBe(200);
    const body = (await response.json()) as { ok: boolean; service: string; version: string };
    expect(body.ok).toBe(true);
    expect(body.service).toBe("pm-service");
    expect(body.version).toBe("test-commit-sha");
    expect(d1.prepares).toBe(0);
  });

  test("GET on a workers.dev API path is 404 and never reaches the tenant store", async () => {
    const d1 = new CountingD1();
    const response = await handlePmServiceFetch(new Request(`${WORKERS_DEV}/api/projects`), {
      PM_TENANT_D1: d1,
    });
    expect(response.status).toBe(404);
    expect(d1.prepares).toBe(0);
  });

  test("POST /health on workers.dev is 404 — health is GET-only", async () => {
    const d1 = new CountingD1();
    const response = await handlePmServiceFetch(
      new Request(`${WORKERS_DEV}/health`, { method: "POST" }),
      { PM_TENANT_D1: d1 },
    );
    expect(response.status).toBe(404);
    expect(d1.prepares).toBe(0);
  });

  test("workers.dev /login is 404 before any browser-auth handling", async () => {
    const d1 = new CountingD1();
    const response = await handlePmServiceFetch(new Request(`${WORKERS_DEV}/login`), {
      PM_TENANT_D1: d1,
    });
    expect(response.status).toBe(404);
    expect(d1.prepares).toBe(0);
  });

  test("the same API path on a non-workers.dev host still reaches the tenant store", async () => {
    const d1 = new CountingD1();
    const response = await handlePmServiceFetch(new Request("https://pm.security.cab/api/projects"), {
      PM_TENANT_D1: d1,
    });
    expect(response.status).not.toBe(404);
    expect(d1.prepares).toBeGreaterThan(0);
  });
});
