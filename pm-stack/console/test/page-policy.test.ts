// The app page's content policy and the tailnet read fallback
// (public/tailnet-fallback.js) agree: the one other origin the page may
// connect to is the one the page is told to fall back to, and the
// address the fallback builds is one that policy lets the browser
// fetch. Oracles: the page's own meta tag (public/index.html), the
// fallback's own URL builder, and the CSP Level 3 rule that connect-src,
// when present, decides fetch() targets in place of default-src.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { tailnetReadUrl } from "../public/tailnet-fallback.js";
import { SECURITY, TAILNET_ORIGIN } from "../src/http.ts";

const page = readFileSync(new URL("../public/index.html", import.meta.url), "utf8");
const directives = new Map(
  SECURITY["Content-Security-Policy"].split(";").map((d) => {
    const [name, ...values] = d.trim().split(/\s+/);
    return [name, values] as const;
  }),
);
/** Whether the policy lets a page at `origin` fetch `url` (connect-src,
 * else default-src; only 'self' and exact origins are used here). */
const mayFetch = (url: string, origin: string) => {
  const sources = directives.get("connect-src") ?? directives.get("default-src") ?? [];
  const target = new URL(url).origin;
  return sources.some((s) => (s === "'self'" ? target === origin : s === target));
};

test("the page is told the same tailnet origin the policy allows", () => {
  const meta = /<meta\s+name="pm-tailnet-origin"\s+content="([^"]+)"/.exec(page)?.[1];
  expect(meta).toBe(TAILNET_ORIGIN);
  expect(directives.get("connect-src")).toEqual(["'self'", TAILNET_ORIGIN]);
});

test("the fallback's read is one the browser is allowed to make, and nothing else outside the site is", () => {
  const primary = "https://pm.security.cab";
  const fallback = tailnetReadUrl(`${primary}/console/api/queue?status=queued`, {
    primaryOrigin: primary,
    tailnetOrigin: TAILNET_ORIGIN,
  });
  expect(fallback).toBe(`${TAILNET_ORIGIN}/console/api/queue?status=queued`);
  expect(mayFetch(String(fallback), primary)).toBe(true);
  expect(mayFetch(`${primary}/console/api/me`, primary)).toBe(true);
  expect(mayFetch("https://example.com/x", primary)).toBe(false);
  expect(mayFetch("https://other.raptor-pumpkinseed.ts.net/console/api/me", primary)).toBe(false);
  // Everything else the page loads is still this site's own.
  expect(directives.get("default-src")).toEqual(["'self'"]);
  expect(directives.get("img-src")).toEqual(["'self'", "data:"]);
});
