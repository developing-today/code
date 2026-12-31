// The 38 target PM surfaces from §3 of
// doc/2026-11-24T06-06-29Z_design_pm-cloudflare-migration. This is the
// front door's target manifest: pages and route selection read the same
// rows, so the directory cannot describe a stale deployed app build.
import { manifestRouteFor } from "../../../aggregator/src/pages.ts";

export interface TargetRoute {
  /** Stable route-table id, also exposed to the directory page. */
  id: string;
  /** Name shown in the directory. */
  surface: string;
  /** URL pattern, or null when the design row names a service surface. */
  path: string | null;
  /** Tier-1 component that owns the target surface. */
  home: string;
  /** Migration wave or decision that places this surface. */
  wave: string | null;
  /** Destination for an explicit front-door redirect. */
  redirectTo?: string;
}

export const TARGET_ROUTE_MANIFEST: readonly TargetRoute[] = [
  { id: "overview", surface: "Overview", path: "/", home: "pm-service", wave: "M5" },
  { id: "today", surface: "Today", path: "/today", home: "pm-service", wave: "M5" },
  { id: "digest", surface: "Digest", path: "/digest", home: "pm-service", wave: "M5" },
  { id: "attention", surface: "Needs you", path: "/attention", home: "pm-service", wave: "M6" },
  { id: "decisions", surface: "Decision index", path: "/decisions", home: "decision-events", wave: "M4" },
  { id: "decision-set", surface: "Decision-set page", path: "/decisions/<set>", home: "decision-events", wave: "M4" },
  { id: "reports", surface: "Reports", path: "/reports", home: "pm-service", wave: "M5" },
  { id: "board", surface: "Board", path: "/board", home: "pm-service", wave: "M5" },
  { id: "roadmap", surface: "Roadmap", path: "/roadmap", home: "pm-service", wave: "M5" },
  { id: "conflicts", surface: "Conflicts", path: "/conflicts", home: "pm-service", wave: "M7" },
  { id: "quota", surface: "Quota", path: "/quota", home: "pm-service", wave: "M5" },
  { id: "quota-service", surface: "Quota service detail", path: "/quota/service/<id>", home: "pm-service", wave: "M5" },
  { id: "dns", surface: "DNS", path: "/dns", home: "pm-service", wave: "M4" },
  { id: "aa", surface: "Cost Explorer", path: "/aa", home: "Sibling Worker or pm-service", wave: "M5" },
  { id: "sessions", surface: "Sessions", path: "/sessions", home: "pm-service", wave: "M7" },
  { id: "search", surface: "Search", path: "/search", home: "pm-service", wave: "M7" },
  { id: "events", surface: "Events", path: "/events", home: "pm-service", wave: "M5" },
  { id: "comments", surface: "Comments", path: "/comments", home: "pm-service", wave: "M4" },
  { id: "program", surface: "Program", path: "/program", home: "pm-service", wave: "M5" },
  { id: "program-detail", surface: "Program detail", path: "/program/<id>", home: "pm-service", wave: "M5" },
  { id: "queue-view", surface: "Queue view", path: "/queue", home: "pm-service", wave: "M5" },
  { id: "health", surface: "Health", path: "/health", home: "front door", wave: "M1" },
  { id: "alerts", surface: "Alerts", path: "/alerts", home: "front door over alerts ledger", wave: "M4" },
  {
    id: "alert-preferences",
    surface: "Alert preferences",
    path: "/alerts/preferences",
    home: "front door redirect",
    wave: "M4",
  },
  {
    id: "notifications",
    surface: "Notifications",
    path: "/notifications",
    home: "front door over unified sends ledger",
    wave: "M4",
  },
  { id: "pages", surface: "Pages directory", path: "/pages", home: "front door", wave: "M1" },
  { id: "item", surface: "Item detail", path: "/item/<ref>", home: "pm-service", wave: "M7" },
  { id: "discuss", surface: "Discussion", path: "/discuss/<ref>", home: "pm-service", wave: "M7" },
  {
    id: "projects",
    surface: "Projects redirect",
    path: "/projects",
    home: "front door redirect",
    wave: "M1",
    redirectTo: "/program#projects-pool",
  },
  { id: "chat", surface: "Chat", path: "/chat", home: "pm-service", wave: "M5" },
  { id: "not-found", surface: "Unknown-route page", path: "(unknown path)", home: "front door", wave: "M1" },
  {
    id: "pm-console",
    surface: "PM console Now and queue views",
    path: null,
    home: "front door over broker projections",
    wave: "M5/M6",
  },
  { id: "pm-dispatch", surface: "pm-dispatch intake API", path: null, home: "Tunnel-tier", wave: "D6" },
  { id: "pm-projector", surface: "pm-projector", path: null, home: "Hosted ReconcileDO twin", wave: null },
  { id: "kaneo", surface: "Kaneo", path: null, home: "Tunnel-tier", wave: "M8" },
  { id: "pad", surface: "Pad", path: null, home: "Tunnel-tier", wave: "M8" },
  { id: "grist", surface: "Grist", path: null, home: "Tunnel-tier", wave: "M8" },
  { id: "ready-for-agent", surface: "ready-for-agent", path: null, home: "Tunnel-tier", wave: "M8" },
] as const;

const escapeRegExp = (value: string): string => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function routePatternMatches(pattern: string, pathname: string): boolean {
  if (pattern === "/") return pathname === "/";
  if (!pattern.startsWith("/")) return false;
  const pieces = pattern
    .split(/(<[^/<>]+>)/g)
    .map((piece) => (/^<[^/<>]+>$/.test(piece) ? "[^/]+" : escapeRegExp(piece)));
  return new RegExp(`^${pieces.join("")}/?$`).test(pathname);
}

/** The target surface that owns a page path, if one is in the route
 * manifest. */
export function targetRouteForPath(pathname: string): TargetRoute | undefined {
  return TARGET_ROUTE_MANIFEST.find((route) => route.path !== null && routePatternMatches(route.path, pathname));
}

/** Whether a canonical-host HTML navigation belongs to a known page.
 * Current dashboard aliases remain reachable through the existing
 * manifest while target routes are added in migration waves. */
export function isKnownPagePath(pathname: string): boolean {
  if (
    pathname === "/console" ||
    pathname.startsWith("/console/") ||
    pathname.startsWith("/api/") ||
    pathname.startsWith("/.well-known/") ||
    pathname === "/settings/mcpx-clients" ||
    pathname === "/settings/hosts" ||
    pathname === "/settings/pools" ||
    pathname === "/settings/enroll" ||
    pathname.startsWith("/e/") ||
    pathname === "/agent-credentials"
  )
    return true;
  if (manifestRouteFor(pathname) !== null) return true;
  return TARGET_ROUTE_MANIFEST.some((route) => route.path !== null && routePatternMatches(route.path, pathname));
}

const escapeHtml = (value: string): string =>
  value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

/** The directory view is generated from the same manifest used by the
 * front door. It shows target homes and waves, not what a stale build
 * happened to ship. */
export function targetPagesDocument(): string {
  const rows = TARGET_ROUTE_MANIFEST.map(
    (route) =>
      `<tr data-surface="${escapeHtml(route.id)}"><td>${escapeHtml(route.surface)}</td><td><code>${escapeHtml(route.path ?? "Service surface")}</code>${route.redirectTo ? ` → <code>${escapeHtml(route.redirectTo)}</code>` : ""}</td><td>${escapeHtml(route.home)}</td><td>${escapeHtml(route.wave ?? "—")}</td></tr>`,
  ).join("");
  return `<!doctype html>
<html lang="en" data-theme="slate">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
  <meta name="theme-color" content="#11161d">
  <title>PM pages</title>
  <link rel="stylesheet" href="/console/app.css">
  <link rel="stylesheet" href="/console/themes.css">
  <link rel="stylesheet" href="/console/look.css">
  <script src="/console/look.js"></script>
</head>
<body>
  <header class="top"><a href="/console/">PM</a><h1>Pages</h1><span class="grow"></span><a href="/health">Health</a></header>
  <main id="view" tabindex="-1">
    <section class="card">
      <h2>Target route manifest</h2>
      <p>This directory shows the target home for all ${TARGET_ROUTE_MANIFEST.length} reviewed PM surfaces. Current serving tier and deployment age are reported by <a href="/health">/health</a>.</p>
      <div class="tblwrap"><table class="table table-zebra"><thead><tr><th>Surface</th><th>Route</th><th>Target home</th><th>Wave</th></tr></thead><tbody>${rows}</tbody></table></div>
    </section>
  </main>
  <nav class="tabs" aria-label="Primary"><a href="/">Overview</a><a href="/health">Health</a><a href="/pages" aria-current="page">Pages</a></nav>
</body>
</html>`;
}

/** The edge's unknown-page response uses the current console style and
 * names the tier that served the 404. It contains no guessed page data. */
export function notFoundDocument(): string {
  return `<!doctype html>
<html lang="en" data-theme="slate">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
  <meta name="theme-color" content="#11161d">
  <title>PM · Page not found</title>
  <link rel="stylesheet" href="/console/app.css">
  <link rel="stylesheet" href="/console/themes.css">
  <link rel="stylesheet" href="/console/look.css">
  <script src="/console/look.js"></script>
</head>
<body>
  <header class="top"><a href="/console/">PM</a><h1>Page not found</h1><span class="grow"></span><a href="/health">Health</a></header>
  <main id="view" tabindex="-1">
    <section class="card">
      <h2>404 · Page not found</h2>
      <p>No PM page is registered at this address.</p>
      <p>Serving tier: <strong>Hosted front door</strong> at <code>pm.security.cab</code>.</p>
      <p><a href="/">Overview</a> · <a href="/pages">All pages</a> · <a href="/health">Serving health</a></p>
    </section>
  </main>
  <nav class="tabs" aria-label="Primary"><a href="/">Overview</a><a href="/pages">Pages</a><a href="/health">Health</a></nav>
</body>
</html>`;
}
