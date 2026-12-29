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

/** Shared tilt-vector pipeline (#26204): pointer, gamepad stick and
 * touch drag all normalize through the same radial dead zone and
 * sensitivity curve, so identical deflections yield identical
 * vectors regardless of device. */
export type TiltVector = { x: number; y: number };
export const TILT_DEAD_ZONE = 0.15;

export function normalizeTiltVector(x: number, y: number, deadZone = TILT_DEAD_ZONE): TiltVector {
  if (!Number.isFinite(x) || !Number.isFinite(y) || !(deadZone >= 0 && deadZone < 1)) {
    return { x: 0, y: 0 };
  }
  const magnitude = Math.hypot(x, y);
  if (magnitude <= deadZone) return { x: 0, y: 0 };
  const scaled = Math.min(1, (magnitude - deadZone) / (1 - deadZone));
  const curved = scaled * scaled * (3 - 2 * scaled); // smoothstep sensitivity
  return { x: (x / magnitude) * curved, y: (y / magnitude) * curved };
}

/** Gamepad left-stick axes are already in [-1, 1]. */
export function gamepadTiltVector(axisX: number, axisY: number): TiltVector {
  return normalizeTiltVector(axisX, axisY);
}

/** Touch/pointer drag: pixel offset over the drag radius that means full tilt. */
export function dragTiltVector(dxPx: number, dyPx: number, radiusPx: number): TiltVector {
  if (!(radiusPx > 0) || !Number.isFinite(radiusPx)) return { x: 0, y: 0 };
  return normalizeTiltVector(dxPx / radiusPx, dyPx / radiusPx);
}
