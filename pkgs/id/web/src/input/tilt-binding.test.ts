import { expect, it } from "vitest";
import { bindTiltNavigation, type TiltNavigationAction } from "./tilt-navigation";
import { createBrowserTiltProvider, type BrowserMotionEvent } from "./tilt";

it("binds opt-in motion to actions without carrying gestures across lost data or lifecycle stops", async () => {
  const listeners = new Set<(event: BrowserMotionEvent) => void>();
  let permissionCalls = 0;
  let now = 0;
  let angle = 0;
  let deactivate: (() => void) | undefined;
  const provider = createBrowserTiltProvider({
    addMotionListener: (listener) => listeners.add(listener),
    removeMotionListener: (listener) => listeners.delete(listener),
    now: () => now,
    permission: async () => {
      permissionCalls++;
      return "granted";
    },
    addLifecycleListeners: (stop) => {
      deactivate = stop;
      return () => { deactivate = undefined; };
    },
  });
  const actions: TiltNavigationAction[] = [];
  const dispose = bindTiltNavigation(provider, {
    triggerRadS: 1, neutralRadS: 0.1, maxGapUs: 50_000,
  }, () => angle, (action) => actions.push(action));
  const send = (x: number, y: number | null) => {
    now += 5;
    for (const listener of listeners) listener({ rotationRate: { alpha: 0, beta: x, gamma: y } });
  };

  expect(permissionCalls).toBe(0);
  expect(listeners.size).toBe(0);
  await provider.activate();
  expect(permissionCalls).toBe(1);
  send(0, 0);
  send(0, null);
  send(0, 90);
  expect(actions).toEqual([]);
  send(0, 0);
  send(0, 90);
  send(0, 90);
  expect(actions).toEqual(["right"]);

  send(0, 0);
  deactivate?.();
  expect(listeners.size).toBe(0);
  await provider.activate();
  angle = 90;
  send(90, 0);
  expect(actions).toEqual(["right"]);
  send(0, 0);
  send(90, 0);
  expect(actions).toEqual(["right", "left"]);

  dispose();
  send(0, 0);
  send(-90, 0);
  expect(actions).toEqual(["right", "left"]);
  provider.stop();
});
