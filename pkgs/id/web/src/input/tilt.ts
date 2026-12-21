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
type ActivationResult = { status: "active" | "cancelled" | "denied" | "unavailable" };
type MotionListener = (event: BrowserMotionEvent) => void;
type SampleListener = (sample: AngularRateSample) => void;

export type BrowserTiltProviderOptions = {
  addMotionListener: (listener: MotionListener) => void;
  removeMotionListener: (listener: MotionListener) => void;
  now: () => number;
  permission: () => Promise<PermissionResult>;
  addLifecycleListeners?: (deactivate: () => void) => () => void;
  supported?: boolean;
  /** Optional minimum spacing for delivered samples, within a monotonic clock stretch. */
  minSampleIntervalUs?: number;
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
    rate.alpha === null ||
    rate.beta === null ||
    rate.gamma === null ||
    !Number.isFinite(rate.alpha) ||
    !Number.isFinite(rate.beta) ||
    !Number.isFinite(rate.gamma) ||
    !Number.isFinite(elapsedSinceActivationMs) ||
    elapsedSinceActivationMs < 0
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
  const interval = options.minSampleIntervalUs;
  if (interval !== undefined && (!Number.isSafeInteger(interval) || interval <= 0)) {
    throw new RangeError("Sample spacing must be a positive integer in microseconds");
  }
  let lastObservedUs: number | undefined;
  let lastDeliveredUs: number | undefined;
  const subscribers = new Map<SampleListener, symbol>();
  let deliverySnapshot: Array<[SampleListener, symbol]> = [];
  const discontinuities = new Set<() => void>();
  let active = false;
  let activationTime = 0;
  let epoch = 0;
  let pending: Promise<ActivationResult> | undefined;
  let removeLifecycleListeners: (() => void) | undefined;

  const onMotion = (event: BrowserMotionEvent) => {
    if (!active) return;
    const elapsedMs = options.now() - activationTime;
    const sample = normalizeRotationRate(event.rotationRate, elapsedMs);
    if (sample === null) {
      for (const reset of discontinuities) reset();
      return;
    }
    if (interval !== undefined) {
      const time = sample.elapsedSinceActivationUs;
      if (lastObservedUs !== undefined && time < lastObservedUs) {
        lastObservedUs = time;
        lastDeliveredUs = undefined;
        for (const reset of discontinuities) reset();
        return;
      }
      lastObservedUs = time;
      if (lastDeliveredUs !== undefined && time - lastDeliveredUs < interval) return;
      lastDeliveredUs = time;
    }
    const deliveryEpoch = epoch;
    for (const [subscriber, subscription] of deliverySnapshot) {
      // The snapshot is replaced only on subscription changes. A removed
      // listener or a newly registered copy does not see this sample.
      if (!active || epoch !== deliveryEpoch) break;
      if (subscribers.get(subscriber) === subscription) subscriber(sample);
    }
  };

  const clearLifecycle = () => {
    const cleanup = removeLifecycleListeners;
    removeLifecycleListeners = undefined;
    cleanup?.();
  };

  const stop = () => {
    ++epoch;
    pending = undefined;
    lastObservedUs = undefined;
    lastDeliveredUs = undefined;
    const wasActive = active;
    active = false;
    if (wasActive) options.removeMotionListener(onMotion);
    clearLifecycle();
    if (wasActive) {
      // A subscriber can start a new session; the old lifecycle is gone.
      for (const reset of discontinuities) reset();
    }
  };

  return {
    subscribe(subscriber: SampleListener) {
      const existing = subscribers.get(subscriber);
      const subscription = existing ?? Symbol();
      if (existing === undefined) {
        subscribers.set(subscriber, subscription);
        deliverySnapshot = [...subscribers];
      }
      return () => {
        if (subscribers.get(subscriber) !== subscription) return false;
        subscribers.delete(subscriber);
        deliverySnapshot = [...subscribers];
        return true;
      };
    },

    /** Subscribe to discarded motion samples or the end of an active session. */
    subscribeDiscontinuity(reset: () => void) {
      discontinuities.add(reset);
      return () => discontinuities.delete(reset);
    },

    activate(): Promise<ActivationResult> {
      if (active) return Promise.resolve({ status: "active" });
      if (pending) return pending;
      if (options.supported === false) return Promise.resolve({ status: "unavailable" });

      const attempt = ++epoch;
      // Watch blur/background while the permission prompt is still pending.
      removeLifecycleListeners = options.addLifecycleListeners?.(stop);
      let permission: Promise<PermissionResult>;
      try {
        // Keep the permission request in the original user gesture.
        permission = options.permission();
      } catch {
        stop();
        return Promise.resolve({ status: "denied" });
      }
      pending = permission
        .then<ActivationResult, ActivationResult>(
          (result) => {
            if (attempt !== epoch) return { status: "cancelled" };
            if (result !== "granted") return { status: "denied" };
            activationTime = options.now();
            if (!Number.isFinite(activationTime)) return { status: "unavailable" };
            active = true;
            options.addMotionListener(onMotion);
            return { status: "active" };
          },
          () => ({ status: attempt === epoch ? "denied" : "cancelled" }),
        )
        .finally(() => {
          if (attempt !== epoch) return;
          pending = undefined;
          if (!active) clearLifecycle();
        });
      return pending;
    },

    stop,
  };
}

/** Create a provider backed by the browser's optional DeviceMotion API. */
export function createBrowserTiltProviderFromWindow() {
  const motionType = globalThis.DeviceMotionEvent as
    | (typeof DeviceMotionEvent & {
        requestPermission?: () => Promise<PermissionResult>;
      })
    | undefined;
  const supported = typeof window !== "undefined" && motionType !== undefined;
  return createBrowserTiltProvider({
    supported,
    addMotionListener: (listener) => window.addEventListener("devicemotion", listener as unknown as EventListener),
    removeMotionListener: (listener) =>
      window.removeEventListener("devicemotion", listener as unknown as EventListener),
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
