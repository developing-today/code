// Private shell adapter. Only a trusted native reader supplies this report.
// No URL, clipboard data or document content can authorize a history view.
import type { Batch } from "./collab-graph";
import { requireGraph } from "./collab-graph-frame";

type Gap = {
  author: string;
  first: number;
  last: number;
  start: number;
  end: number;
  availability: "elsewhere" | "lost";
};
export interface GraphReport {
  class: "deterministic" | "approximation" | "unrepeatable";
  gaps: Gap[];
  host: string;
  servedBy: string;
  batches: Pick<Batch, "host" | "sequence" | "author" | "authorSequence">[];
  version: number | null;
}
export interface AuditLaunch {
  read: () => Promise<GraphReport>;
  signal: AbortSignal;
}

const labels = {
  deterministic: "Class 1 · Deterministic replay",
  approximation: "Class 2 · Approximation from a verified snapshot",
  unrepeatable: "Class 3 · State lost, replay unavailable",
};
const key = (value: string) => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const index = (n: unknown) => Number.isSafeInteger(n) && Number(n) >= 0;

export function liveLabel(status: "live" | "joining" | "offline" | "closed", pending: boolean) {
  const state =
    status === "offline"
      ? pending
        ? "Offline · Unsynced changes on this device"
        : "Offline"
      : status === "joining"
        ? "Rejoining…"
        : status === "closed"
          ? "Disconnected"
          : pending
            ? "Syncing…"
            : "Live";
  return state + " · Captured only";
}

// Validate presentation invariants even at this trusted boundary. In
// particular, a report with a named gap can never display the exact label.
export function historyPanel(report: GraphReport) {
  const { host, servedBy, batches, gaps, version } = report;
  requireGraph(
    key(host) &&
      key(servedBy) &&
      batches.length <= 16384 &&
      gaps.length <= batches.length &&
      batches.every((b, i) => b.host === host && key(b.author) && index(b.authorSequence) && b.sequence === i),
    "invalid custody",
  );
  const lost = gaps.some((g) => g.availability === "lost");
  const expected = lost ? "unrepeatable" : gaps.length ? "approximation" : "deterministic";
  requireGraph(report.class === expected && (lost ? version === null : index(version)), "invalid replay status");
  const panel = document.createElement("section");
  panel.setAttribute("aria-label", "Document history");
  const line = (tag: string, text: string) => {
    const item = document.createElement(tag);
    item.textContent = text;
    panel.append(item);
  };
  line("h2", labels[expected]);
  if (version !== null) line("p", (gaps.length ? "Verified through version " : "Version ") + version);
  let last = -1;
  for (const g of gaps) {
    requireGraph(
      index(g.start) &&
        index(g.end) &&
        g.start > last &&
        g.start <= g.end &&
        g.end < batches.length &&
        (g.availability === "lost" || g.availability === "elsewhere") &&
        index(g.first) &&
        index(g.last) &&
        g.last - g.first === g.end - g.start &&
        batches.slice(g.start, g.end + 1).every((b, i) => b.author === g.author && b.authorSequence === g.first + i),
      "invalid missing range",
    );
    last = g.end;
    const where = g.availability === "lost" ? "lost" : "available from another copy";
    line(
      "p",
      "Missing batches " +
        g.start +
        "–" +
        g.end +
        " · Author " +
        g.author +
        " · Sequence " +
        g.first +
        "–" +
        g.last +
        " · " +
        where,
    );
  }
  line("p", "Hosted by " + host);
  line("p", "Served by " + servedBy);
  const authors = new Set(batches.map((b) => b.author));
  for (const author of authors) line("p", "Edited by " + author);
  return panel;
}
