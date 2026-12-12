// #1211: the aggregator's error-boundary responses. One place decides
// what a failed or unmatched request looks like, so page routes and
// API routes cannot drift apart again — the inconsistency this module
// exists to close: /item and /quota/service misses used to render
// "Not found" at HTTP 200, unknown page paths used to get the API's
// JSON 404, and a throwing handler used to reject the fetch outright
// (Bun.serve turns that into an unstyled connection-level failure
// with no render-health record).
//
// #23528: page responses render through layout() (stylesheet/nav)
// like every other page — the #23455/#23518 treatment for the
// program/service/item 404s. Callers pass provenance when they have
// it; without it (or if layout rendering itself fails) the bare
// fragment is the fallback, so the error boundary never throws.
// This module is deliberately free of server state so it is
// unit-testable without booting a server (the path-segment.ts
// precedent).

import { esc } from "./esc.ts";
import type { Provenance } from "./model.ts";
import { layout } from "./render-core.ts";

export function isApiPath(path: string): boolean {
  return path.startsWith("/api/");
}

/** Styled page response for error/unavailable pages (#23528, #23535):
 *  layout() when provenance is available, bare fragment otherwise or
 *  if layout rendering itself fails — never throws. */
export function styledPageResponse(
  title: string,
  fragment: string,
  status: number,
  provenance?: Provenance,
  active = "/",
): Response {
  let body = fragment;
  if (provenance) {
    try {
      body = layout(title, fragment, provenance, active);
    } catch {
      body = fragment;
    }
  }
  return new Response(body, {
    status,
    headers: { "content-type": "text/html; charset=utf-8" },
  });
}

/** The consistent not-found response: styled HTML 404 for page
 *  routes, JSON 404 for /api routes. */
export function notFoundResponse(path: string, provenance?: Provenance): Response {
  if (isApiPath(path)) {
    return new Response(JSON.stringify({ error: "not found", path }, null, 2), {
      status: 404,
      headers: { "content-type": "application/json; charset=utf-8" },
    });
  }
  return styledPageResponse(
    "Not found",
    `<h1>Not found</h1><p class="muted">no page at <code>${esc(path)}</code></p>`,
    404,
    provenance,
  );
}

/** The top-level error boundary's response for a handler throw:
 *  JSON 500 for /api routes, a styled 500 page for page routes. */
export function errorBoundaryResponse(path: string, err: unknown, provenance?: Provenance): Response {
  if (isApiPath(path)) {
    const message = err instanceof Error ? err.message : String(err);
    return new Response(JSON.stringify({ error: `internal error: ${message}` }, null, 2), {
      status: 500,
      headers: { "content-type": "application/json; charset=utf-8" },
    });
  }
  return styledPageResponse(
    "Something went wrong",
    `<h1>Something went wrong</h1><p class="muted">this page failed to render — the failure is recorded, and other pages are unaffected. <a href="/health">health</a></p>`,
    500,
    provenance,
  );
}
