/**
 * How the core makes one HTTP round trip to the daemon, per runtime.
 *
 * The daemon lives behind a unix socket, and no two runtimes dial one the
 * same way. Bun's `fetch` takes a `unix` option; Node's fetch silently
 * ignores it and would dial the placeholder host in the URL instead, which
 * is the one runtime assumption #1861 said to lift first. Node's answer is
 * `node:http` with `socketPath` -- built in, no undici dispatcher to ship.
 *
 * So the socket request sits behind this interface, and `daemon.ts` holds
 * no transport mechanics of its own:
 *
 *   - a URL target is plain `fetch` in every runtime;
 *   - a socket target under Bun is `fetch` with the `unix` option;
 *   - a socket target anywhere else is `node:http` with `socketPath`,
 *     its answer re-wrapped as a fetch `Response` so callers cannot tell
 *     the two apart.
 *
 * The Node side dials a fresh connection per request. The measurements at
 * the top of `daemon.ts` put a new socket connection at 0.27 ms against
 * 0.17 ms keep-alive -- a tenth of a millisecond is not worth a pooled
 * connection's failure modes (a pooled socket the daemon has since closed
 * is the classic one) on a path whose alternative is a 23 ms spawn.
 */

import { request as httpRequest } from "node:http";

/**
 * One HTTP round trip, in the shape `fetch` already has.
 *
 * A transport takes the whole URL -- placeholder host and all -- because
 * the Bun implementation passes it through untouched, and takes the
 * caller's `RequestInit` for the same reason. What a transport may not do
 * is change the meaning of either: same method, headers, body and abort
 * signal in, an equivalent `Response` out.
 */
export type Transport = (url: string, init: RequestInit) => Promise<Response>;

/**
 * Whether the host runtime is Bun. The global is the tell: Bun sets it,
 * Node and Deno do not. Read through `globalThis` so the check itself
 * needs no runtime-specific import and type-checks under either's types.
 */
export const isBunRuntime = (): boolean => typeof (globalThis as any).Bun !== "undefined";

/** A URL target: plain fetch, identical in every runtime. */
export const fetchTransport: Transport = (url, init) => fetch(url, init);

/** A socket target under Bun: fetch with Bun's `unix` option. */
export const bunSocketTransport =
  (socketPath: string): Transport =>
  (url, init) =>
    fetch(url, { ...init, unix: socketPath } as RequestInit);

/** A socket target under Node: `node:http` with `socketPath`. */
export const nodeSocketTransport =
  (socketPath: string): Transport =>
  (url, init) =>
    nodeSocketRequest(socketPath, url, init);

/** The socket transport for whichever runtime this code finds itself in. */
export const socketTransport = (socketPath: string): Transport =>
  isBunRuntime() ? bunSocketTransport(socketPath) : nodeSocketTransport(socketPath);

/**
 * One `node:http` request over a unix socket, answered as a `Response`.
 *
 * The translation is deliberately literal. Headers go through `Headers`
 * first so case and joining match what fetch would have sent; the body is
 * the caller's bytes untouched (every caller here sends a JSON string);
 * the abort signal is handed to `node:http`, which honours it the way
 * fetch does. The response is buffered whole -- daemon answers are small
 * JSON documents and texts, and `Response` wants a body it can re-read.
 */
const nodeSocketRequest = (socketPath: string, url: string, init: RequestInit): Promise<Response> =>
  new Promise<Response>((resolvePromise, rejectPromise) => {
    const target = new URL(url);
    const headers = new Headers(init.headers as HeadersInit | undefined);
    const headerRecord: Record<string, string> = {};
    headers.forEach((value, key) => {
      headerRecord[key] = value;
    });

    const body = init.body ?? undefined;
    let bodyBytes: string | Uint8Array | undefined;
    if (typeof body === "string" || body instanceof Uint8Array) {
      bodyBytes = body;
    } else if (body instanceof ArrayBuffer) {
      bodyBytes = new Uint8Array(body);
    } else if (body !== undefined) {
      rejectPromise(new TypeError(`mcpx transport: unsupported request body type ${typeof body}`));
      return;
    }
    if (bodyBytes !== undefined && !headers.has("content-length") && !headers.has("transfer-encoding")) {
      headerRecord["content-length"] = String(
        typeof bodyBytes === "string" ? Buffer.byteLength(bodyBytes) : bodyBytes.byteLength,
      );
    }

    const req = httpRequest(
      {
        socketPath,
        path: target.pathname + target.search,
        method: init.method ?? "GET",
        headers: headerRecord,
        signal: init.signal ?? undefined,
      },
      (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (chunk: Buffer) => chunks.push(chunk));
        res.on("end", () => {
          const responseHeaders = new Headers();
          for (const [key, value] of Object.entries(res.headers)) {
            if (value === undefined) continue;
            if (Array.isArray(value)) {
              for (const v of value) responseHeaders.append(key, v);
            } else {
              responseHeaders.set(key, value);
            }
          }
          const status = res.statusCode ?? 0;
          // A 204 or 304 carries no body by definition, and the Response
          // constructor refuses one outright -- hand it null, not an
          // empty buffer that means the same thing.
          const responseBody = status === 204 || status === 304 ? null : Buffer.concat(chunks);
          resolvePromise(
            new Response(responseBody, {
              status,
              statusText: res.statusMessage ?? "",
              headers: responseHeaders,
            }),
          );
        });
        res.on("error", rejectPromise);
      },
    );
    req.on("error", rejectPromise);
    // The `signal` option above is the documented path; wire the abort to
    // the request directly as well, because a runtime whose node:http
    // honours one and not the other still has to answer an abort the way
    // fetch would -- with the signal's own reason.
    if (init.signal) {
      const onAbort = () => req.destroy((init.signal as AbortSignal).reason ?? new Error("The operation was aborted"));
      if (init.signal.aborted) onAbort();
      else init.signal.addEventListener("abort", onAbort, { once: true });
    }
    if (bodyBytes !== undefined) req.write(bodyBytes);
    req.end();
  });
