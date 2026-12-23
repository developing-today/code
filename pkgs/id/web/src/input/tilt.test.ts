import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { createBrowserTiltProvider, normalizeRotationRate, type BrowserMotionEvent } from "./tilt";

type TraceFixture = {
  schema: string;
  cases: {
    name: string;
    screenAngleDeg: number;
    rotationRate: { alpha: number | null; beta: number | null; gamma: number | null };
    elapsedMs: number;
    expected: { xRadS: number; yRadS: number; zRadS: number; elapsedSinceActivationUs: number } | null;
  }[];
};

const fixture = JSON.parse(readFileSync(resolve(process.cwd(), "src/input/tilt-traces.json"), "utf8")) as TraceFixture;

// Oracle: the checked-in browser-tilt-trace/v1 corpus specifies exact
// device-local axes, degree-to-radian conversion, and activation-clock outputs.
describe("browser tilt trace normalization", () => {
  it("replays rotated-screen and unavailable-axis traces deterministically", () => {
    expect(fixture.schema).toBe("browser-tilt-trace/v1");
    expect(fixture.cases.map((scenario) => scenario.screenAngleDeg)).toEqual([0, 90, 270, 0]);
    for (const scenario of fixture.cases) {
      const actual = normalizeRotationRate(scenario.rotationRate, scenario.elapsedMs);
      expect(actual, scenario.name).toEqual(scenario.expected);
    }
  });
});

describe("browser tilt activation", () => {
  it("registers no listener before explicit activation and emits normalized samples after activation", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    let now = 1_000;
    let deactivate: (() => void) | undefined;
    let lifecycleRemoved = false;
    const provider = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => now,
      permission: async () => "granted",
      addLifecycleListeners: (onDeactivate) => {
        deactivate = onDeactivate;
        return () => {
          lifecycleRemoved = true;
        };
      },
    });
    const samples: unknown[] = [];
    provider.subscribe((sample) => samples.push(sample));

    expect(listeners.size).toBe(0);
    expect(await provider.activate()).toEqual({ status: "active" });
    expect(listeners.size).toBe(1);
    now = 1_025;
    for (const listener of listeners) {
      listener({ rotationRate: { alpha: 180, beta: 90, gamma: 0 } });
    }
    expect(samples).toEqual([{ xRadS: Math.PI / 2, yRadS: 0, zRadS: Math.PI, elapsedSinceActivationUs: 25_000 }]);
    for (const listener of listeners) {
      listener({ rotationRate: { alpha: 180, beta: 90, gamma: null } });
    }
    expect(samples).toHaveLength(1);
    deactivate?.();
    expect(listeners.size).toBe(0);
    expect(lifecycleRemoved).toBe(true);
    provider.stop();
  });

  it("coalesces pending permission and discards a grant received after blur", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    const grants: Array<(result: "granted") => void> = [];
    let deactivate: (() => void) | undefined;
    let now = 1_000;
    const samples: unknown[] = [];
    const provider = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => now,
      permission: () => new Promise((resolve) => grants.push(resolve)),
      addLifecycleListeners: (onDeactivate) => {
        deactivate = onDeactivate;
        return () => {
          deactivate = undefined;
        };
      },
    });
    provider.subscribe((sample) => samples.push(sample));

    const abandoned = provider.activate();
    expect(provider.activate()).toBe(abandoned);
    expect(grants).toHaveLength(1);
    expect(deactivate).toBeDefined();
    deactivate!();
    expect(deactivate).toBeUndefined();

    const resumed = provider.activate();
    expect(grants).toHaveLength(2);
    grants[0]("granted");
    expect(await abandoned).toEqual({ status: "cancelled" });
    expect(listeners.size).toBe(0);
    expect(deactivate).toBeDefined();

    grants[1]("granted");
    expect(await resumed).toEqual({ status: "active" });
    expect(listeners.size).toBe(1);
    now += 20;
    for (const listener of listeners) listener({ rotationRate: { alpha: 0, beta: 0, gamma: 0 } });
    expect(samples).toEqual([{ xRadS: 0, yRadS: 0, zRadS: 0, elapsedSinceActivationUs: 20_000 }]);
    provider.stop();
    expect(listeners.size).toBe(0);
    expect(deactivate).toBeUndefined();
  });

  it("does not deliver a sample to later subscribers after one stops the provider", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    const provider = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => 0,
      permission: async () => "granted",
    });
    const stop = provider.subscribe(() => provider.stop());
    const samples: unknown[] = [];
    provider.subscribe((sample) => samples.push(sample));
    const emit = () => {
      for (const listener of listeners) listener({ rotationRate: { alpha: 0, beta: 0, gamma: 0 } });
    };

    expect(await provider.activate()).toEqual({ status: "active" });
    emit();
    expect(listeners.size).toBe(0);
    expect(samples).toEqual([]);

    stop();
    expect(await provider.activate()).toEqual({ status: "active" });
    emit();
    expect(samples).toHaveLength(1);
    provider.stop();
  });

  it("defers added or re-added motion listeners and respects removal within delivery", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    const provider = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => 0,
      permission: async () => "granted",
    });
    const seen: string[] = [];
    const replaced = () => seen.push("replaced");
    let removeOld: () => boolean;
    let first = true;
    provider.subscribe(() => {
      seen.push("first");
      if (first) {
        first = false;
        expect(removeOld()).toBe(true);
        provider.subscribe(replaced);
        provider.subscribe(() => seen.push("new"));
      }
    });
    removeOld = provider.subscribe(replaced);
    const deliver = () => {
      for (const listener of listeners) listener({ rotationRate: { alpha: 0, beta: 0, gamma: 0 } });
    };
    expect(await provider.activate()).toEqual({ status: "active" });
    deliver();
    expect(seen).toEqual(["first"]);
    expect(removeOld()).toBe(false);
    deliver();
    expect(seen).toEqual(["first", "first", "replaced", "new"]);
    provider.stop();
  });

  it("does not register or emit when activation is denied or support is missing", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    const denied = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => 0,
      permission: async () => "denied",
    });
    const samples: unknown[] = [];
    denied.subscribe((sample) => samples.push(sample));
    expect(await denied.activate()).toEqual({ status: "denied" });
    expect(listeners.size).toBe(0);
    expect(samples).toEqual([]);

    const unsupported = createBrowserTiltProvider({
      addMotionListener: () => {
        throw new Error("unsupported provider registered a listener");
      },
      removeMotionListener: () => undefined,
      now: () => 0,
      permission: async () => "granted",
      supported: false,
    });
    expect(await unsupported.activate()).toEqual({ status: "unavailable" });
  });
});

describe("optional browser motion delivery cadence", () => {
  it("drops bursts without hiding invalid samples or carrying cadence across restarts", async () => {
    const listeners = new Set<(event: BrowserMotionEvent) => void>();
    let now = 1_000;
    let resets = 0;
    const provider = createBrowserTiltProvider({
      addMotionListener: (listener) => listeners.add(listener),
      removeMotionListener: (listener) => listeners.delete(listener),
      now: () => now,
      permission: async () => "granted",
      minSampleIntervalUs: 10_000,
    });
    const collected: number[] = [];
    provider.subscribe((sample) => collected.push(sample.elapsedSinceActivationUs));
    provider.subscribeDiscontinuity(() => {
      resets++;
    });
    const emit = (time: number, gamma: number | null = 0) => {
      now = time;
      for (const listener of listeners) listener({ rotationRate: { alpha: 0, beta: 0, gamma } });
    };

    expect(await provider.activate()).toEqual({ status: "active" });
    emit(1_000);
    emit(1_001);
    emit(1_002, null);
    emit(1_009);
    emit(1_010);
    emit(1_015);
    expect(collected).toEqual([0, 10_000]);
    expect(resets).toBe(1);
    emit(1_012); // moves backwards relative to an observed, suppressed sample
    expect(resets).toBe(2);
    expect(collected).toEqual([0, 10_000]);
    emit(1_013);
    expect(collected).toEqual([0, 10_000, 13_000]);

    provider.stop();
    expect(listeners.size).toBe(0);
    expect(await provider.activate()).toEqual({ status: "active" });
    emit(1_013);
    expect(collected).toEqual([0, 10_000, 13_000, 0]);
    provider.stop();
  });

  it("rejects invalid cadence before activating the provider", () => {
    for (const spacing of [0, -1, 1.5, Infinity, NaN]) {
      expect(() =>
        createBrowserTiltProvider({
          addMotionListener: () => {
            throw new Error("unexpected activation");
          },
          removeMotionListener: () => undefined,
          now: () => 0,
          permission: async () => "granted",
          minSampleIntervalUs: spacing,
        }),
      ).toThrow(RangeError);
    }
  });
});
