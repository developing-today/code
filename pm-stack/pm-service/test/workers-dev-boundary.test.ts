import { describe, expect, test } from "bun:test";
import { handlePmServiceFetch } from "../src/worker.ts";
import type { D1DatabaseLike } from "../src/tenant-store/d1.ts";

function emptyD1(onPrepare: () => void): D1DatabaseLike {
  return {
    prepare() {
      onPrepare();
      const statement = {
        bind() {
          return statement;
        },
        async all<T>() {
          return { success: true, results: [] as T[] };
        },
      };
      return statement as unknown as ReturnType<D1DatabaseLike["prepare"]>;
    },
  };
}

describe("pm-service workers.dev access boundary (#1182)", () => {
  test("keeps the deployment health probe available on workers.dev", async () => {
    const response = await handlePmServiceFetch(
      new Request("https://pm-service.developing-today.workers.dev/health"),
      { VERSION: "0123456789abcdef0123456789abcdef01234567" },
    );

    expect(response.status).toBe(200);
    expect(await response.json()).toMatchObject({
      ok: true,
      service: "pm-service",
      version: "0123456789abcdef0123456789abcdef01234567",
    });
  });

  test("rejects tenant paths on workers.dev before the D1 adapter runs", async () => {
    let queries = 0;
    const database = emptyD1(() => {
      queries += 1;
    });
    for (const request of [
      new Request("https://pm-service.developing-today.workers.dev/api/projects.json"),
      new Request("https://pm-service.developing-today.workers.dev/"),
      new Request("https://pm-service.developing-today.workers.dev/health", { method: "POST" }),
    ]) {
      const response = await handlePmServiceFetch(request, { PM_TENANT_D1: database });
      expect(response.status).toBe(404);
    }
    expect(queries).toBe(0);
  });

  test("does not block the internal PM_SERVICE binding host", async () => {
    let queries = 0;
    const database = emptyD1(() => {
      queries += 1;
    });
    const response = await handlePmServiceFetch(new Request("https://pm.internal/api/projects.json"), {
      PM_TENANT_D1: database,
    });

    expect(response.status).toBe(200);
    expect(queries).toBeGreaterThan(0);
  });
});
