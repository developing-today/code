/**
 * Counting tests for the wrap measurement cache (#26214).
 *
 * Oracle: repeated measurement of unchanged content must not
 * recompute — `prepare` (the expensive pretext phase) runs once per
 * (text, font) and `layout` once per (text, font, width, lineHeight);
 * edited text or a new width recomputes only that entry, and the
 * cached result is identical to the uncached one.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

const counters = vi.hoisted(() => ({ prepare: 0, layout: 0 }));

vi.mock("@chenglou/pretext", () => ({
  prepare: (text: string, font: string) => {
    counters.prepare += 1;
    return { text, font };
  },
  layout: (prepared: { text: string }, maxWidth: number, lineHeight: number) => {
    counters.layout += 1;
    const lineCount = Math.max(1, Math.ceil((prepared.text.length * 10) / maxWidth));
    return { lineCount, height: lineCount * lineHeight };
  },
}));

import { clearMeasureCache, MEASURE_CACHE_LIMIT, measureContent } from "./wrap";

const FONT = "13px monospace";

beforeEach(() => {
  counters.prepare = 0;
  counters.layout = 0;
  clearMeasureCache();
});

describe("measureContent cache", () => {
  it("does not recompute on repeated renders of unchanged content", () => {
    const first = measureContent("hello world", FONT, 100, 18);
    const second = measureContent("hello world", FONT, 100, 18);
    const third = measureContent("hello world", FONT, 100, 18);
    expect(second).toEqual(first);
    expect(third).toEqual(first);
    expect(counters.prepare).toBe(1);
    expect(counters.layout).toBe(1);
  });

  it("reuses the prepared text when only the width changes", () => {
    measureContent("hello world", FONT, 100, 18);
    const narrow = measureContent("hello world", FONT, 50, 18);
    expect(counters.prepare).toBe(1);
    expect(counters.layout).toBe(2);
    expect(narrow.lineCount).toBeGreaterThan(1);
  });

  it("recomputes only the edited line's content", () => {
    measureContent("line one", FONT, 100, 18);
    measureContent("line two", FONT, 100, 18);
    expect(counters.prepare).toBe(2);
    // The unchanged line is still served from cache afterwards.
    measureContent("line one", FONT, 100, 18);
    expect(counters.prepare).toBe(2);
    expect(counters.layout).toBe(2);
  });

  it("keys the cache by font as well as content", () => {
    measureContent("hello", FONT, 100, 18);
    measureContent("hello", "14px serif", 100, 18);
    expect(counters.prepare).toBe(2);
  });

  it("evicts oldest entries beyond the cache limit", () => {
    for (let i = 0; i < MEASURE_CACHE_LIMIT + 5; i += 1) {
      measureContent(`content-${i}`, FONT, 100, 18);
    }
    expect(counters.prepare).toBe(MEASURE_CACHE_LIMIT + 5);
    // The most recent entry is still cached; the oldest was evicted.
    measureContent(`content-${MEASURE_CACHE_LIMIT + 4}`, FONT, 100, 18);
    expect(counters.prepare).toBe(MEASURE_CACHE_LIMIT + 5);
    measureContent("content-0", FONT, 100, 18);
    expect(counters.prepare).toBe(MEASURE_CACHE_LIMIT + 6);
  });
});
