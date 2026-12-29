import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { errorBoundaryResponse, isApiPath, notFoundResponse, styledPageResponse } from "../src/error-boundary.ts";
import type { Provenance } from "../src/model.ts";

const prov: Provenance = {
  board: "test",
  roadmap: "test",
  items: "test",
  comments: "test",
  quota: "test",
  usage: "test",
  attention: "test",
  orchestration: "test",
  dns: "test",
  registry: "test",
  aa: "test",
};

// #1211: consistent not-found semantics + the top-level error
// boundary. Unit tests pin the boundary responses (server.ts's
// contexts are fail-soft per facet by construction, mirroring the
// /program route's catches; a throwing handler lands in
// fetchHandler's catch, which answers with errorBoundaryResponse) —
// the boot tests below pin the HTTP behavior end to end.

describe("error-boundary responses (#1211)", () => {
  test("isApiPath separates API routes from page routes", () => {
    expect(isApiPath("/api/board.json")).toBe(true);
    expect(isApiPath("/board")).toBe(false);
    expect(isApiPath("/apiary")).toBe(false);
  });

  test("not found: page routes get styled HTML 404, APIs get JSON 404", async () => {
    const page = notFoundResponse("/no-such-page", prov);
    expect(page.status).toBe(404);
    expect(page.headers.get("content-type")).toContain("text/html");
    const pageHtml = await page.text();
    expect(pageHtml).toContain("Not found");
    // #23528: styled means the page layout/stylesheet, not a bare fragment.
    expect(pageHtml).toContain('<link rel="stylesheet" href="/assets/app.css">');
    const api = notFoundResponse("/api/no-such");
    expect(api.status).toBe(404);
    expect(api.headers.get("content-type")).toContain("application/json");
    expect(((await api.json()) as { error: string }).error).toBe("not found");
  });

  test("not found: a page path with HTML metacharacters is escaped, never reflected raw (#2267 class, #10865)", async () => {
    const raw = "/x<script>alert(1)</script>\"q'a&b";
    const page = notFoundResponse(raw);
    expect(page.status).toBe(404);
    const body = await page.text();
    expect(body).not.toContain("<script>alert(1)</script>");
    expect(body).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(body).toContain("&quot;q&#39;a&amp;b");
    const api = notFoundResponse("/api/x<script>");
    expect(((await api.json()) as { path: string }).path).toBe("/api/x<script>");
  });

  test("styledPageResponse: 503 unavailable page carries layout; no provenance falls back bare (#23535)", async () => {
    const page = styledPageResponse(
      "Report review unavailable",
      "<h1>Report review unavailable</h1><p>Could not read retained report records.</p>",
      503,
      prov,
      "/reports",
    );
    expect(page.status).toBe(503);
    const pageHtml = await page.text();
    expect(pageHtml).toContain("Report review unavailable");
    expect(pageHtml).toContain('<link rel="stylesheet" href="/assets/app.css">');
    const bare = styledPageResponse("X", "<h1>X</h1>", 503);
    expect(bare.status).toBe(503);
    expect(await bare.text()).toBe("<h1>X</h1>");
  });

  test("error boundary: page routes get a styled 500, APIs get a generic JSON 500", async () => {
    const page = errorBoundaryResponse("/board", new Error("boom"), prov);
    expect(page.status).toBe(500);
    expect(page.headers.get("content-type")).toContain("text/html");
    const pageHtml = await page.text();
    expect(pageHtml).toContain("Something went wrong");
    expect(pageHtml).toContain('<link rel="stylesheet" href="/assets/app.css">');
    const secretLikeMessage = "token=super-secret-value";
    const api = errorBoundaryResponse("/api/board.json", new Error(secretLikeMessage));
    expect(api.status).toBe(500);
    const apiBody = await api.text();
    expect(apiBody).not.toContain(secretLikeMessage);
    expect(JSON.parse(apiBody)).toEqual({ error: "internal server error" });
  });
});

let proc: Subprocess<"ignore", "pipe", "inherit"> | null = null;
let port = 0;

// #10467: starting the aggregator subprocess can take longer than bun's
// default 5 s hook budget on a loaded machine; give the hook room to
// reach its own readiness deadline and fail with that message instead.
beforeAll(async () => {
  port = 4300 + Math.floor(Math.random() * 800);
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: import.meta.dir + "/..",
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "fixtures",
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = Date.now() + 8000;
  let ready = false;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/api/health`);
      if (res.ok) {
        ready = true;
        break;
      }
    } catch {
      /* not up yet */
    }
    await Bun.sleep(120);
  }
  expect(ready).toBe(true);
}, 60_000);

afterAll(() => {
  proc?.kill();
});

describe("consistent not-found semantics over HTTP (#1211)", () => {
  test("/item and /quota/service misses are 404, not 200", async () => {
    const item = await fetch(`http://127.0.0.1:${port}/item/no-such-item`);
    expect(item.status).toBe(404);
    expect(await item.text()).toContain("Not found");
    const svc = await fetch(`http://127.0.0.1:${port}/quota/service/no-such-service`);
    expect(svc.status).toBe(404);
    expect(await svc.text()).toContain("Not found");
  });

  test("unknown /item subjects with HTML metacharacters are returned as inert text", async () => {
    const subject = `<img src=x onerror="alert(document.domain)">&`;
    const item = await fetch(`http://127.0.0.1:${port}/item/${encodeURIComponent(subject)}`);
    const body = await item.text();

    expect(item.status).toBe(404);
    expect(body).toContain(`<code>&lt;img src=x onerror=&quot;alert(document.domain)&quot;&gt;&amp;</code>`);
    expect(body).not.toContain("<img");
  });

  test("unknown page routes are styled HTML 404; unknown APIs are JSON 404", async () => {
    const page = await fetch(`http://127.0.0.1:${port}/no-such-page`);
    expect(page.status).toBe(404);
    expect(page.headers.get("content-type")).toContain("text/html");
    const pageHtml = await page.text();
    expect(pageHtml).toContain("Not found");
    // #23528: styled means the page layout/stylesheet, not a bare fragment.
    expect(pageHtml).toContain('<link rel="stylesheet" href="/assets/app.css">');
    const api = await fetch(`http://127.0.0.1:${port}/api/no-such-thing`);
    expect(api.status).toBe(404);
    expect(api.headers.get("content-type")).toContain("application/json");
    expect(((await api.json()) as { error: string }).error).toBe("not found");
  });

  test("/spaces, /timeline and /reports 200 pages render through the layout (#23550)", async () => {
    for (const [path, marker] of [
      ["/spaces", "Project spaces"],
      ["/timeline", "Reports timeline"],
      ["/reports", "Report conflict review"],
    ] as const) {
      const res = await fetch(`http://127.0.0.1:${port}${path}`);
      expect(res.status).toBe(200);
      const pageHtml = await res.text();
      expect(pageHtml).toContain(marker);
      expect(pageHtml).toContain('<link rel="stylesheet" href="/assets/app.css">');
      // Exactly one document: /reports must not nest its old standalone page.
      expect(pageHtml.match(/<!doctype html>/gi)).toHaveLength(1);
    }
  });

  test("known pages still render, and the degraded attention banner still renders", async () => {
    for (const path of ["/", "/board", "/roadmap", "/quota", "/program", "/health"]) {
      const res = await fetch(`http://127.0.0.1:${port}${path}`);
      expect(res.status).toBe(200);
    }
    // Fixtures carry no orchestration section: the attention page's
    // degraded form (tier-source-missing banner) is the fail-soft
    // render this issue's acceptance names.
    const full = await (await fetch(`http://127.0.0.1:${port}/attention?full=1`)).text();
    expect(full).toContain("Tier source missing");
  });
});
