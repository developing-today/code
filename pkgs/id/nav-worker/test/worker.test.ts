// The Worker surface: fail-closed auth, snapshot loading and
// refresh, and answers over the loaded snapshot. The R2 bucket is a
// fake; the fixture snapshot is the real wire-fixture envelope.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import worker, { SNAPSHOT_KEY, type Env } from "../src/index.ts";

const fixturesDir = join(dirname(fileURLToPath(import.meta.url)), "fixtures");
const snapshotText = readFileSync(
  join(fixturesDir, "wire-fixture", "snapshot.json"),
  "utf8",
);

class FakeBucket {
  private objects = new Map<string, { etag: string; text: string }>();
  put(key: string, etag: string, text: string): void {
    this.objects.set(key, { etag, text });
  }
  async get(key: string): Promise<{ etag: string; text: () => Promise<string> } | null> {
    const object = this.objects.get(key);
    if (object === undefined) return null;
    return { etag: object.etag, text: async () => object.text };
  }
}

function env(bucket: FakeBucket, token?: string): Env {
  return {
    VERSION: "0.1.0-test",
    ID_NAV_SERVICE_TOKEN: token,
    SNAPSHOTS: bucket as unknown as R2Bucket,
  };
}

function navRequest(token?: string, body?: unknown): Request {
  return new Request("https://id-nav.test/v1/nav", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      ...(token === undefined ? {} : { authorization: `Bearer ${token}` }),
    },
    body: JSON.stringify(body ?? { op: "neighbors", id: "note" }),
  });
}

describe("the id-nav worker", () => {
  it("serves version and health without auth", async () => {
    const bucket = new FakeBucket();
    const version = await worker.fetch(
      new Request("https://id-nav.test/version"),
      env(bucket),
    );
    expect(version.status).toBe(200);
    expect(await version.json()).toEqual({ service: "id-nav", version: "0.1.0-test" });
    const health = await worker.fetch(
      new Request("https://id-nav.test/healthz"),
      env(bucket),
    );
    expect(await health.json()).toEqual({ ok: true });
  });

  it("fails closed without a configured token, and on a wrong one", async () => {
    const bucket = new FakeBucket();
    bucket.put(SNAPSHOT_KEY, "v1", snapshotText);
    const unconfigured = await worker.fetch(navRequest("anything"), env(bucket));
    expect(unconfigured.status).toBe(401);
    const missing = await worker.fetch(navRequest(), env(bucket, "right"));
    expect(missing.status).toBe(401);
    const wrong = await worker.fetch(navRequest("wrong"), env(bucket, "right"));
    expect(wrong.status).toBe(401);
    expect(await wrong.json()).toEqual({ error: "unauthorized" });
  });

  it("answers 503 until a snapshot exists, and 503 on a broken one", async () => {
    const bucket = new FakeBucket();
    const empty = await worker.fetch(navRequest("tok"), env(bucket, "tok"));
    expect(empty.status).toBe(503);
    expect(await empty.json()).toEqual({ error: "snapshot_unavailable" });
    bucket.put(SNAPSHOT_KEY, "broken-1", "{not json");
    const broken = await worker.fetch(navRequest("tok"), env(bucket, "tok"));
    expect(broken.status).toBe(503);
    expect(await broken.json()).toEqual({ error: "snapshot_invalid" });
    bucket.put(
      SNAPSHOT_KEY,
      "broken-2",
      JSON.stringify({
        snapshot_version: 1,
        exported_at: 5,
        graph: { nodes: [{ id: "x", kind: "widget", created_at: 1 }] },
      }),
    );
    const unbuildable = await worker.fetch(navRequest("tok"), env(bucket, "tok"));
    expect(unbuildable.status).toBe(503);
    expect(await unbuildable.json()).toEqual({ error: "snapshot_invalid" });
  });

  it("answers over the snapshot and stamps the response with its export time", async () => {
    const bucket = new FakeBucket();
    bucket.put(SNAPSHOT_KEY, "good-1", snapshotText);
    const answer = await worker.fetch(navRequest("tok"), env(bucket, "tok"));
    expect(answer.status).toBe(200);
    expect(answer.headers.get("x-id-nav-snapshot")).toBe("1767225600");
    const body = (await answer.json()) as { result: string; items: { node: { id: string } }[] };
    expect(body.result).toBe("page");
    expect(body.items.map((item) => item.node.id)).toEqual([
      "post",
      "reply",
      "v2",
      "fork",
      "alice",
    ]);
  });

  it("a republished snapshot changes the answers and the stamp", async () => {
    const bucket = new FakeBucket();
    bucket.put(SNAPSHOT_KEY, "refresh-1", snapshotText);
    const before = await worker.fetch(navRequest("tok"), env(bucket, "tok"));
    expect(before.headers.get("x-id-nav-snapshot")).toBe("1767225600");

    const next = JSON.parse(snapshotText) as {
      exported_at: number;
      graph: { nodes: unknown[]; edges: unknown[] };
    };
    next.exported_at = 1767225900;
    next.graph.nodes.push({ id: "fresh", kind: "note", created_at: 9 });
    next.graph.edges.push({
      kind: "references",
      from: "fresh",
      to: "note",
      created_at: 18,
    });
    bucket.put(SNAPSHOT_KEY, "refresh-2", JSON.stringify(next));
    const after = await worker.fetch(
      navRequest("tok", { op: "backlinks", id: "note" }),
      env(bucket, "tok"),
    );
    expect(after.headers.get("x-id-nav-snapshot")).toBe("1767225900");
    const body = (await after.json()) as { items: { node: { id: string } }[] };
    expect(body.items.map((item) => item.node.id)).toEqual(["reply", "fresh"]);
  });

  it("refuses a malformed payload as a wire bad-request", async () => {
    const bucket = new FakeBucket();
    bucket.put(SNAPSHOT_KEY, "good-2", snapshotText);
    const answer = await worker.fetch(
      navRequest("tok", { op: "neighbors", id: "note", cursor: "abc" }),
      env(bucket, "tok"),
    );
    expect(answer.status).toBe(400);
    expect(await answer.json()).toEqual({
      result: "error",
      code: "bad-request",
      message: "invalid nav payload: unknown-keys",
    });
  });
});
