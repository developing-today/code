import { SELF } from "cloudflare:test";
import { describe, expect, it } from "vitest";
import worker, { type Env } from "../src/index";
import { versionAnswer, workerVersion } from "../src/version";

// The /version route reads only env.VERSION, ahead of every gated
// route, so a minimal env exercises it through the fetch handler.
function envWith(version?: string, metadata?: unknown): Env {
  return { VERSION: version, CF_VERSION_METADATA: metadata } as unknown as Env;
}

describe("GET /version (#15793 criterion 1)", () => {
  // Oracle: #15793 criterion 1 (parent #13494) — every in-service Worker
  // answers unauthenticated GET /version with the commit it was deployed
  // from, in the `version`-field shape the edge probe reads (commitOf in
  // pm-stack/console/edge/src/worker-checks.ts); "unknown", never a
  // fabricated commit, when the deploy was unstamped.
  it("names the stamped deployed commit, unauthenticated", async () => {
    const res = await worker.fetch(new Request("https://worker.test/version"), envWith("abc123def456"));
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({
      ok: true,
      service: "atlas-search",
      version: "abc123def456",
      worker_version: null,
    });
  });

  it("answers unknown when unstamped or blank, and trims the stamp", async () => {
    const unstamped = await worker.fetch(new Request("https://worker.test/version"), envWith());
    expect(await unstamped.json()).toEqual({
      ok: true,
      service: "atlas-search",
      version: "unknown",
      worker_version: null,
    });
    expect(versionAnswer({ VERSION: "  abc123  " })).toEqual({
      ok: true,
      service: "atlas-search",
      version: "abc123",
      worker_version: null,
    });
    expect(versionAnswer({ VERSION: "   " }).version).toBe("unknown");
    expect(versionAnswer({}).version).toBe("unknown");
  });

  it("is a 405 for non-GET", async () => {
    const res = await worker.fetch(new Request("https://worker.test/version", { method: "POST" }), envWith("abc123"));
    expect(res.status).toBe(405);
  });

  it("the configured worker answers unknown until a stamped deploy", async () => {
    const live = await SELF.fetch("https://worker.test/version");
    expect(live.status).toBe(200);
    const body = (await live.json()) as { worker_version: unknown };
    expect(body).toMatchObject({ ok: true, service: "atlas-search", version: "unknown" });
    // wrangler.toml configures the version_metadata binding; whatever the
    // local runtime fills it with, the answer keeps the reported shape.
    if (body.worker_version !== null) {
      expect(body.worker_version).toEqual({ id: expect.any(String), tag: expect.anything() });
    }
  });
});

describe("GET /version reports the Cloudflare version (#18610, design #9099 §6.1)", () => {
  // Oracle: #18610 criterion 1 — /version reports the Cloudflare version
  // id (and tag) from the version_metadata binding beside the stamped
  // commit when the binding is present, and still answers without it.
  it("reports the id and tag beside the commit", async () => {
    const res = await worker.fetch(
      new Request("https://worker.test/version"),
      envWith("abc123def456", {
        id: "8f1c2d3e-0000-4000-8000-000000000001",
        tag: "git-abc123def456",
        timestamp: "2026-12-02T23:40:00Z",
      }),
    );
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({
      ok: true,
      service: "atlas-search",
      version: "abc123def456",
      worker_version: { id: "8f1c2d3e-0000-4000-8000-000000000001", tag: "git-abc123def456" },
    });
  });

  it("reports a null tag when the upload had none", () => {
    expect(workerVersion({ id: "v-1" })).toEqual({ id: "v-1", tag: null });
    expect(workerVersion({ id: "v-1", tag: "   " })).toEqual({ id: "v-1", tag: null });
    expect(workerVersion({ id: " v-1 ", tag: " t " })).toEqual({ id: "v-1", tag: "t" });
  });

  it("still answers without the binding, or with one that carries no id", async () => {
    for (const metadata of [undefined, null, {}, { id: "" }, { id: 7 }, "not-an-object"]) {
      const res = await worker.fetch(new Request("https://worker.test/version"), envWith("abc123", metadata));
      expect(res.status).toBe(200);
      expect(await res.json()).toEqual({ ok: true, service: "atlas-search", version: "abc123", worker_version: null });
    }
  });
});
