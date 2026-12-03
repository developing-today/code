/**
 * `WatermarkCoordinator` Durable Object (#18630, slice A4 of #9092;
 * design §5.1): the single coordinating DO that keeps the highest
 * `corpus_watermark` the Worker has seen.
 *
 * One instance (idFromName(WATERMARK_COORDINATOR_NAME)) per
 * deployment. The service pushes the watermark on each search
 * response as `versions.corpus_watermark`; the search path observes
 * it (watermark.ts observeCorpusWatermark) and posts it here. The
 * apply is monotonic: a lower value is ignored and logged, per
 * §5.1 — the log line is the operator-visible record that a stale
 * or regressed publisher was seen and refused.
 *
 * Routes (internal; the Worker is the only caller):
 *   POST /observe { corpus_watermark } -> { corpus_watermark, outcome }
 *   GET  /current                      -> { corpus_watermark }
 *
 * The kept value is the current-watermark input for the §5.2
 * staleness rule (#18631) and for #10154 / #10166, which name
 * #18630 as their publisher.
 */
import { applyWatermark, isCorpusWatermark } from "./watermark";

interface WatermarkRow {
  [key: string]: SqlStorageValue;
  corpus_watermark: number | null;
}

export class WatermarkCoordinator {
  private state: DurableObjectState;

  constructor(state: DurableObjectState) {
    this.state = state;
    state.storage.sql.exec(
      `CREATE TABLE IF NOT EXISTS watermark (
         id INTEGER PRIMARY KEY CHECK (id = 1),
         corpus_watermark INTEGER
       )`,
    );
  }

  private current(): number | null {
    const rows = [...this.state.storage.sql.exec<WatermarkRow>("SELECT corpus_watermark FROM watermark WHERE id = 1")];
    const value = rows[0]?.corpus_watermark;
    return isCorpusWatermark(value) ? value : null;
  }

  async fetch(req: Request): Promise<Response> {
    const url = new URL(req.url);
    if (req.method === "GET" && url.pathname === "/current") {
      return Response.json({ corpus_watermark: this.current() });
    }
    if (req.method === "POST" && url.pathname === "/observe") {
      let body: unknown;
      try {
        body = await req.json();
      } catch {
        return Response.json({ error: { code: "bad_request", message: "body must be JSON" } }, { status: 400 });
      }
      const incoming =
        typeof body === "object" && body !== null && !Array.isArray(body)
          ? (body as Record<string, unknown>).corpus_watermark
          : undefined;
      const { value, outcome } = applyWatermark(this.current(), incoming);
      if (outcome === "ignored-lower") {
        // §5.1: a lower value reaching the Worker is ignored and logged.
        console.log(
          `atlas watermark: ignoring lower corpus_watermark ${String(incoming)} (keeping ${String(value)})`,
        );
      }
      if (outcome === "advanced") {
        this.state.storage.sql.exec(
          "INSERT INTO watermark (id, corpus_watermark) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET corpus_watermark = excluded.corpus_watermark",
          value,
        );
      }
      return Response.json({ corpus_watermark: value, outcome });
    }
    return Response.json({ error: { code: "not_found", message: "no route" } }, { status: 404 });
  }
}
