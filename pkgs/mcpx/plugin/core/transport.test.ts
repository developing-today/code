/**
 * The two socket transports, against real sockets.
 *
 * Each transport is exercised against both kinds of server -- one served
 * by `Bun.serve({unix})`, one by `node:http` -- because the claim the
 * interface makes is about the wire, not about which runtime served the
 * other end: a Node-hosted harness will dial a daemon that is neither.
 * The client under test is the real `DaemonClient` with the transport
 * handed in, so what is proven is the whole path a harness would take.
 *
 *   bun test plugin/core/transport.test.ts
 */

import { afterEach, describe, expect, test } from "bun:test";
import { createServer, type Server } from "node:http";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { DaemonClient } from "./daemon.ts";
import {
  bunSocketTransport,
  isBunRuntime,
  nodeSocketTransport,
  socketTransport,
  type Transport,
} from "./transport.ts";
import { OPERATION_FINGERPRINT } from "./ops.gen.ts";

const scratch: string[] = [];
const tempRoot = (): string => {
  const dir = mkdtempSync(join(tmpdir(), "mcpxt-"));
  scratch.push(dir);
  return dir;
};

type Seen = { method: string; path: string; authorization?: string; body: string };

/** The daemon's answers, in whichever server is hosting them. */
const answer = (seen: Seen[], method: string, path: string, body: string): { status: number; text: string } => {
  if (path === "/v1/health") {
    return {
      status: 200,
      text: JSON.stringify({ status: "ok", version: "test", pid: 1, operationFingerprint: OPERATION_FINGERPRINT }),
    };
  }
  if (path === "/v1/namespaces") {
    return { status: 200, text: "[]" };
  }
  if (path === "/v1/echo") {
    return { status: 200, text: JSON.stringify({ method, body: JSON.parse(body || "{}") }) };
  }
  return { status: 404, text: "not found" };
};

const stopAll: Array<() => void | Promise<void>> = [];

const serveBun = (socket: string): Seen[] => {
  const seen: Seen[] = [];
  const server = Bun.serve({
    unix: socket,
    async fetch(req) {
      const url = new URL(req.url);
      const body = await req.text();
      seen.push({
        method: req.method,
        path: url.pathname,
        authorization: req.headers.get("authorization") ?? undefined,
        body,
      });
      const { status, text } = answer(seen, req.method, url.pathname, body);
      return new Response(text, { status, headers: { "content-type": "application/json" } });
    },
  });
  stopAll.push(() => server.stop(true));
  return seen;
};

const serveNode = (socket: string): Seen[] => {
  const seen: Seen[] = [];
  const server: Server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (chunk: Buffer) => chunks.push(chunk));
    req.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      const path = (req.url ?? "").split("?")[0];
      seen.push({
        method: req.method ?? "",
        path,
        authorization: req.headers.authorization,
        body,
      });
      const { status, text } = answer(seen, req.method ?? "", path, body);
      res.writeHead(status, { "content-type": "application/json" });
      res.end(text);
    });
  });
  server.listen(socket);
  stopAll.push(
    () =>
      new Promise<void>((done) => {
        server.closeAllConnections?.();
        server.close(() => done());
      }),
  );
  return seen;
};

afterEach(async () => {
  while (stopAll.length) await stopAll.pop()!();
  while (scratch.length) rmSync(scratch.pop()!, { recursive: true, force: true });
  delete process.env.MCPX_TRANSPORT_BEARER_TOKEN;
});

const transports: Array<[string, (socket: string) => Transport]> = [
  ["bun fetch({unix})", bunSocketTransport],
  ["node node:http socketPath", nodeSocketTransport],
];

const servers: Array<[string, (socket: string) => Seen[]]> = [
  ["a Bun.serve daemon", serveBun],
  ["a node:http daemon", serveNode],
];

describe("socket transports", () => {
  for (const [serverName, serve] of servers) {
    for (const [transportName, makeTransport] of transports) {
      test(`${transportName} speaks /v1 to ${serverName}`, async () => {
        const socket = join(tempRoot(), "d.sock");
        const seen = serve(socket);
        const client = new DaemonClient({ kind: "socket", path: socket }, makeTransport(socket));

        // GET with a parsed JSON answer, through the operation gate.
        await expect(client.ops.namespaces()).resolves.toEqual([]);
        expect(seen.map((s) => s.path)).toEqual(["/v1/health", "/v1/namespaces"]);

        // POST: the JSON body crosses the wire byte-for-byte.
        const echoed = await client.post<{ method: string; body: unknown }>("/v1/echo", { hello: "world" });
        expect(echoed).toEqual({ method: "POST", body: { hello: "world" } });
        expect(seen.at(-1)?.body).toBe(JSON.stringify({ hello: "world" }));
      });

      test(`${transportName} carries the daemon Bearer token to ${serverName}`, async () => {
        const socket = join(tempRoot(), "d.sock");
        const seen = serve(socket);
        const client = new DaemonClient({ kind: "socket", path: socket }, makeTransport(socket));

        process.env.MCPX_TRANSPORT_BEARER_TOKEN = "test-token";
        await client.health();

        expect(seen.length).toBeGreaterThan(0);
        expect(seen.every((s) => s.authorization === "Bearer test-token")).toBe(true);
      });
    }
  }

  test("the node transport rejects against a socket with nothing behind it", async () => {
    const socket = join(tempRoot(), "absent.sock");
    const client = new DaemonClient({ kind: "socket", path: socket }, nodeSocketTransport(socket));

    await expect(client.health()).resolves.toBeUndefined();
    await expect(client.raw("/v1/health")).rejects.toThrow();
  });

  test("the node transport honours the caller's abort signal", async () => {
    const socket = join(tempRoot(), "slow.sock");
    const server = Bun.serve({
      unix: socket,
      async fetch() {
        await new Promise((r) => setTimeout(r, 5_000));
        return Response.json({ status: "ok" });
      },
    });
    stopAll.push(() => server.stop(true));
    const client = new DaemonClient({ kind: "socket", path: socket }, nodeSocketTransport(socket));

    const started = Date.now();
    await expect(client.raw("/v1/health", { signal: AbortSignal.timeout(100) })).rejects.toThrow();
    expect(Date.now() - started).toBeLessThan(2_000);
  });
});

describe("runtime selection", () => {
  test("this suite runs under Bun, and selection says so", () => {
    // The suite's host is Bun by construction (bun test). Under Node the
    // same assertion would read false and selection would hand back the
    // node:http transport; what is pinned here is that selection follows
    // the global, not a build-time constant.
    expect(isBunRuntime()).toBe(true);
  });

  test("the selected transport speaks /v1 to a real socket", async () => {
    const socket = join(tempRoot(), "d.sock");
    serveNode(socket);
    const client = new DaemonClient({ kind: "socket", path: socket }, socketTransport(socket));

    await expect(client.ops.namespaces()).resolves.toEqual([]);
  });
});
