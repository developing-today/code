import type { AngularRateSample, createBrowserTiltProvider } from "./tilt";

export type TiltNavigationAction = "left" | "right";

export type TiltNavigationOptions = {
  triggerRadS: number;
  neutralRadS: number;
  maxGapUs: number;
};

// The screen agrees with the device at zero. The screen's vertical
// basis is (-sin(angle), cos(angle)) in the device's local x/y plane.
// Use exact quarter turns so zero-valued axes never acquire residuals.
function screenVerticalRate(sample: AngularRateSample, angleDeg: number): number | null {
  switch (angleDeg) {
    case 0:
      return sample.yRadS;
    case 90:
      return -sample.xRadS;
    case 180:
      return -sample.yRadS;
    case 270:
      return sample.xRadS;
    default:
      return null;
  }
}

/**
 * Map the rate about the screen's vertical axis to one logical step.
 * This detects a motion gesture, not a device's absolute tilt angle.
 * No thresholds are implied: callers must supply their chosen settings.
 * Start a new mapper, or reset it, when the sensor session stops.
 */
export function createTiltNavigationMapper({ triggerRadS, neutralRadS, maxGapUs }: TiltNavigationOptions) {
  if (
    !Number.isFinite(triggerRadS) ||
    !Number.isFinite(neutralRadS) ||
    neutralRadS < 0 ||
    triggerRadS <= neutralRadS ||
    !Number.isSafeInteger(maxGapUs) ||
    maxGapUs <= 0
  ) {
    throw new RangeError("Invalid tilt-navigation thresholds or sample gap");
  }

  let lastTime: number | undefined;
  let lastAngle: number | undefined;
  let armed = false;

  const reset = () => {
    lastTime = undefined;
    lastAngle = undefined;
    armed = false;
  };

  return {
    reset,

    // Positive screen-vertical rotation maps to right; negative to left.
    accept(sample: AngularRateSample | null, angleDeg: number): TiltNavigationAction | null {
      if (sample === null) {
        reset();
        return null;
      }
      const rate = screenVerticalRate(sample, angleDeg);
      const time = sample.elapsedSinceActivationUs;
      if (
        rate === null ||
        !Number.isFinite(rate) ||
        !Number.isSafeInteger(time) ||
        time < 0 ||
        (lastTime !== undefined && time <= lastTime)
      ) {
        reset();
        return null;
      }
      if (lastTime === undefined || lastAngle !== angleDeg || time - lastTime > maxGapUs) {
        armed = false;
      }
      lastTime = time;
      lastAngle = angleDeg;
      if (Math.abs(rate) <= neutralRadS) {
        armed = true;
        return null;
      }
      if (!armed || Math.abs(rate) < triggerRadS) return null;
      armed = false;
      return rate > 0 ? "right" : "left";
    },
  };
}

type TiltActionSource = Pick<ReturnType<typeof createBrowserTiltProvider>, "subscribe" | "subscribeDiscontinuity">;

/** Bind a caller-owned, explicitly activated provider to ordinary navigation actions. */
export function bindTiltNavigation(
  source: TiltActionSource,
  options: TiltNavigationOptions,
  angle: () => number,
  navigate: (action: TiltNavigationAction) => void,
): () => void {
  const mapper = createTiltNavigationMapper(options);
  const disposeReset = source.subscribeDiscontinuity(mapper.reset);
  const disposeSamples = source.subscribe((sample) => {
    const action = mapper.accept(sample, angle());
    if (action !== null) navigate(action);
  });
  return () => {
    disposeSamples();
    disposeReset();
    mapper.reset();
  };
}
