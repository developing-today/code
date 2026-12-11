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

// Oracle: the checked-in browser-tilt-trace/v1 corpus specifies the exact
// screen-to-device axis transform, degree-to-radian conversion, and activation clock.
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
        return () => { lifecycleRemoved = true; };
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
    expect(samples).toEqual([{ xRadS: 0, yRadS: Math.PI / 2, zRadS: Math.PI, elapsedSinceActivationUs: 25_000 }]);
    for (const listener of listeners) {
      listener({ rotationRate: { alpha: 180, beta: 90, gamma: null } });
    }
    expect(samples).toHaveLength(1);
    deactivate?.();
    expect(listeners.size).toBe(0);
    expect(lifecycleRemoved).toBe(true);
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
      addMotionListener: () => { throw new Error("unsupported provider registered a listener"); },
      removeMotionListener: () => undefined,
      now: () => 0,
      permission: async () => "granted",
      supported: false,
    });
    expect(await unsupported.activate()).toEqual({ status: "unavailable" });
  });
});
