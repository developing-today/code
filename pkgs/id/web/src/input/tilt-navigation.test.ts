import { describe, expect, it } from "vitest";
import { createTiltNavigationMapper } from "./tilt-navigation";

const sample = (xRadS: number, yRadS: number, elapsedSinceActivationUs: number) => ({
  xRadS,
  yRadS,
  zRadS: 0,
  elapsedSinceActivationUs,
});
const settings = { triggerRadS: 1, neutralRadS: 0.2, maxGapUs: 100_000 };

describe("screen-relative navigation from angular-rate fixtures", () => {
  it("maps the same motion to one logical step at all four screen angles", () => {
    for (const [angle, x, y] of [
      [0, 0, 2],
      [90, -2, 0],
      [180, 0, -2],
      [270, 2, 0],
    ]) {
      const mapper = createTiltNavigationMapper(settings);
      expect(mapper.accept(sample(0, 0, 0), angle)).toBeNull();
      expect(mapper.accept(sample(x, y, 16_000), angle)).toBe("right");
      expect(mapper.accept(sample(x, y, 32_000), angle)).toBeNull();
      expect(mapper.accept(sample(-x, -y, 48_000), angle)).toBeNull();
      expect(mapper.accept(sample(0, 0, 64_000), angle)).toBeNull();
      expect(mapper.accept(sample(-x, -y, 80_000), angle)).toBe("left");
    }
  });

  it("requires a fresh neutral sample after a gap, rotation or unavailable reading", () => {
    const mapper = createTiltNavigationMapper(settings);
    expect(mapper.accept(sample(0, 0, 0), 0)).toBeNull();
    expect(mapper.accept(sample(0, 2, 150_000), 0)).toBeNull();
    expect(mapper.accept(sample(0, 0, 160_000), 0)).toBeNull();
    expect(mapper.accept(sample(-2, 0, 170_000), 90)).toBeNull();
    expect(mapper.accept(sample(0, 0, 180_000), 90)).toBeNull();
    expect(mapper.accept(null, 90)).toBeNull();
    expect(mapper.accept(sample(-2, 0, 190_000), 90)).toBeNull();
    expect(mapper.accept(sample(0, 0, 200_000), 90)).toBeNull();
    expect(mapper.accept(sample(-2, 0, 210_000), 90)).toBe("right");
  });

  it("ignores out-of-order samples and does not reuse state across activations", () => {
    const mapper = createTiltNavigationMapper(settings);
    expect(mapper.accept(sample(0, 0, 30_000), 0)).toBeNull();
    expect(mapper.accept(sample(0, 2, 20_000), 0)).toBeNull();
    expect(mapper.accept(sample(0, 2, 40_000), 0)).toBeNull();
    mapper.reset();
    expect(mapper.accept(sample(0, 2, 0), 0)).toBeNull();
    expect(mapper.accept(sample(0, 0.1, 16_000), 0)).toBeNull();
    expect(mapper.accept(sample(0, -2, 32_000), 0)).toBe("left");
    expect(() => createTiltNavigationMapper({ ...settings, neutralRadS: 1 })).toThrow(RangeError);
  });
});
