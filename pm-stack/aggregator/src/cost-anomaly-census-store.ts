// #4825 census wiring: the in-process home of the root-session,
// source-population and closure censuses for the production
// cost-anomaly loader. Spend ingestion (spend-ingestion.ts) produces
// the root-session and source-population censuses on each tick; the
// closure census is recorded by whichever caller performs the
// aggregator's GitHub issue reads (closureCensus,
// cost-anomaly-census-producers.ts) — until a caller records one, the
// closure seam stays uncertified and burn-without-progress suppresses.
// All three are read by the loader's certified seams
// (cost-anomaly-rollup-sources.ts) on the alert tick.
//
// One record per rollup window. A later tick replaces a window's
// census, except that a census whose ok coverage covers the window
// whole is never replaced by one that does not: as the usage export's
// window rolls forward, a past day falls partly outside it, and that
// narrower view must not downgrade the complete census already held
// (it would only suppress, never fabricate, but it would lose a fact).
// The store is bounded; the oldest windows drop first. Losing the
// store on restart is safe: an absent census leaves the seams
// uncertified, so the detector suppresses those classes until the
// next ingestion tick, which runs at start.
import type { CensusWindow } from "./cost-anomaly-census-producers.ts";
import type {
  ClosureCensusEntry,
  RootSessionCensusEntry,
  SourcePopulationCensusEntry,
} from "./cost-anomaly-rollup-sources.ts";
import type { SourceCoverageSpan } from "./spend-rollups.ts";

/** Windows kept before the oldest are dropped. */
export const CENSUS_STORE_MAX_WINDOWS = 1000;

interface WindowCensus {
  window: CensusWindow;
  whole: boolean;
  roots: RootSessionCensusEntry[];
  population: SourcePopulationCensusEntry[];
  closures: ClosureCensusEntry[];
  /** True when the held closure census's coverage covers the window
   * whole — such a census is never replaced by a narrower one, the
   * same non-downgrade rule as the root/population censuses. */
  closureWhole: boolean;
}

/** True when an ok span covers [windowStart, windowEnd) whole. */
export function coversWindow(window: CensusWindow, spans: readonly SourceCoverageSpan[]): boolean {
  const ws = Date.parse(window.windowStart);
  const we = Date.parse(window.windowEnd);
  if (!Number.isFinite(ws) || !Number.isFinite(we)) return false;
  return spans.some((s) => {
    if (s.status !== "ok") return false;
    const from = Date.parse(s.from);
    const to = Date.parse(s.to);
    return Number.isFinite(from) && Number.isFinite(to) && from <= ws && to >= we;
  });
}

function windowKey(w: CensusWindow): string {
  return [w.windowKind, w.windowStart, w.windowEnd].join("|");
}

export class CostAnomalyCensusStore {
  private readonly windows = new Map<string, WindowCensus>();

  constructor(private readonly maxWindows: number = CENSUS_STORE_MAX_WINDOWS) {}

  /** Record one window's censuses from one ingestion tick. Returns
   * false when a held whole-window census was kept instead. */
  record(
    window: CensusWindow,
    coverage: readonly SourceCoverageSpan[],
    roots: readonly RootSessionCensusEntry[],
    population: readonly SourcePopulationCensusEntry[],
  ): boolean {
    const key = windowKey(window);
    const whole = coversWindow(window, coverage);
    const held = this.windows.get(key);
    if (held?.whole && !whole) return false;
    this.windows.delete(key);
    this.windows.set(key, {
      window: { ...window },
      whole,
      roots: [...roots],
      population: [...population],
      // A root/population re-record never discards a closure census
      // recorded for the same window by a different caller.
      closures: held?.closures ?? [],
      closureWhole: held?.closureWhole ?? false,
    });
    this.trim();
    return true;
  }

  /** Record one window's closure census (closureCensus output). The
   * census is whole when its entries' coverage covers the window
   * whole; a held whole closure census is never replaced by a
   * narrower one. Returns false when the held census was kept. */
  recordClosures(window: CensusWindow, closures: readonly ClosureCensusEntry[]): boolean {
    const key = windowKey(window);
    const whole =
      closures.length > 0 && coversWindow(window, closures.flatMap((e) => [...e.coverage]));
    const held = this.windows.get(key);
    if (held?.closureWhole && !whole) return false;
    this.windows.delete(key);
    this.windows.set(key, {
      window: { ...window },
      whole: held?.whole ?? false,
      roots: held?.roots ?? [],
      population: held?.population ?? [],
      closures: [...closures],
      closureWhole: whole,
    });
    this.trim();
    return true;
  }

  private trim(): void {
    if (this.windows.size <= this.maxWindows) return;
    const oldest = [...this.windows.entries()].sort(
      (a, b) => Date.parse(a[1].window.windowStart) - Date.parse(b[1].window.windowStart),
    );
    for (const [k] of oldest.slice(0, this.windows.size - this.maxWindows)) this.windows.delete(k);
  }

  rootEntries(): RootSessionCensusEntry[] {
    return [...this.windows.values()].flatMap((w) => w.roots);
  }

  populationEntries(): SourcePopulationCensusEntry[] {
    return [...this.windows.values()].flatMap((w) => w.population);
  }

  closureEntries(): ClosureCensusEntry[] {
    return [...this.windows.values()].flatMap((w) => w.closures);
  }

  get size(): number {
    return this.windows.size;
  }
}
