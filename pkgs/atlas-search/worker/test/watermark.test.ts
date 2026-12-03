import { env } from "cloudflare:test";
import { describe, expect, it, vi } from "vitest";
import {
  applyWatermark,
  extractCorpusWatermark,
  isCorpusWatermark,
  observeCorpusWatermark,
  WATERMARK_COORDINATOR_NAME,
} from "../src/watermark";

// Oracle for every test in this file: design
// doc/2026-12-02T23-02-56Z_design_atlas_search_v1_9092 §5.1 — the
// corpus watermark is a monotonic integer; the Worker keeps the
// highest value it has seen in one coordinating DO; a lower value
// reaching the Worker is ignored and logged. Issue #18630 (A4).

describe("applyWatermark — the monotonic keeper", () => {
  it("the first value seen is stored", () => {
    expect(applyWatermark(null, 3)).toEqual({ value: 3, outcome: "advanced" });
  });

  it("a higher value advances the keeper", () => {
    expect(applyWatermark(3, 4)).toEqual({ value: 4, outcome: "advanced" });
  });

  it("an equal value changes nothing", () => {
    expect(applyWatermark(4, 4)).toEqual({ value: 4, outcome: "unchanged" });
  });

  it("a lower value is ignored and the kept value stands (§5.1)", () => {
    expect(applyWatermark(4, 2)).toEqual({ value: 4, outcome: "ignored-lower" });
  });

  it.each([null, undefined, "4", 1.5, -1, Number.NaN, Number.MAX_SAFE_INTEGER + 1])(
    "a non-watermark (%s) is rejected and never moves the keeper",
    (bad) => {
      expect(isCorpusWatermark(bad)).toBe(false);
      expect(applyWatermark(4, bad)).toEqual({ value: 4, outcome: "rejected" });
      expect(applyWatermark(null, bad)).toEqual({ value: null, outcome: "rejected" });
    },
  );

  it("zero is a valid watermark (the pre-first-promote corpus)", () => {
    expect(isCorpusWatermark(0)).toBe(true);
    expect(applyWatermark(null, 0)).toEqual({ value: 0, outcome: "advanced" });
  });
});

describe("extractCorpusWatermark — versions.corpus_watermark on an answer", () => {
  it("reads the §G field from the service result inside the Worker envelope", () => {
    expect(extractCorpusWatermark({ cache: "miss", result: { versions: { corpus_watermark: 9 } } })).toBe(9);
  });

  it("reads a top-level versions on the payload itself", () => {
    expect(extractCorpusWatermark({ versions: { corpus_watermark: 5 } })).toBe(5);
  });

  it("absence is not an observation", () => {
    expect(extractCorpusWatermark({ cache: "hit", result: { total_results: 3 } })).toBeNull();
    expect(extractCorpusWatermark({ versions: { corpus_watermark: "9" } })).toBeNull();
    expect(extractCorpusWatermark(null)).toBeNull();
    expect(extractCorpusWatermark([1, 2])).toBeNull();
  });
});

describe("WatermarkCoordinator DO — the highest value survives, lower is ignored and logged", () => {
  function coordinator() {
    // The Workers test pool's generated global Env is missing this local
    // binding from its inferred type; index.ts declares it as required.
    const watermarkEnv = env as typeof env & { WATERMARK: DurableObjectNamespace };
    return watermarkEnv.WATERMARK.get(watermarkEnv.WATERMARK.idFromName(WATERMARK_COORDINATOR_NAME));
  }

  async function observe(stub: DurableObjectStub, value: unknown): Promise<{ corpus_watermark: number | null; outcome: string }> {
    const resp = await stub.fetch("https://do/observe", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ corpus_watermark: value }),
    });
    return (await resp.json()) as { corpus_watermark: number | null; outcome: string };
  }

  it("keeps the highest value; a lower one is ignored, logged, and the kept value stands", async () => {
    const stub = coordinator();
    const log = vi.spyOn(console, "log").mockImplementation(() => {});
    try {
      expect(await observe(stub, 10)).toEqual({ corpus_watermark: 10, outcome: "advanced" });
      expect(await observe(stub, 12)).toEqual({ corpus_watermark: 12, outcome: "advanced" });
      expect(await observe(stub, 11)).toEqual({ corpus_watermark: 12, outcome: "ignored-lower" });
      expect(log.mock.calls.flat().join(" ")).toContain("ignoring lower corpus_watermark 11");
      const current = await stub.fetch("https://do/current");
      expect(await current.json()).toEqual({ corpus_watermark: 12 });
    } finally {
      log.mockRestore();
    }
  });
});

describe("observeCorpusWatermark — best-effort hand-off from the search path", () => {
  function recordingNamespace(seen: number[]) {
    const stub = {
      fetch: async (_url: string, init?: RequestInit) => {
        seen.push((JSON.parse(String(init?.body)) as { corpus_watermark: number }).corpus_watermark);
        return new Response("{}");
      },
    };
    return {
      idFromName: (name: string) => name,
      get: () => stub,
    } as unknown as DurableObjectNamespace;
  }

  it("hands the extracted watermark to the coordinating DO", async () => {
    const seen: number[] = [];
    const observed = await observeCorpusWatermark(recordingNamespace(seen), {
      result: { versions: { corpus_watermark: 21 } },
    });
    expect(observed).toBe(21);
    expect(seen).toEqual([21]);
  });

  it("an answer without a watermark observes nothing", async () => {
    const seen: number[] = [];
    expect(await observeCorpusWatermark(recordingNamespace(seen), { result: {} })).toBeNull();
    expect(seen).toEqual([]);
  });

  it("a failing coordinator never propagates (observation cannot fail a search)", async () => {
    const broken = {
      idFromName: (name: string) => name,
      get: () => ({
        fetch: async () => {
          throw new Error("do down");
        },
      }),
    } as unknown as DurableObjectNamespace;
    expect(await observeCorpusWatermark(broken, { versions: { corpus_watermark: 1 } })).toBeNull();
  });
});
