export type AngularRateSample = {
  xRadS: number;
  yRadS: number;
  zRadS: number;
  elapsedSinceActivationUs: number;
};

export type BrowserMotionEvent = {
  rotationRate: { alpha: number | null; beta: number | null; gamma: number | null } | null;
};

type PermissionResult = "granted" | "denied";
type ActivationResult = { status: "active" | "denied" | "unavailable" };
type MotionListener = (event: BrowserMotionEvent) => void;

export type BrowserTiltProviderOptions = {
  addMotionListener: (listener: MotionListener) => void;
  removeMotionListener: (listener: MotionListener) => void;
  now: () => number;
  permission: () => Promise<PermissionResult>;
  addLifecycleListeners?: (deactivate: () => void) => () => void;
  supported?: boolean;
};

const degreesToRadians = Math.PI / 180;

/**
 * Convert DeviceMotion rotation rates (degrees/s) into the shared contract's
 * right-handed device-local axes. DeviceMotion already reports device-local
 * axes, independent of display rotation. Returns null when an axis is absent
 * or the activation-relative clock is invalid.
 */
export function normalizeRotationRate(
  rate: BrowserMotionEvent["rotationRate"],
  elapsedSinceActivationMs: number,
): AngularRateSample | null {
  if (
    rate === null ||
    rate.alpha === null || rate.beta === null || rate.gamma === null ||
    !Number.isFinite(rate.alpha) || !Number.isFinite(rate.beta) || !Number.isFinite(rate.gamma) ||
    !Number.isFinite(elapsedSinceActivationMs) || elapsedSinceActivationMs < 0
  ) {
    return null;
  }

  // DeviceMotion rotationRate is already expressed in device-local axes;
  // display rotation changes presentation, not the sensor frame.
  const elapsedSinceActivationUs = Math.round(elapsedSinceActivationMs * 1_000);
  if (!Number.isSafeInteger(elapsedSinceActivationUs)) return null;
  return {
    xRadS: rate.beta * degreesToRadians,
    yRadS: rate.gamma * degreesToRadians,
    zRadS: rate.alpha * degreesToRadians,
    elapsedSinceActivationUs,
  };
}

export function createBrowserTiltProvider(options: BrowserTiltProviderOptions) {
  const subscribers = new Set<(sample: AngularRateSample) => void>();
  let active = false;
  let activationTime = 0;
  let removeLifecycleListeners: (() => void) | undefined;

  const onMotion = (event: BrowserMotionEvent) => {
    if (!active) return;
    const elapsedMs = options.now() - activationTime;
    const sample = normalizeRotationRate(event.rotationRate, elapsedMs);
    if (sample === null) return;
    for (const subscriber of subscribers) subscriber(sample);
  };

  const stop = () => {
    if (!active) return;
    active = false;
    options.removeMotionListener(onMotion);
    removeLifecycleListeners?.();
    removeLifecycleListeners = undefined;
  };

  return {
    subscribe(subscriber: (sample: AngularRateSample) => void) {
      subscribers.add(subscriber);
      return () => subscribers.delete(subscriber);
    },

    async activate(): Promise<ActivationResult> {
      if (active) return { status: "active" };
      if (options.supported === false) return { status: "unavailable" };

      let permission: PermissionResult;
      try {
        permission = await options.permission();
      } catch {
        return { status: "denied" };
      }
      if (permission !== "granted") return { status: "denied" };

      activationTime = options.now();
      if (!Number.isFinite(activationTime)) return { status: "unavailable" };
      active = true;
      options.addMotionListener(onMotion);
      removeLifecycleListeners = options.addLifecycleListeners?.(stop);
      return { status: "active" };
    },

    stop,
  };
}

/** Create a provider backed by the browser's optional DeviceMotion API. */
export function createBrowserTiltProviderFromWindow() {
  const motionType = globalThis.DeviceMotionEvent as typeof DeviceMotionEvent & {
    requestPermission?: () => Promise<PermissionResult>;
  } | undefined;
  const supported = typeof window !== "undefined" && motionType !== undefined;
  return createBrowserTiltProvider({
    supported,
    addMotionListener: (listener) => window.addEventListener("devicemotion", listener as unknown as EventListener),
    removeMotionListener: (listener) => window.removeEventListener("devicemotion", listener as unknown as EventListener),
    addLifecycleListeners: (deactivate) => {
      const onBlur = () => deactivate();
      const onVisibilityChange = () => {
        if (document.visibilityState !== "visible") deactivate();
      };
      window.addEventListener("blur", onBlur);
      document.addEventListener("visibilitychange", onVisibilityChange);
      return () => {
        window.removeEventListener("blur", onBlur);
        document.removeEventListener("visibilitychange", onVisibilityChange);
      };
    },
    now: () => performance.now(),
    permission: async () => {
      if (motionType?.requestPermission === undefined) return "granted";
      return motionType.requestPermission();
    },
  });
}
