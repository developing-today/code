// Read-only aggregate from the account authority. No per-user meter,
// trace handle or site identifier is needed in the browser.
import { stageCosts } from "../player/run-dashboard.mjs";
import { runScope } from "../player/run-metering.mjs";
import { stageReport } from "../player/run-trace.mjs";

export function showStageMetrics(list, report, element) {
  const { appId, buildSha256, variantHash, cache, source } = runScope(report.tags);
  const { selection, since, through, n, series, incomplete } = report;
  const { site, ...filter } = selection;
  const levels = new Map([["app", "All sites"], ["deployment", "One deployment"], ["instance", "One instance"]]);
  if (!levels.has(site)) throw Error("Unknown comparison");
  stageReport([], filter);
  const scope = [levels.get(site), filter.component, filter.stage, filter.query && "Query " + filter.query];
  list.append(element("h2", appId + " · " + cache + " cache"),
    element("p", scope.filter(Boolean).join(" · ") + " · Budget " + source),
    element("p", "Build " + buildSha256, "hash"), element("p", "Variant " + variantHash, "hash"),
    element("p", n + " observations after " + new Date(since).toISOString() + " through " +
      new Date(through).toISOString() + ". Only stages observed in every group appear."));
  if (incomplete) list.append(element("p", "Some observations were dropped or overwritten.", "byline"));
  if (!series.length) {
    list.append(element("p", "No shared stages observed."));
    return;
  }
  list.append(element("p", "Percentiles need 2, 10 and 100 samples for p50, p90 and p99. " +
    "A missing counter had no observations in at least one group."));
  const details = element("details");
  details.append(element("summary", "Transfer percentiles"));
  stageCosts(series, (title, headers, key) => {
    const wrap = element("div", undefined, "stage-scroll");
    wrap.tabIndex = 0;
    wrap.setAttribute("role", "region");
    wrap.setAttribute("aria-label", title);
    const table = element("table");
    table.append(element("caption", title));
    const head = table.createTHead().insertRow();
    for (const text of headers) {
      const header = element("th", text);
      header.scope = "col";
      head.append(header);
    }
    const body = table.createTBody();
    wrap.append(table);
    (key ? details : list).append(wrap);
    return (label, cells) => {
      const row = body.insertRow();
      const header = element("th", label);
      header.scope = "row";
      row.append(header);
      for (const cell of cells) row.insertCell().textContent = cell;
    };
  });
  list.append(details);
}
