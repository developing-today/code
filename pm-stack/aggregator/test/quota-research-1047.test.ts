import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// Oracle: #1047's research-link acceptance and a fixed-key read-only invariant.
// The real HTTP server must link and serve exactly these synthetic documents,
// never interpret source Markdown as HTML, accept a path, or mutate a record.
const tmp = mkdtempSync(join(tmpdir(), "quota-research-1047-"));
const records = {
  baseline: { file: join(tmp, "baseline.md"), text: "# Synthetic baseline\n<script>not executable</script>\n" },
  tracker: { file: join(tmp, "tracker.md"), text: "# Synthetic master tracker\nTest plan only.\n" },
  "free-services": {
    file: join(tmp, "free-services.md"),
    text: "# Synthetic candidate evaluations\nNo vendor data.\n",
  },
};
const sentinel = join(tmp, "unrelated.md");
let proc: Subprocess | null = null;
let port: number;

function freePort(): number {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response() });
  const port = server.port!;
  server.stop(true);
  return port;
}

beforeAll(async () => {
  for (const record of Object.values(records)) writeFileSync(record.file, record.text);
  writeFileSync(sentinel, "unrelated-file-sentinel");
  port = freePort();
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: join(import.meta.dir, ".."),
    env: {
      ...Bun.env,
      PM_AGG_DEV: "1",
      PM_AGG_SOURCE: "fixtures",
      PM_AGG_STORE_BACKEND: "file",
      PM_AGG_HOSTS: "127.0.0.1",
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(freePort()),
      PM_AGG_QUOTA_BASELINE: records.baseline.file,
      PM_AGG_QUOTA_MASTER_TRACKER: records.tracker.file,
      PM_AGG_FREE_SERVICES_TRACKER: records["free-services"].file,
    },
    stdout: "ignore",
    stderr: "inherit",
  });
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    try {
      if ((await fetch(`http://127.0.0.1:${port}/api/health`)).ok) return;
    } catch {
      /* child is starting */
    }
    await Bun.sleep(100);
  }
  throw new Error("fixture server did not become ready");
}, 30_000);

afterAll(async () => {
  proc?.kill();
  if (proc) await proc.exited;
  rmSync(tmp, { recursive: true, force: true });
});

const url = (key: string) => `http://127.0.0.1:${port}/quota/research/${key}`;

describe("quota research links (#1047)", () => {
  test("the hub links all three research records instead of workspace-only prose", async () => {
    const res = await fetch(`http://127.0.0.1:${port}/quota`);
    expect(res.status).toBe(200);
    const html = await res.text();
    for (const key of Object.keys(records)) expect(html).toContain(`href="/quota/research/${key}"`);
  });

  test("allowlisted records return exact synthetic content as non-executable text", async () => {
    for (const [key, record] of Object.entries(records)) {
      const res = await fetch(url(key));
      expect(res.status).toBe(200);
      expect(res.headers.get("content-type")).toBe("text/plain; charset=utf-8");
      expect(res.headers.get("x-content-type-options")).toBe("nosniff");
      expect(res.headers.get("cache-control")).toBe("no-store");
      expect(await res.text()).toBe(record.text);
    }
  });

  test("unknown keys and path-like keys never read an unrelated file", async () => {
    for (const key of ["unknown", "constructor", "__proto__", encodeURIComponent(sentinel), "..%2Funrelated.md"]) {
      const res = await fetch(url(key));
      expect(res.status).toBe(404);
      expect(await res.text()).not.toContain("unrelated-file-sentinel");
    }
    // Query-string paths cannot replace the configured allowlisted document.
    const res = await fetch(`${url("tracker")}?path=${encodeURIComponent(sentinel)}`);
    expect(await res.text()).toBe(records.tracker.text);
  });

  test("non-read methods cannot return or overwrite a research record", async () => {
    for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
      const res = await fetch(url("tracker"), { method, body: "replacement" });
      expect(res.status).toBe(405);
      expect(res.headers.get("allow")).toBe("GET, HEAD");
      expect(await res.text()).not.toContain(records.tracker.text);
      expect(readFileSync(records.tracker.file, "utf8")).toBe(records.tracker.text);
    }
    const head = await fetch(url("tracker"), { method: "HEAD" });
    expect(head.status).toBe(200);
    expect(await head.text()).toBe("");
  });

  test("a missing record is explicitly unavailable without disclosing its host path", async () => {
    unlinkSync(records.baseline.file);
    try {
      const res = await fetch(url("baseline"));
      expect(res.status).toBe(503);
      const text = await res.text();
      expect(text).toContain("research record unavailable");
      expect(text).not.toContain(tmp);
    } finally {
      writeFileSync(records.baseline.file, records.baseline.text);
    }
  });
});
