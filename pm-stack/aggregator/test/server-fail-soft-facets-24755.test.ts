import { describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";

type Facet = "board" | "roadmap" | "items" | "attention" | "orchestration" | "quota" | "usage";

async function withFailingFacet<T>(facet: Facet, run: (baseUrl: string) => Promise<T>): Promise<T> {
  const port = 4700 + Math.floor(Math.random() * 1200);
  let proc: Subprocess<"ignore", "pipe", "inherit"> | null = null;
  try {
    proc = spawn({
      cmd: ["bun", "run", "src/server.ts"],
      cwd: import.meta.dir + "/..",
      env: {
        ...Bun.env,
        PM_AGG_PORT: String(port),
        PM_AGG_FRESHNESS_PORT: String(port + 1200),
        PM_AGG_SOURCE: "fixtures",
        PM_AGG_DEV: "1",
        PM_AGG_TEST_FAIL_SOURCE_FACET: facet,
      },
      stdout: "pipe",
      stderr: "inherit",
    });

    const baseUrl = `http://127.0.0.1:${port}`;
    const deadline = Date.now() + 12_000;
    let ready = false;
    while (Date.now() < deadline) {
      try {
        const response = await fetch(`${baseUrl}/api/health`);
        if (response.ok) {
          ready = true;
          break;
        }
      } catch {
        // The fixture-backed server is still starting.
      }
      await Bun.sleep(120);
    }
    expect(ready, `server with failing ${facet} facet should boot`).toBe(true);
    return await run(baseUrl);
  } finally {
    proc?.kill();
    if (proc) await proc.exited;
  }
}

describe("server contexts fail soft when an individual Source facet throws (#24755)", () => {
  test("board failure returns the empty board API response, not a 500", async () => {
    await withFailingFacet("board", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/api/board.json`);
      expect(response.status).toBe(200);
      expect(await response.json()).toMatchObject({ board: [], items: [] });
    });
  });

  test("roadmap failure returns the empty roadmap API response, not a 500", async () => {
    await withFailingFacet("roadmap", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/api/roadmap.json`);
      expect(response.status).toBe(200);
      expect(await response.json()).toMatchObject({ rows: [], items: [] });
    });
  });

  test("item resolution failure preserves the board response, not a 500", async () => {
    await withFailingFacet("items", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/api/board.json`);
      expect(response.status).toBe(200);
      const body = (await response.json()) as { board: unknown[]; items: unknown[] };
      expect(body.board.length).toBeGreaterThan(0);
      expect(body.items).toEqual([]);
    });
  });

  test("attention feed failure returns the degraded attention array, not a 500", async () => {
    await withFailingFacet("attention", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/api/attention.json`);
      expect(response.status).toBe(200);
      expect(Array.isArray(await response.json())).toBe(true);
    });
  });

  test("orchestration failure keeps the attention route available", async () => {
    await withFailingFacet("orchestration", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/api/attention.json`);
      expect(response.status).toBe(200);
      expect(Array.isArray(await response.json())).toBe(true);
    });
  });

  test("quota failure renders the quota page with its fallback", async () => {
    await withFailingFacet("quota", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/quota`);
      expect(response.status).toBe(200);
      expect(response.headers.get("content-type")).toContain("text/html");
      expect(await response.text()).toContain("Usage &amp; billing");
    });
  });

  test("usage failure renders the quota page with its fallback", async () => {
    await withFailingFacet("usage", async (baseUrl) => {
      const response = await fetch(`${baseUrl}/quota`);
      expect(response.status).toBe(200);
      expect(response.headers.get("content-type")).toContain("text/html");
      expect(await response.text()).toContain("Usage &amp; billing");
    });
  });
});
