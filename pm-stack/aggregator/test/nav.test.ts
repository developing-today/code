// #1135: navigation coherence. The nav bar groups its links by section
// instead of one scrolling strip, and every HTML route the server
// serves is reachable from the manifest — the bar, the dropdown, the
// /pages list, or a parent page's sub-route.
import { describe, expect, test } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import {
  PAGE_GROUPS,
  PAGES,
  SUBROUTE_PARENTS,
  groupedPages,
  primaryGroupedPages,
  manifestRouteFor,
  pageByRoute,
} from "../src/pages.ts";
import { navLinks } from "../src/render.ts";
import { addConsoleShortcut } from "../src/console-gate.ts";

const SRC = join(import.meta.dir, "..", "src");
// The #13052 split moved the route families into the server-*.ts seam
// modules; reachability is a property of the whole server layer, so the
// scan covers every module the split produced.
const serverSource = [
  "server.ts",
  "server-alert-routes.ts",
  "server-contexts.ts",
  "server-decision-routes.ts",
  "server-pages.ts",
  "server-respond.ts",
  "server-wiring.ts",
  "server-write-routes.ts",
]
  .map((f) => readFileSync(join(SRC, f), "utf8"))
  .join("\n");
const renderSource =
  readFileSync(join(SRC, "ui.css"), "utf8") +
  "\n" +
  readdirSync(SRC)
    .filter((f) => f.startsWith("render") && f.endsWith(".ts"))
    .sort()
    .map((f) => readFileSync(join(SRC, f), "utf8"))
    .join("\n");

/** The CSS rule body for a selector in the stylesheet string. */
function cssRule(selector: string): string {
  const start = renderSource.indexOf(`\n${selector} {`);
  expect(start).toBeGreaterThan(-1);
  const end = renderSource.indexOf("}", start);
  return renderSource.slice(start, end);
}

/** Route literals the server compares a request path against. */
function serverPaths(): { exact: string[]; prefixes: string[] } {
  const exact = [...serverSource.matchAll(/path === "([^"]+)"/g)].map((m) => m[1]);
  const prefixes = [...serverSource.matchAll(/path\.startsWith\("([^"]+)"\)/g)].map((m) => m[1]);
  return { exact: [...new Set(exact)], prefixes: [...new Set(prefixes)] };
}

/** Routes that are not pages a person navigates to: JSON twins, POST
 * endpoints, datastar fragments, static assets, the /board alias, the
 * /freshness/stream SSE endpoint (machine-consumed, never navigated to),
 * and the /webhooks/* GitHub delivery endpoints (#9076, machine POST only). */
const NON_PAGE =
  /^\/api\/|^\/frag\/|^\/assets\/|^\/sw\.js$|^\/board$|^\/manifest\.webmanifest$|^\/quota\/refresh$|^\/freshness\/stream$|^\/webhooks\//;

describe("the manifest groups every page (#1135)", () => {
  test("every page names one of PAGE_GROUPS, and groups have no page-less id", () => {
    const ids = new Set(PAGE_GROUPS.map((g) => g.id));
    for (const page of PAGES) expect(ids.has(page.group)).toBe(true);
    for (const group of groupedPages()) expect(group.pages.length).toBeGreaterThan(0);
  });

  test("groupedPages covers each page exactly once", () => {
    const flat = groupedPages().flatMap((g) => g.pages.map((p) => p.id));
    expect(flat.slice().sort()).toEqual(PAGES.map((p) => p.id).sort());
    expect(new Set(flat).size).toBe(PAGES.length);
  });
});

describe("the nav bar renders the groups (#1135)", () => {
  const html = navLinks("/quota");

  test("every primary-tier page has a link in the bar, once each; dropdown-tier pages have none (#1497)", () => {
    for (const page of PAGES) {
      const hits = html.split(`href="${page.route}"`).length - 1;
      expect(hits).toBe(page.nav === "primary" ? 1 : 0);
    }
    expect(html).not.toContain('href="/pages"');
    expect(html.match(/<a href=/g)?.length).toBe(PAGES.filter((p) => p.nav === "primary").length);
  });

  test("each group with bar links renders its label, and the active page's section is marked", () => {
    // Every group WITH a primary-tier page renders in the bar (#1497:
    // System has none — its only page, All pages, is dropdown-only).
    const inBar = primaryGroupedPages();
    for (const { group } of inBar) expect(html).toContain(`>${group.title}</span>`);
    expect(html).toContain('data-current="true"');
    expect(html.match(/data-current="true"/g)?.length).toBe(1);
    expect(html).toContain('href="/quota" class="active" aria-current="page"');
    expect(html.match(/aria-current="page"/g)?.length).toBe(1);
  });

  test("a sub-route page marks its parent's link and section active", () => {
    const sub = navLinks("/program/abc");
    expect(sub).toContain('href="/program" class="active" aria-current="page"');
    expect(sub.match(/aria-current="page"/g)?.length).toBe(1);
    expect(sub.match(/data-current="true"/g)?.length).toBe(1);
    expect(pageByRoute(manifestRouteFor("/program/abc") ?? "")?.group).toBe("work");
  });
});

describe("console-gated navigation (#12416)", () => {
  test("adds the Console link only for the configured public Host", async () => {
    const response = (host: string) =>
      addConsoleShortcut(
        new Response('<nav class="navbar">Dashboard</nav>', { headers: { "content-type": "text/html" } }),
        new Request("http://aggregator/", { headers: { host } }),
        "pm.security.cab",
      );
    expect(await (await response("pm.security.cab")).text()).toContain('<a href="/console/">Console</a>');
    for (const host of ["100.64.0.1", "127.0.0.1:4870", "localhost"]) {
      expect(await (await response(host)).text()).not.toContain("/console/");
    }
  });
});

describe("the bar wraps instead of scrolling sideways (#1135, 390px)", () => {
  test("the nav rule wraps and has no horizontal scroll", () => {
    const rule = cssRule("nav");
    expect(rule).toContain("flex-wrap: wrap");
    expect(rule).not.toContain("overflow-x: auto");
    expect(rule).not.toContain("overflow-x:auto");
    expect(cssRule(".navgroup")).toContain("flex-wrap: wrap");
  });

  test("the phone breakpoint tightens the bar instead of widening it", () => {
    const mobile = renderSource.slice(renderSource.indexOf("@media (max-width: 720px)"));
    expect(mobile).toContain("nav a { padding:");
    // #1135: the nav must never become a sideways scroll container. The
    // body-level `overflow-x: clip` in this block is the deliberate 390px
    // mobile-audit fix (97e06242d) that stops the page scrolling sideways —
    // it is not a nav rule, so the check is scoped to the nav selectors.
    expect(mobile).not.toMatch(/(^|\n)\s*(nav|\.navgroup|\.navlabel)[^{]*\{[^}]*overflow-x/);
  });
});

describe("every server route is reachable from the manifest (#1135)", () => {
  const { exact, prefixes } = serverPaths();

  test("the server serves every manifest route and its JSON twin", () => {
    for (const page of PAGES) {
      expect(exact.some((p) => p === page.route) || prefixes.some((p) => page.route.startsWith(p))).toBe(true);
      if (page.api) expect(exact).toContain(page.api);
    }
  });

  test("no HTML route is orphaned", () => {
    const orphans = exact.filter((p) => !NON_PAGE.test(p) && manifestRouteFor(p) === null);
    expect(orphans).toEqual([]);
  });

  test("no HTML sub-route prefix is orphaned", () => {
    const subPrefixes = prefixes.filter((p) => !NON_PAGE.test(p));
    const known = SUBROUTE_PARENTS.map((s) => s.prefix);
    for (const prefix of subPrefixes) expect(known).toContain(prefix);
  });

  test("reachability follows the nav: parent pages exist and are linked", () => {
    const bar = navLinks("/");
    for (const { parent } of SUBROUTE_PARENTS) {
      expect(pageByRoute(parent)).toBeDefined();
      expect(bar).toContain(`href="${parent}"`);
    }
  });

  // #17449 (book gap D8): the decision-set detail page is routed by
  // regex in server-decision-routes.ts, so the literal scans above
  // never see it; name its registry membership directly.
  test("the decision-set detail page counts toward its index in the render registry", () => {
    expect(manifestRouteFor("/decisions/some-set-id")).toBe("/decisions");
    expect(manifestRouteFor("/decisions")).toBe("/decisions");
    const entry = SUBROUTE_PARENTS.find((s) => s.name === "decisions-detail");
    expect(entry?.prefix).toBe("/decisions/");
    expect(entry?.parent).toBe("/decisions");
  });
});
