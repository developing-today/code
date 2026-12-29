import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { OpenCodeClient, OpenCodeError } from "../src/opencode.ts";

// Pinning tests for #7085: the OpenCode client parses two JSON inputs —
// the server state/auth file and every 2xx response body. Both parses
// are boundary validations: wrong-shape or malformed input must surface
// as OpenCodeError, never a raw Type/SyntaxError, and a non-string
// password must never be coerced into the Basic credential.

let mode: "ok" | "nonjson" | "integration" = "ok";
let lastAuth = "";
let lastPath = "";
let server: ReturnType<typeof Bun.serve>;
let baseUrl = "";
let dir = "";

function authFile(name: string, content: string): string {
  const path = join(dir, name);
  writeFileSync(path, content);
  return path;
}

async function collectSessions(client: OpenCodeClient): Promise<unknown[]> {
  const sessions: unknown[] = [];
  for await (const session of client.listSessions()) sessions.push(session);
  return sessions;
}

beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "dispatch-opencode-test-"));
  server = Bun.serve({
    port: 0,
    fetch(req) {
      lastAuth = req.headers.get("authorization") ?? "";
      lastPath = new URL(req.url).pathname + new URL(req.url).search;
      if (mode === "nonjson") {
        return new Response("<html>not json</html>", { status: 200, headers: { "content-type": "text/html" } });
      }
      if (mode === "integration") {
        return Response.json({
          data: [
            {
              id: "opencode",
              connections: [
                { type: "credential", label: "popesdrew" },
                { type: "credential", label: "drewrypope" },
              ],
            },
          ],
        });
      }
      return Response.json({ data: { id: "sess-control" } });
    },
  });
  baseUrl = `http://127.0.0.1:${server.port}`;
});

afterAll(() => {
  server.stop(true);
  rmSync(dir, { recursive: true, force: true });
});

async function create(file: string) {
  const client = new OpenCodeClient(baseUrl, file);
  return client.createSession({ directory: "/tmp", title: "t", model: null });
}

describe("OpenCodeClient auth file boundary (#7085)", () => {
  test("control: a valid auth file resolves and sends the password verbatim", async () => {
    mode = "ok";
    const session = await create(authFile("valid.json", JSON.stringify({ password: "pw123" })));
    expect(session.id).toBe("sess-control");
    expect(Buffer.from(lastAuth.replace("Basic ", ""), "base64").toString()).toBe("opencode:pw123");
  });

  test("control: an object without a password yields the no-password OpenCodeError", async () => {
    await expect(create(authFile("empty.json", "{}"))).rejects.toThrow(OpenCodeError);
    await expect(create(authFile("empty.json", "{}"))).rejects.toThrow(/carries no password/);
  });

  test("a null auth file is an OpenCodeError, not a raw TypeError", async () => {
    const err = await create(authFile("null.json", "null")).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
    expect(String((err as Error).message)).toContain("does not hold a JSON object");
  });

  test("an array auth file is an OpenCodeError, not a raw error", async () => {
    const err = await create(authFile("array.json", "[]")).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
  });

  test("a malformed auth file is an OpenCodeError, not a raw SyntaxError", async () => {
    const err = await create(authFile("bad.json", "{not json")).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
    expect(String((err as Error).message)).toContain("not valid JSON");
  });

  test("a numeric password is rejected, never coerced into the credential", async () => {
    lastAuth = "";
    const err = await create(authFile("num.json", JSON.stringify({ password: 12345 }))).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
    expect(lastAuth).toBe("");
  });

  test("an object password is rejected, never sent as [object Object]", async () => {
    lastAuth = "";
    const err = await create(authFile("obj.json", JSON.stringify({ password: { x: 1 } }))).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
    expect(lastAuth).toBe("");
  });
});

describe("OpenCodeClient response body boundary (#7085)", () => {
  test("a non-JSON 200 body is an OpenCodeError, not a raw SyntaxError", async () => {
    mode = "nonjson";
    const err = await create(authFile("valid2.json", JSON.stringify({ password: "pw123" }))).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(OpenCodeError);
    expect(String((err as Error).message)).toContain("non-JSON response");
    mode = "ok";
  });
});

describe("OpenCodeClient response stream failures (#19567; oracle = attributed upstream-error contract)", () => {
  for (const failure of [
    new DOMException("response body timed out", "TimeoutError"),
    new DOMException("response body aborted", "AbortError"),
    new Error("response stream disconnected"),
  ]) {
    test(`sendPrompt attributes a body ${failure.name} to its method/path and preserves the failure message`, async () => {
      const originalFetch = globalThis.fetch;
      let requests = 0;
      globalThis.fetch = (async () => {
        requests++;
        // Headers have arrived successfully; only consuming the body fails.
        return new Response(
          new ReadableStream<Uint8Array>({
            pull(controller) {
              controller.error(failure);
            },
          }),
          { status: 200 },
        );
      }) as typeof fetch;
      try {
        const client = new OpenCodeClient(
          "http://opencode.test",
          authFile("stream.json", JSON.stringify({ password: "pw" })),
        );
        const err = await client.sendPrompt("ses/body", "hello").catch((e: unknown) => e);
        expect(err).toBeInstanceOf(OpenCodeError);
        expect((err as OpenCodeError).status).toBe(502);
        expect((err as OpenCodeError).httpStatus).toBeUndefined();
        expect((err as Error).message).toContain("opencode POST /api/session/ses%2Fbody/prompt");
        expect((err as Error).message).toContain(failure.message);
        expect(requests).toBe(1);
      } finally {
        globalThis.fetch = originalFetch;
      }
    });
  }
});

describe("OpenCodeClient.getSession (#5555)", () => {
  let stub: ReturnType<typeof Bun.serve>;
  let stubUrl = "";
  beforeAll(() => {
    stub = Bun.serve({
      port: 0,
      fetch(req) {
        const path = new URL(req.url).pathname;
        if (path === "/api/session/ses_ok") return Response.json({ data: { id: "ses_ok", title: "t" } });
        if (path === "/api/session/ses_boom") return new Response("boom", { status: 500 });
        if (path === "/api/session/ses_fake404")
          return new Response("(HTTP 404) mentioned by a failing upstream", { status: 500 });
        return new Response("nope", { status: 404 });
      },
    });
    stubUrl = `http://127.0.0.1:${stub.port}`;
  });
  afterAll(() => {
    stub.stop(true);
  });

  test("returns the session object on 200 (envelope unwrapped)", async () => {
    const client = new OpenCodeClient(stubUrl, authFile("gs.json", JSON.stringify({ password: "pw" })));
    const raw = (await client.getSession("ses_ok")) as { id: string };
    expect(raw.id).toBe("ses_ok");
  });

  test("returns null on 404 — the session does not exist", async () => {
    const client = new OpenCodeClient(stubUrl, authFile("gs.json", JSON.stringify({ password: "pw" })));
    expect(await client.getSession("ses_missing")).toBeNull();
  });

  test("a 500 stays an OpenCodeError — gone is not conflated with unknown", async () => {
    const client = new OpenCodeClient(stubUrl, authFile("gs.json", JSON.stringify({ password: "pw" })));
    await expect(client.getSession("ses_boom")).rejects.toBeInstanceOf(OpenCodeError);
  });

  test("a 500 whose body mentions (HTTP 404) is not read as a missing session", async () => {
    const client = new OpenCodeClient(stubUrl, authFile("gs.json", JSON.stringify({ password: "pw" })));
    await expect(client.getSession("ses_fake404")).rejects.toBeInstanceOf(OpenCodeError);
  });

  test("a connection failure is an OpenCodeError, not a raw fetch rejection", async () => {
    // Port 1 on loopback is closed; fetch rejects before any response.
    const client = new OpenCodeClient("http://127.0.0.1:1", authFile("gs.json", JSON.stringify({ password: "pw" })));
    await expect(client.getSession("ses_any")).rejects.toBeInstanceOf(OpenCodeError);
  });
});

describe("OpenCodeClient.listSessions completeness (#13149)", () => {
  let stub: ReturnType<typeof Bun.serve>;
  let stubUrl = "";
  let requestedLimits: number[] = [];
  let requestedCursors: (string | null)[] = [];
  let totalSessions = 0;
  let paginationFailure: "none" | "missing-next" | "repeat-next" | "http-error" = "none";
  beforeAll(() => {
    stub = Bun.serve({
      port: 0,
      fetch(req) {
        const query = new URL(req.url).searchParams;
        const limit = Number(query.get("limit"));
        const cursor = query.get("cursor");
        requestedLimits.push(limit);
        requestedCursors.push(cursor);
        // Mirror the real server: `limit` is capped at 200 and a larger
        // probe is rejected outright — the pre-#13149 ladder's first probe
        // (1000) therefore threw on every call.
        if (limit > 200) {
          return Response.json(
            {
              _tag: "InvalidRequestError",
              message: 'Expected a value less than or equal to 200 at ["limit"]',
              kind: "Query",
            },
            { status: 400 },
          );
        }
        const start = cursor === null ? 0 : Number(cursor.replace("cursor-", ""));
        if (paginationFailure === "http-error" && cursor !== null) {
          return new Response("session page failed", { status: 502 });
        }
        const count = Math.min(totalSessions - start, limit);
        const data = Array.from({ length: count }, (_, offset) => {
          const index = start + offset;
          return {
            id: `ses-${index}`,
            directory: index === 200 ? "/worktrees/occupied" : "/worktrees/other",
          };
        });
        // The server includes a next cursor on every non-empty page; a
        // short page is nevertheless the terminal page.
        let next = count > 0 ? `cursor-${start + count}` : undefined;
        if (paginationFailure === "missing-next" && cursor === null) next = undefined;
        if (paginationFailure === "repeat-next" && cursor !== null) next = cursor;
        return Response.json({ data, cursor: { next } });
      },
    });
    stubUrl = `http://127.0.0.1:${stub.port}`;
  });
  afterAll(() => {
    stub.stop(true);
  });

  test("follows cursor.next from a short page to confirm the list is complete", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "none";
    totalSessions = 60;
    const client = new OpenCodeClient(stubUrl, authFile("ls-complete.json", JSON.stringify({ password: "pw" })));
    const sessions = await collectSessions(client);
    expect(requestedLimits).toEqual([200, 200]);
    expect(requestedCursors).toEqual([null, "cursor-60"]);
    expect(sessions).toHaveLength(60);
  });

  test("finds a live session beyond the first 200-entry page", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "none";
    totalSessions = 250;
    const client = new OpenCodeClient(stubUrl, authFile("ls-full.json", JSON.stringify({ password: "pw" })));
    const sessions = (await collectSessions(client)) as Array<{ id: string; directory: string }>;
    expect(requestedLimits).toEqual([200, 200, 200]);
    expect(requestedCursors).toEqual([null, "cursor-200", "cursor-250"]);
    expect(sessions).toHaveLength(250);
    expect(sessions[200]).toEqual({ id: "ses-200", directory: "/worktrees/occupied" });
  });

  test("follows an explicit next cursor even when the current page is short", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "none";
    totalSessions = 150;
    const client = new OpenCodeClient(stubUrl, authFile("ls-short-page-next.json", JSON.stringify({ password: "pw" })));
    const sessions = await collectSessions(client);
    expect(requestedLimits).toEqual([200, 200]);
    expect(requestedCursors).toEqual([null, "cursor-150"]);
    expect(sessions).toHaveLength(150);
  });

  test("fails closed when a full page has no next cursor", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "missing-next";
    totalSessions = 250;
    const client = new OpenCodeClient(stubUrl, authFile("ls-missing-cursor.json", JSON.stringify({ password: "pw" })));
    await expect(collectSessions(client)).rejects.toThrow(/full page has no next cursor/);
    expect(requestedLimits).toEqual([200]);
  });

  test("fails closed when a cursor repeats", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "repeat-next";
    totalSessions = 450;
    const client = new OpenCodeClient(stubUrl, authFile("ls-repeated-cursor.json", JSON.stringify({ password: "pw" })));
    await expect(collectSessions(client)).rejects.toThrow(/cursor repeated/);
    expect(requestedCursors).toEqual([null, "cursor-200"]);
  });

  test("does not treat a page request failure as a complete session list", async () => {
    requestedLimits = [];
    requestedCursors = [];
    paginationFailure = "http-error";
    totalSessions = 250;
    const client = new OpenCodeClient(stubUrl, authFile("ls-page-error.json", JSON.stringify({ password: "pw" })));
    await expect(collectSessions(client)).rejects.toThrow(/HTTP 502/);
    expect(requestedCursors).toEqual([null, "cursor-200"]);
    paginationFailure = "none";
  });
});

describe("OpenCodeClient active integration account (#2732; oracle = active-first integration connection)", () => {
  test("reads the active-first credential label for the requested session directory", async () => {
    mode = "integration";
    const client = new OpenCodeClient(baseUrl, authFile("integration.json", JSON.stringify({ password: "pw" })));
    const label = await client.activeIntegrationCredentialLabel("opencode", "/home/user/git/code");
    expect(label).toBe("popesdrew");
    expect(lastPath).toBe("/api/integration?directory=%2Fhome%2Fuser%2Fgit%2Fcode");
    expect(Buffer.from(lastAuth.replace("Basic ", ""), "base64").toString()).toBe("opencode:pw");
  });
});
