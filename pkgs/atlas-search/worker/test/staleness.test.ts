import { describe, expect, it } from "vitest";
import {
  DEFAULT_STALENESS_CONFIG,
  evaluateStaleness,
  resolveStalenessConfig,
  stalenessVersionsFragment,
  type StaleEntryFacts,
  type StalenessContext,
  type StalenessDecision,
} from "../src/staleness";

// Oracle for every test in this file: design
// doc/2026-12-02T23-02-56Z_design_atlas_search_v1_9092 §5.2 (fresh /
// stale-within-window / fail-closed) and §9's verification line: "a
// model test over event sequences (advance, lost event, unknown
// watermark, window edge, both flags) gives the exact serve or run
// decision for each step". Issue #18631 (slice A5 of #9092).

const T0 = 1_700_000_000;
const WINDOW = DEFAULT_STALENESS_CONFIG.stalenessWindowSeconds;

function entry(fillWatermark: number | null): StaleEntryFacts {
  return { fillWatermark };
}

function ctx(over: Partial<StalenessContext> = {}): StalenessContext {
  return { now: T0, currentWatermark: 7, watermarkAdvancedAt: null, ...over };
}

describe("§5.2 rule 1 — watermark equality is fresh", () => {
  it("serves an entry filled at the current watermark, at any age", () => {
    const d = evaluateStaleness(entry(7), ctx({ now: T0 + 86_400 }));
    expect(d.action).toBe("serve");
    expect(d.stale).toBe(false);
    expect(d.reason).toBe("fresh");
  });
});

describe("§5.2 rule 2 — stale serves only inside the window", () => {
  it("serves stale mid-window and reports stale: true", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 - 60 }));
    expect(d.action).toBe("serve");
    expect(d.stale).toBe(true);
    expect(d.reason).toBe("stale-within-window");
  });

  it("serves stale exactly at the window edge (age == window)", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 - WINDOW }));
    expect(d.action).toBe("serve");
    expect(d.stale).toBe(true);
    expect(d.reason).toBe("stale-within-window");
  });

  it("runs one second past the window edge", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 - WINDOW - 1 }));
    expect(d.action).toBe("run");
    expect(d.stale).toBe(false);
    expect(d.reason).toBe("stale-beyond-window");
  });
});

describe("§5.2 rule 4 — unknown watermark fails closed", () => {
  it("runs when the current watermark is unknown (coordinating DO empty/unreachable)", () => {
    const d = evaluateStaleness(entry(6), ctx({ currentWatermark: null, watermarkAdvancedAt: T0 }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("watermark-unknown");
  });

  it("runs when the entry predates watermark recording (fill watermark unknown)", () => {
    const d = evaluateStaleness(entry(null), ctx());
    expect(d.action).toBe("run");
    expect(d.reason).toBe("watermark-unknown");
  });
});

describe("fail-closed edges — uncertainty never widens the bound", () => {
  it("runs when the advance event was lost (no advance time observed)", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: null }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("advance-time-unknown");
  });

  it("runs when the current watermark regressed below the fill watermark (§5.1 monotonicity)", () => {
    const d = evaluateStaleness(entry(9), ctx({ currentWatermark: 7, watermarkAdvancedAt: T0 }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("watermark-regressed");
  });

  it("runs when the advance time is in the future (clock skew)", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 + 5 }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("clock-skew");
  });
});

describe("§5.3 flags", () => {
  it("realtime runs a stale entry even inside the window", () => {
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 - 1, realtime: true }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("realtime");
  });

  it("realtime still serves a fresh entry", () => {
    const d = evaluateStaleness(entry(7), ctx({ realtime: true }));
    expect(d.action).toBe("serve");
    expect(d.reason).toBe("fresh");
  });

  it("no_cache runs even a fresh entry", () => {
    const d = evaluateStaleness(entry(7), ctx({ noCache: true }));
    expect(d.action).toBe("run");
    expect(d.reason).toBe("no-cache");
  });
});

describe("config — the window is data, and bad values never widen it", () => {
  it("defaults to 10 minutes (§5.2 rule 3)", () => {
    expect(WINDOW).toBe(600);
  });

  it("honors a positive override", () => {
    expect(resolveStalenessConfig({ stalenessWindowSeconds: 30 }).stalenessWindowSeconds).toBe(30);
  });

  it.each([0, -5, Number.NaN, Number.POSITIVE_INFINITY])("falls back to the default for %s", (bad) => {
    expect(resolveStalenessConfig({ stalenessWindowSeconds: bad }).stalenessWindowSeconds).toBe(600);
  });

  it("a narrower configured window moves the edge", () => {
    const config = resolveStalenessConfig({ stalenessWindowSeconds: 30 });
    const d = evaluateStaleness(entry(6), ctx({ watermarkAdvancedAt: T0 - 31 }), config);
    expect(d.action).toBe("run");
    expect(d.reason).toBe("stale-beyond-window");
    expect(d.stalenessWindowSeconds).toBe(30);
  });
});

describe("§5.2 rule 3 — the window is reported in versions", () => {
  it("the versions fragment carries the default window", () => {
    expect(stalenessVersionsFragment()).toEqual({ staleness_window_seconds: 600 });
  });

  it("the versions fragment carries a configured window, and every decision names its window", () => {
    const config = resolveStalenessConfig({ stalenessWindowSeconds: 45 });
    expect(stalenessVersionsFragment(config)).toEqual({ staleness_window_seconds: 45 });
    expect(evaluateStaleness(entry(7), ctx(), config).stalenessWindowSeconds).toBe(45);
  });
});

// The §9 model test: a tiny state machine replays event sequences
// against the rule and asserts the exact decision at each step. The
// model state is what the coordinating DO + entry row would hold:
// the entry's fill watermark, the highest watermark seen, and when
// that watermark advanced past the fill.
type ModelEvent =
  | { kind: "advance"; to: number; at: number }
  | { kind: "lose-advance-time" }
  | { kind: "watermark-unknown" }
  | { kind: "query"; at: number; realtime?: boolean; noCache?: boolean };

interface ModelState {
  fillWatermark: number | null;
  currentWatermark: number | null;
  watermarkAdvancedAt: number | null;
}

function runSequence(fillWatermark: number, events: ModelEvent[]): StalenessDecision[] {
  const state: ModelState = { fillWatermark, currentWatermark: fillWatermark, watermarkAdvancedAt: null };
  const decisions: StalenessDecision[] = [];
  for (const event of events) {
    if (event.kind === "advance") {
      state.currentWatermark = event.to;
      state.watermarkAdvancedAt = event.at;
    } else if (event.kind === "lose-advance-time") {
      state.watermarkAdvancedAt = null;
    } else if (event.kind === "watermark-unknown") {
      state.currentWatermark = null;
    } else {
      decisions.push(
        evaluateStaleness(
          { fillWatermark: state.fillWatermark },
          {
            now: event.at,
            currentWatermark: state.currentWatermark,
            watermarkAdvancedAt: state.watermarkAdvancedAt,
            realtime: event.realtime,
            noCache: event.noCache,
          },
        ),
      );
    }
  }
  return decisions;
}

describe("§9 model test — event sequences give exact serve/run decisions", () => {
  it("advance → serve stale in window → run past the window", () => {
    const decisions = runSequence(6, [
      { kind: "query", at: T0 },
      { kind: "advance", to: 7, at: T0 + 100 },
      { kind: "query", at: T0 + 100 + WINDOW },
      { kind: "query", at: T0 + 100 + WINDOW + 1 },
    ]);
    expect(decisions.map((d) => [d.action, d.stale, d.reason])).toEqual([
      ["serve", false, "fresh"],
      ["serve", true, "stale-within-window"],
      ["run", false, "stale-beyond-window"],
    ]);
  });

  it("advance with a lost event → run (the window cannot be proven)", () => {
    const decisions = runSequence(6, [
      { kind: "advance", to: 7, at: T0 + 100 },
      { kind: "lose-advance-time" },
      { kind: "query", at: T0 + 101 },
    ]);
    expect(decisions.map((d) => [d.action, d.reason])).toEqual([["run", "advance-time-unknown"]]);
  });

  it("unknown watermark at query time → run uncached, even for a fresh entry", () => {
    const decisions = runSequence(6, [{ kind: "watermark-unknown" }, { kind: "query", at: T0 }]);
    expect(decisions.map((d) => [d.action, d.reason])).toEqual([["run", "watermark-unknown"]]);
  });

  it("both flags inside one sequence: realtime and no_cache each force a run", () => {
    const decisions = runSequence(6, [
      { kind: "advance", to: 7, at: T0 + 100 },
      { kind: "query", at: T0 + 110, realtime: true },
      { kind: "query", at: T0 + 110 },
      { kind: "query", at: T0 + 110, noCache: true },
    ]);
    expect(decisions.map((d) => [d.action, d.stale, d.reason])).toEqual([
      ["run", false, "realtime"],
      ["serve", true, "stale-within-window"],
      ["run", false, "no-cache"],
    ]);
  });
});
